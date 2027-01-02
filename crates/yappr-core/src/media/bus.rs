//! The players of the desktop, through MPRIS on the session's D-Bus.
//!
//! Everything happens on one thread that starts with the first recording that
//! needs it. Each player gets an errand of its own there, so one that hangs
//! doesn't hold up the others. Players are addressed by the bus's own number
//! for them: one that was closed and opened again has a new one.
//!
//! What is playing is never asked for. Players send it along with their
//! changes, and it's dropped unread.

use super::{Environment, Id, News, Players, Status, Tell};
use futures_util::{
    FutureExt, StreamExt,
    future::{LocalBoxFuture, join, join_all, pending},
    stream::FuturesUnordered,
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    io::ErrorKind,
    rc::Rc,
    time::Duration,
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use zbus::{
    Connection, DynamicType, MatchRule, Message, MessageStream, Variant,
    message::{Sequence, Type},
};

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// Stands for whichever other player was used last.
const STAND_IN: &str = "playerctld";
/// Speaks for a browser, which often speaks for itself as well.
const FOR_A_BROWSER: &str = "plasma-browser-integration";
/// How long a player may take for an answer.
const PATIENCE: Duration = Duration::from_secs(1);

enum Order {
    Look,
    Ask(Id),
    Pause(Id),
    Play(Id),
    Rest,
    Address(Option<String>),
}

pub struct Bus {
    address: Option<String>,
    tell: Option<Tell>,
    orders: Option<UnboundedSender<Order>>,
}

impl Default for Bus {
    fn default() -> Self {
        Self {
            address: address_in(|name| std::env::var(name).ok()),
            tell: None,
            orders: None,
        }
    }
}

/// Where the session's bus is, according to these variables.
pub(crate) fn address_in(variable: impl Fn(&str) -> Option<String>) -> Option<String> {
    let get = |name| variable(name).filter(|v| !v.is_empty());
    match get("DBUS_SESSION_BUS_ADDRESS") {
        // There may be several ways to the same bus.
        Some(address) => address.split(';').next().map(str::to_owned),
        None => get("XDG_RUNTIME_DIR").map(|dir| format!("unix:path={dir}/bus")),
    }
}

impl Bus {
    fn order(&self, order: Order) {
        if let Some(orders) = &self.orders {
            let _ = orders.send(order);
        }
    }
}

impl Players for Bus {
    fn start(&mut self, tell: Tell) {
        self.tell = Some(tell);
    }

    fn look(&mut self) {
        if self.orders.is_none()
            && let Some(tell) = self.tell.clone()
        {
            let (orders, inbox) = unbounded_channel();
            let address = self.address.clone();
            let thread = std::thread::Builder::new().name("players".into());
            let started = thread.spawn(move || {
                let caller = Caller {
                    address,
                    tell,
                    line: None,
                    changes: None,
                    complained: false,
                };
                zbus::block_on(caller.run(inbox));
            });
            match started {
                Ok(_) => self.orders = Some(orders),
                Err(e) => log::warn!("music can't be paused: {e}"),
            }
        }
        self.order(Order::Look);
    }

    fn ask(&mut self, player: &Id) {
        self.order(Order::Ask(player.clone()));
    }

    fn pause(&mut self, player: &Id) {
        self.order(Order::Pause(player.clone()));
    }

    fn play(&mut self, player: &Id) {
        self.order(Order::Play(player.clone()));
    }

    fn rest(&mut self) {
        self.order(Order::Rest);
    }

    fn set_environment(&mut self, environment: Environment) {
        self.address = address_in(|name| {
            let found = environment.iter().find(|(n, _)| n == name);
            found.map(|(_, value)| value.clone())
        });
        self.order(Order::Address(self.address.clone()));
    }
}

/// The thread that talks to the bus.
struct Caller {
    address: Option<String>,
    tell: Tell,
    line: Option<Rc<Line>>,
    /// What players say by themselves, while someone has to be watched.
    changes: Option<MessageStream>,
    /// The log knows already that there is no bus.
    complained: bool,
}

impl Caller {
    async fn run(mut self, mut orders: UnboundedReceiver<Order>) {
        let mut errands = FuturesUnordered::new();
        loop {
            tokio::select! {
                biased;
                change = next(&mut self.changes) => self.changed(change),
                Some(()) = errands.next() => {}
                order = orders.recv() => match order {
                    Some(order) => errands.extend(self.carry_out(order).await),
                    None => return,
                },
            }
        }
    }

    async fn carry_out(&mut self, order: Order) -> Option<LocalBoxFuture<'static, ()>> {
        let id = match order {
            Order::Look => {
                let line = self.connect().await?;
                return Some(async move { line.look().await }.boxed_local());
            }
            Order::Rest => {
                self.changes = None;
                if let Some(line) = &self.line {
                    line.said.borrow_mut().clear();
                    line.found.borrow_mut().clear();
                }
                return None;
            }
            Order::Address(address) => {
                self.address = address;
                return None;
            }
            Order::Ask(ref id) | Order::Pause(ref id) | Order::Play(ref id) => id.clone(),
        };
        let Some(line) = self.line.clone() else {
            self.tell.news(News::Gone(id));
            return None;
        };
        let errand = async move {
            let news = match order {
                Order::Pause(_) => line.pause(id).await,
                Order::Play(_) => Some(line.play(id).await),
                _ => Some(line.ask(id).await),
            };
            if let Some(news) = news {
                line.tell.news(news);
            }
        };
        Some(errand.boxed_local())
    }

    /// The line to the bus, a new one if it has to be.
    async fn connect(&mut self) -> Option<Rc<Line>> {
        let address = self.address.clone()?;
        let old = self.line.as_ref();
        if old.is_some_and(|l| l.address != address || l.connection.is_closed()) {
            self.hang_up();
        }
        match self.try_to_connect(address).await {
            Ok(line) => {
                self.complained = false;
                Some(line)
            }
            Err(e) => {
                if !self.complained {
                    log::warn!("music can't be paused: {e}");
                }
                self.complained = true;
                self.hang_up();
                None
            }
        }
    }

    async fn try_to_connect(&mut self, address: String) -> zbus::Result<Rc<Line>> {
        let line = match &self.line {
            Some(line) => line.clone(),
            None => {
                let connection = zbus::connection::Builder::address(address.as_str())
                    .method_timeout(PATIENCE)
                    .build()
                    .await?;
                Rc::new(Line {
                    address,
                    connection,
                    tell: self.tell.clone(),
                    said: RefCell::default(),
                    found: RefCell::default(),
                })
            }
        };
        if self.changes.is_none() {
            let rule = MatchRule::builder()
                .msg_type(Type::Signal)
                .interface(PROPERTIES)
                .member("PropertiesChanged")
                .path(PATH)
                .add_arg(PLAYER)
                .build()?;
            let changes = MessageStream::for_match_rule(rule, &line.connection, None).await?;
            self.changes = Some(changes);
        }
        self.line = Some(line.clone());
        Ok(line)
    }

    fn hang_up(&mut self) {
        self.changes = None;
        if let Some(line) = self.line.take() {
            for id in line.found.take() {
                self.tell.news(News::Gone(id));
            }
        }
    }

    fn changed(&mut self, change: Option<zbus::Result<Message>>) {
        let Some(Ok(message)) = change else {
            return self.hang_up();
        };
        if let Some(line) = &self.line
            && let Some((id, status)) = change_in(&message)
        {
            let status = line.latest(&id, message.recv_position(), status);
            self.tell.news(News::Is(id, status));
        }
    }
}

async fn next(changes: &mut Option<MessageStream>) -> Option<zbus::Result<Message>> {
    match changes {
        Some(changes) => changes.next().await,
        None => pending().await,
    }
}

/// Who says what, if this is about playing at all.
fn change_in(message: &Message) -> Option<(Id, Status)> {
    let id = Id(message.header().sender()?.to_string());
    let body = message.body();
    let (_, changed, _): (&str, HashMap<&str, Variant<'_>>, Vec<&str>) = body.deserialize().ok()?;
    let status = changed.get("PlaybackStatus")?;
    Some((id, status_from(status.downcast_ref().ok()?)?))
}

fn status_from(word: &str) -> Option<Status> {
    match word {
        "Playing" => Some(Status::Playing),
        "Paused" => Some(Status::Paused),
        "Stopped" => Some(Status::Stopped),
        _ => None,
    }
}

/// A connection to the bus, and what was heard on it.
struct Line {
    address: String,
    connection: Connection,
    tell: Tell,
    /// The last thing each player said. Answers and changes take different
    /// ways through zbus, so an older one can come out later.
    said: RefCell<HashMap<Id, (Sequence, Status)>>,
    /// Who was playing.
    found: RefCell<HashSet<Id>>,
}

impl Line {
    /// Tells about everyone who plays, each as soon as it answers.
    async fn look(&self) {
        let players = match self.players().await {
            Ok(players) => players,
            Err(e) => return log::warn!("the players can't be listed: {e}"),
        };
        let others = &players;
        join_all(players.iter().map(|(id, name)| async move {
            if name == FOR_A_BROWSER && self.speaks_for_itself(id, others).await {
                return;
            }
            if self.plays(id).await {
                log::debug!("{name} plays");
                self.found.borrow_mut().insert(id.clone());
                self.tell.news(News::Plays(id.clone()));
            }
        }))
        .await;
    }

    /// Everyone, once. Some players have two names.
    async fn players(&self) -> zbus::Result<Vec<(Id, String)>> {
        let names: Vec<String> = self.ask_bus("ListNames", &()).await?.body().deserialize()?;
        let players = names
            .iter()
            .filter_map(|name| name.strip_prefix(PREFIX))
            .filter(|name| *name != STAND_IN);
        let players = join_all(players.map(|name| async move {
            let owner = self
                .ask_bus("GetNameOwner", &format!("{PREFIX}{name}"))
                .await
                .ok()?;
            Some((Id(owner.body().deserialize().ok()?), name.to_owned()))
        }));
        let mut seen = HashSet::new();
        let mut players: Vec<_> = players.await.into_iter().flatten().collect();
        players.retain(|(id, _)| seen.insert(id.clone()));
        Ok(players)
    }

    async fn plays(&self, id: &Id) -> bool {
        let (status, can_pause) = join(self.status(id), self.can_pause(id)).await;
        can_pause && matches!(status, Ok(Status::Playing))
    }

    /// Whether the browser behind this player is itself among the others and
    /// will be paused anyway.
    async fn speaks_for_itself(&self, id: &Id, others: &[(Id, String)]) -> bool {
        let Some(helper) = self.process(id).await else {
            return false;
        };
        let above = &above(helper);
        let others = others.iter().filter(|(other, _)| other != id);
        let checks = join_all(others.map(|(other, _)| async move {
            self.process(other)
                .await
                .is_some_and(|p| above.contains(&p))
                && (self.plays(other).await || self.found.borrow().contains(other))
        }));
        checks.await.contains(&true)
    }

    async fn process(&self, id: &Id) -> Option<u32> {
        let answer = self.ask_bus("GetConnectionUnixProcessID", &id.0).await;
        answer.ok()?.body().deserialize().ok()
    }

    async fn can_pause(&self, id: &Id) -> bool {
        let Ok(answer) = self.property(id, "CanPause").await else {
            // One that doesn't say will refuse if it can't.
            return true;
        };
        let body = answer.body();
        let value: zbus::Result<Variant<'_>> = body.deserialize();
        value.and_then(|v| v.downcast_ref::<bool>()).unwrap_or(true)
    }

    async fn status(&self, id: &Id) -> zbus::Result<Status> {
        let answer = self.property(id, "PlaybackStatus").await?;
        let body = answer.body();
        let value: Variant<'_> = body.deserialize()?;
        let status = status_from(value.downcast_ref()?).ok_or(zbus::Error::IncorrectType)?;
        Ok(self.latest(id, answer.recv_position(), status))
    }

    /// Remembers this, unless something newer is known. Returns the newest.
    fn latest(&self, id: &Id, position: Sequence, status: Status) -> Status {
        let mut said = self.said.borrow_mut();
        let last = said.entry(id.clone()).or_insert((position, status));
        if position > last.0 {
            *last = (position, status);
        }
        last.1
    }

    async fn ask(&self, id: Id) -> News {
        match self.status(&id).await {
            Ok(status) => News::Is(id, status),
            Err(e) if is_silence(&e) => News::Silent(id),
            Err(_) => News::Gone(id),
        }
    }

    async fn pause(&self, id: Id) -> Option<News> {
        match self.call(&id.0, PLAYER, "Pause", &()).await {
            // It will find the message when it wakes up.
            Err(e) if !is_silence(&e) => Some(News::Gone(id)),
            _ => None,
        }
    }

    async fn play(&self, id: Id) -> News {
        match self.call(&id.0, PLAYER, "Play", &()).await {
            Err(e) if !is_silence(&e) => News::Gone(id),
            _ => News::Played(id),
        }
    }

    async fn property(&self, id: &Id, name: &str) -> zbus::Result<Message> {
        self.call(&id.0, PROPERTIES, "Get", &(PLAYER, name)).await
    }

    async fn call(
        &self,
        to: &str,
        interface: &str,
        method: &str,
        body: &(impl serde::Serialize + DynamicType),
    ) -> zbus::Result<Message> {
        self.connection
            .call_method(Some(to), PATH, Some(interface), method, body)
            .await
    }

    async fn ask_bus(
        &self,
        method: &str,
        body: &(impl serde::Serialize + DynamicType),
    ) -> zbus::Result<Message> {
        let bus = "org.freedesktop.DBus";
        self.connection
            .call_method(Some(bus), "/org/freedesktop/DBus", Some(bus), method, body)
            .await
    }
}

fn is_silence(e: &zbus::Error) -> bool {
    matches!(e, zbus::Error::InputOutput(e) if e.kind() == ErrorKind::TimedOut)
}

/// A process and the two above it. Browsers start their helpers themselves,
/// sometimes through a script.
fn above(process: u32) -> Vec<u32> {
    let parent = |process: &u32| {
        let stat = std::fs::read_to_string(format!("/proc/{process}/stat")).ok()?;
        // The name before it can contain anything, even brackets.
        let (_, rest) = stat.rsplit_once(')')?;
        rest.split_whitespace().nth(1)?.parse().ok()
    };
    std::iter::successors(Some(process), parent)
        .take(3)
        .filter(|p| *p > 1)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{media::Media, paths::testing::Temp, subprocess};
    use std::{
        process::Command,
        sync::{Arc, Mutex},
        time::Instant,
    };
    use zbus::{block_on, object_server::SignalEmitter};

    /// Runs the test with this name again, on a bus of its own that nobody
    /// else is on. `test` gets its address.
    fn on_a_bus_of_its_own(name: &str, test: impl FnOnce(&str)) {
        const FOLDER: &str = "YAPPR_TEST_BUS_FOLDER";
        if let Ok(folder) = std::env::var(FOLDER) {
            let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap();
            assert!(address.contains(&folder), "that's someone else's bus");
            return test(&address);
        }
        if !subprocess::is_installed("dbus-run-session") || !subprocess::is_installed("dbus-daemon")
        {
            eprintln!("skipped: dbus-run-session isn't installed");
            return;
        }
        let temp = Temp::new();
        let folder = temp.0.display();
        let settings = temp.0.join("bus.conf");
        let text = format!(
            r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
             "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
            <busconfig>
              <type>session</type>
              <listen>unix:dir={folder}</listen>
              <auth>EXTERNAL</auth>
              <policy context="default">
                <allow send_destination="*" eavesdrop="true"/>
                <allow eavesdrop="true"/>
                <allow own="*"/>
              </policy>
            </busconfig>"#
        );
        std::fs::write(&settings, text).unwrap();
        let mut command = Command::new("dbus-run-session");
        command
            .arg(format!("--config-file={}", settings.display()))
            .arg("--")
            .arg(std::env::current_exe().unwrap())
            .args(["--exact", &format!("media::bus::tests::{name}")])
            .arg("--nocapture")
            .env_remove("DBUS_SESSION_BUS_ADDRESS")
            .env(FOLDER, folder.to_string());
        let output = subprocess::run(command, None, Duration::from_secs(60)).unwrap();
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{said}\n{}", output.complaint());
        assert!(said.contains("1 passed"), "{said}");
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Manner {
        Quick,
        /// Says yes at once and does it later.
        Late,
        /// Has stopped answering.
        Stuck,
        /// Does it without telling anyone.
        Quiet,
    }

    struct State {
        status: &'static str,
        can_pause: bool,
        manner: Manner,
        told: Vec<&'static str>,
    }

    /// Something that plays, as far as the bus can see.
    #[derive(Clone)]
    struct Player(Arc<Mutex<State>>);

    #[zbus::interface(name = "org.mpris.MediaPlayer2.Player", spawn = false)]
    impl Player {
        #[zbus(property)]
        async fn playback_status(&self) -> String {
            let (status, manner) = {
                let state = self.0.lock().unwrap();
                (state.status, state.manner)
            };
            if manner == Manner::Stuck {
                pending::<()>().await;
            }
            status.to_owned()
        }

        #[zbus(property)]
        fn can_pause(&self) -> bool {
            self.0.lock().unwrap().can_pause
        }

        async fn pause(&self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
            self.told("Pause", "Paused", emitter).await;
        }

        async fn play(&self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
            self.told("Play", "Playing", emitter).await;
        }

        fn play_pause(&self) {
            self.0.lock().unwrap().told.push("PlayPause");
        }
    }

    impl Player {
        async fn told(&self, what: &'static str, status: &'static str, emitter: SignalEmitter<'_>) {
            let manner = {
                let mut state = self.0.lock().unwrap();
                state.told.push(what);
                state.manner
            };
            match manner {
                Manner::Quick => self.change(status, &emitter).await,
                Manner::Quiet => self.0.lock().unwrap().status = status,
                Manner::Stuck => {}
                Manner::Late => {
                    let (this, emitter) = (self.clone(), emitter.to_owned());
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(150));
                        block_on(this.change(status, &emitter));
                    });
                }
            }
        }

        async fn change(&self, status: &'static str, emitter: &SignalEmitter<'_>) {
            self.0.lock().unwrap().status = status;
            self.playback_status_changed(emitter).await.unwrap();
        }
    }

    /// A player on the bus.
    struct Running {
        player: Player,
        connection: Connection,
    }

    impl Running {
        fn new(address: &str, names: &[&str], status: &'static str, manner: Manner) -> Self {
            let player = Player(Arc::new(Mutex::new(State {
                status,
                can_pause: true,
                manner,
                told: Vec::new(),
            })));
            let mut builder =
                zbus::connection::Builder::address(address).serve_at(PATH, player.clone());
            for name in names {
                builder = builder.name(format!("{PREFIX}{name}"));
            }
            let connection = block_on(builder.build()).unwrap();
            Self { player, connection }
        }

        fn told(&self) -> Vec<&'static str> {
            self.player.0.lock().unwrap().told.clone()
        }

        fn status(&self) -> &'static str {
            self.player.0.lock().unwrap().status
        }

        /// The user does something in the player itself.
        fn user(&self, status: &'static str) {
            let emitter = SignalEmitter::new(&self.connection, PATH).unwrap();
            block_on(self.player.change(status, &emitter));
        }

        #[track_caller]
        fn until_told(&self, told: &[&str]) {
            let started = Instant::now();
            while self.told() != told {
                let waited = started.elapsed();
                assert!(waited.as_secs() < 10, "{:?}, not {told:?}", self.told());
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    fn media(address: &str) -> Media {
        let media = Media::start(Box::new(Bus::default()));
        // As if the desktop had appeared later.
        media.set_environment(vec![("DBUS_SESSION_BUS_ADDRESS".into(), address.into())]);
        media
    }

    fn wait(milliseconds: u64) {
        std::thread::sleep(Duration::from_millis(milliseconds));
    }

    const LONGER_THAN_SETTLING: u64 = 1200;

    #[test]
    fn only_who_plays_is_paused_and_resumed_once() {
        on_a_bus_of_its_own("only_who_plays_is_paused_and_resumed_once", |bus| {
            use Manner::*;
            let music = Running::new(bus, &["music"], "Playing", Quick);
            let two_names = Running::new(bus, &["vlc", "vlc.instance7"], "Playing", Quick);
            let quiet = Running::new(bus, &["quiet"], "Playing", Quiet);
            let paused = Running::new(bus, &["paused"], "Paused", Quick);
            let stopped = Running::new(bus, &["stopped"], "Stopped", Quick);
            let stand_in = Running::new(bus, &["playerctld"], "Playing", Quick);
            let radio = Running::new(bus, &["radio"], "Playing", Quick);
            radio.player.0.lock().unwrap().can_pause = false;
            let media = media(bus);
            let playing = [&music, &two_names, &quiet];
            for round in 1..=2 {
                let before = ["Pause", "Play"].repeat(round - 1);
                media.hush();
                for player in playing {
                    player.until_told(&[&before[..], &["Pause"]].concat());
                }
                wait(LONGER_THAN_SETTLING);
                media.go_on();
                for player in playing {
                    player.until_told(&["Pause", "Play"].repeat(round));
                }
                wait(LONGER_THAN_SETTLING);
            }
            for player in playing {
                assert_eq!(player.told(), ["Pause", "Play", "Pause", "Play"]);
                assert_eq!(player.status(), "Playing");
            }
            for other in [&paused, &stopped, &stand_in, &radio] {
                assert_eq!(other.told(), [""; 0]);
            }
        });
    }

    #[test]
    fn whatever_the_user_does_meanwhile_counts() {
        on_a_bus_of_its_own("whatever_the_user_does_meanwhile_counts", |bus| {
            let run = |name| Running::new(bus, &[name], "Playing", Manner::Quick);
            let (started, stopped, both, closed) =
                (run("started"), run("stopped"), run("both"), run("closed"));
            let untouched = run("untouched");
            let media = media(bus);
            media.hush();
            for player in [&started, &stopped, &both, &closed, &untouched] {
                player.until_told(&["Pause"]);
            }
            wait(LONGER_THAN_SETTLING);
            started.user("Playing");
            stopped.user("Stopped");
            both.user("Playing");
            both.user("Paused");
            block_on(closed.connection.close()).unwrap();
            wait(100);
            // Opened again, and paused there by the user.
            let opened = Running::new(bus, &["closed"], "Paused", Manner::Quick);
            wait(100);
            media.go_on();
            untouched.until_told(&["Pause", "Play"]);
            wait(300);
            for player in [&started, &stopped, &both] {
                assert_eq!(player.told(), ["Pause"]);
            }
            assert_eq!(opened.told(), [""; 0]);
        });
    }

    #[test]
    fn a_player_that_hangs_does_not_hold_up_the_others() {
        on_a_bus_of_its_own("a_player_that_hangs_does_not_hold_up_the_others", |bus| {
            let stuck = Running::new(bus, &["a.stuck"], "Playing", Manner::Stuck);
            let music = Running::new(bus, &["music"], "Playing", Manner::Quick);
            let hangs_later = Running::new(bus, &["later"], "Playing", Manner::Quick);
            let media = media(bus);
            let started = Instant::now();
            media.hush();
            assert!(started.elapsed() < Duration::from_millis(50));
            music.until_told(&["Pause"]);
            hangs_later.until_told(&["Pause"]);
            assert!(started.elapsed() < PATIENCE, "{:?}", started.elapsed());
            hangs_later.player.0.lock().unwrap().manner = Manner::Stuck;
            let started = Instant::now();
            media.go_on();
            music.until_told(&["Pause", "Play"]);
            assert!(started.elapsed() < PATIENCE, "{:?}", started.elapsed());
            let started = Instant::now();
            media.finish();
            assert!(started.elapsed() < PATIENCE, "{:?}", started.elapsed());
            assert_eq!(stuck.told(), [""; 0]);
        });
    }

    #[test]
    fn talking_again_quickly_keeps_track_of_a_slow_player() {
        on_a_bus_of_its_own(
            "talking_again_quickly_keeps_track_of_a_slow_player",
            |bus| {
                let music = Running::new(bus, &["music"], "Playing", Manner::Late);
                let media = media(bus);
                for pause in [0, 20, 60, 100, 160, 250] {
                    media.hush();
                    wait(400);
                    assert_eq!(music.status(), "Paused", "after {pause} ms");
                    media.go_on();
                    wait(pause);
                }
                media.hush();
                wait(LONGER_THAN_SETTLING);
                assert_eq!(music.status(), "Paused");
                media.go_on();
                wait(LONGER_THAN_SETTLING);
                assert_eq!(music.status(), "Playing");
                // Never two of the same in a row.
                assert!(
                    music.told().windows(2).all(|w| w[0] != w[1]),
                    "{:?}",
                    music.told()
                );
                assert_eq!(music.told().last(), Some(&"Play"));
            },
        );
    }

    #[test]
    fn a_browser_with_two_entries_is_told_once() {
        on_a_bus_of_its_own("a_browser_with_two_entries_is_told_once", |bus| {
            let run = |name| Running::new(bus, &[name], "Playing", Manner::Quick);
            // Both belong to this process, as with a browser and its helper.
            let (helper, browser) = (run(FOR_A_BROWSER), run("firefox.instance_1_7"));
            let media = media(bus);
            media.hush();
            browser.until_told(&["Pause"]);
            media.hush();
            wait(100);
            media.go_on();
            browser.until_told(&["Pause", "Play"]);
            wait(LONGER_THAN_SETTLING);
            assert_eq!(helper.told(), [""; 0]);
            // It's the only one that knows about this video.
            browser.user("Paused");
            media.hush();
            helper.until_told(&["Pause"]);
            media.finish();
            helper.until_told(&["Pause", "Play"]);
            assert_eq!(browser.told(), ["Pause", "Play"]);
        });
    }

    #[test]
    fn without_a_bus_nothing_waits() {
        let temp = Temp::new();
        let media = Media::start(Box::new(Bus::default()));
        let nowhere = temp.0.display().to_string();
        media.set_environment(vec![("XDG_RUNTIME_DIR".into(), nowhere)]);
        let started = Instant::now();
        for _ in 0..3 {
            media.hush();
            media.go_on();
        }
        media.finish();
        assert!(started.elapsed() < Duration::from_millis(400));
    }

    #[test]
    fn the_bus_is_found_through_either_variable() {
        let find = |variables: &[(&str, &str)]| {
            address_in(|name| {
                let found = variables.iter().find(|(n, _)| *n == name);
                found.map(|(_, value)| (*value).to_owned())
            })
        };
        let folder = ("XDG_RUNTIME_DIR", "/run/user/1000");
        let address = "DBUS_SESSION_BUS_ADDRESS";
        assert_eq!(find(&[]), None);
        let usual = Some("unix:path=/run/user/1000/bus".to_owned());
        assert_eq!(find(&[folder]), usual);
        assert_eq!(find(&[(address, ""), folder]), usual);
        assert_eq!(
            find(&[
                (address, "unix:path=/tmp/a,guid=1;unix:path=/tmp/b"),
                folder
            ]),
            Some("unix:path=/tmp/a,guid=1".into())
        );
    }

    #[test]
    fn a_process_knows_who_started_it() {
        let me = std::process::id();
        let line = above(me);
        assert_eq!(line[..2], [me, std::os::unix::process::parent_id()]);
        assert_eq!(above(u32::MAX), [u32::MAX]);
    }
}
