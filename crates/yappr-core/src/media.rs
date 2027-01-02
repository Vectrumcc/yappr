//! Pausing music and videos while someone speaks.
//!
//! [`Media`] is what the hub talks to. Behind it, one thread remembers who was
//! paused. It knows nothing of D-Bus: that is in [`bus`], behind [`Players`].

mod bus;

pub use bus::Bus;
pub(crate) use bus::address_in;

use crate::insert::Environment;
use std::{
    collections::HashMap,
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    time::{Duration, Instant},
};

/// Players take a moment to do as they're told, and some say so before they
/// do. Until then, what they say isn't a sign of the user.
const SETTLE: Duration = Duration::from_secs(1);
/// How long quitting may wait for the music to be back.
const LAST_WAIT: Duration = Duration::from_millis(500);

/// One running player. A player that was closed and opened again is another.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Id(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Playing,
    Paused,
    Stopped,
}

/// What players say. News about one player arrives in the order it happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// The answer to [`Players::look`]: it plays right now and can be paused.
    Plays(Id),
    /// The answer to [`Players::ask`], or the player says so by itself.
    Is(Id, Status),
    /// It was asked and doesn't answer.
    Silent(Id),
    /// It was closed, or refuses.
    Gone(Id),
    /// [`Players::play`] is as done as it will ever be.
    Played(Id),
}

/// The players on this computer. No call may wait for one of them: whatever
/// there is to say comes later, as [`News`].
pub trait Players: Send {
    /// Called once, before everything else.
    fn start(&mut self, tell: Tell);
    /// Who plays right now? From here on, players may also say by themselves
    /// that something changed.
    fn look(&mut self);
    fn ask(&mut self, player: &Id);
    fn pause(&mut self, player: &Id);
    fn play(&mut self, player: &Id);
    /// Nobody has to be watched any more.
    fn rest(&mut self) {}
    /// Which desktop to talk to from now on.
    fn set_environment(&mut self, _: Environment) {}
}

/// Where players report to.
#[derive(Clone)]
pub struct Tell(Sender<Order>);

impl Tell {
    pub fn news(&self, news: News) {
        let _ = self.0.send(Order::News(news));
    }
}

enum Order {
    Hush,
    GoOn,
    News(News),
    Desktop(Environment),
    Finish(Sender<()>),
}

/// Pauses whoever plays, and lets them go on. Nothing here waits for a player
/// except [`Media::finish`].
pub struct Media(Sender<Order>);

impl Media {
    pub fn start(mut players: Box<dyn Players>) -> Self {
        let (orders, inbox) = channel();
        players.start(Tell(orders.clone()));
        std::thread::Builder::new()
            .name("media".into())
            .spawn(move || run(Memory::new(players), &inbox))
            .expect("a thread can be started");
        Self(orders)
    }

    /// A recording starts.
    pub fn hush(&self) {
        let _ = self.0.send(Order::Hush);
    }

    /// The recording is over.
    pub fn go_on(&self) {
        let _ = self.0.send(Order::GoOn);
    }

    pub fn set_environment(&self, environment: Environment) {
        let _ = self.0.send(Order::Desktop(environment));
    }

    /// The last call before Yappr ends. Returns once the music is back, or
    /// after a moment if a player doesn't answer.
    pub fn finish(&self) {
        let (done, wait) = channel();
        let _ = self.0.send(Order::Finish(done));
        let _ = wait.recv_timeout(LAST_WAIT);
    }
}

fn run(mut memory: Memory, inbox: &Receiver<Order>) {
    let mut leaving = None;
    loop {
        let order = match memory.wakes_at() {
            None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(at) => inbox.recv_timeout(at.saturating_duration_since(Instant::now())),
        };
        let now = Instant::now();
        match order {
            Ok(Order::Hush) => memory.hush(now),
            Ok(Order::GoOn) => memory.go_on(),
            Ok(Order::News(news)) => memory.news(news, now),
            Ok(Order::Desktop(environment)) => memory.players.set_environment(environment),
            Ok(Order::Finish(done)) => {
                memory.finish(now);
                leaving = Some(done);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if let Some(done) = &leaving
            && memory.is_through()
        {
            let _ = done.send(());
            return;
        }
        memory.tidy_up(now);
    }
}

/// A player that was told to pause.
struct Held {
    since: Instant,
    /// It has said that it did.
    paused: bool,
}

impl Held {
    /// Whether a change can only come from the user by now.
    fn has_settled(&self, now: Instant) -> bool {
        self.paused && now.duration_since(self.since) >= SETTLE
    }
}

/// A player that was told to go on.
struct Resumed {
    since: Instant,
    answered: bool,
}

/// Who was paused, and what became of them since.
struct Memory {
    players: Box<dyn Players>,
    speaking: bool,
    held: HashMap<Id, Held>,
    /// Told to go on just now, which may not show yet.
    resumed: HashMap<Id, Resumed>,
    watching: bool,
}

impl Memory {
    fn new(players: Box<dyn Players>) -> Self {
        Self {
            players,
            speaking: false,
            held: HashMap::new(),
            resumed: HashMap::new(),
            watching: false,
        }
    }

    fn hush(&mut self, now: Instant) {
        self.speaking = true;
        self.watching = true;
        self.players.look();
        // They may still say that they're paused, and then start in the middle
        // of this recording.
        for (id, resumed) in std::mem::take(&mut self.resumed) {
            if now.duration_since(resumed.since) < SETTLE {
                self.pause(id, now);
            }
        }
    }

    fn go_on(&mut self) {
        self.speaking = false;
        // The user may have been there without the player telling.
        for id in self.held.keys() {
            self.players.ask(id);
        }
    }

    /// Like [`Memory::go_on`], without the time to ask first.
    fn finish(&mut self, now: Instant) {
        self.speaking = false;
        for id in self.held.keys().cloned().collect::<Vec<_>>() {
            self.play(id, now);
        }
    }

    fn news(&mut self, news: News, now: Instant) {
        match news {
            News::Plays(id) => {
                let known = self.held.get(&id);
                // Of those already told, only one that was started again.
                if self.speaking && known.is_none_or(|h| h.has_settled(now)) {
                    self.pause(id, now);
                }
            }
            News::Is(id, status) => self.status(id, status, now),
            News::Silent(id) => {
                // It gets this whenever it wakes up, after the pause.
                if !self.speaking && self.held.contains_key(&id) {
                    self.play(id, now);
                }
            }
            News::Gone(id) => {
                self.held.remove(&id);
                self.resumed.remove(&id);
            }
            News::Played(id) => {
                if let Some(resumed) = self.resumed.get_mut(&id) {
                    resumed.answered = true;
                }
            }
        }
    }

    fn status(&mut self, id: Id, status: Status, now: Instant) {
        if status == Status::Stopped {
            self.resumed.remove(&id);
        }
        let Some(held) = self.held.get_mut(&id) else {
            return;
        };
        match status {
            // The user was there, and what they want counts from now on.
            Status::Stopped => {
                self.held.remove(&id);
            }
            Status::Playing if held.has_settled(now) => {
                self.held.remove(&id);
            }
            // The pause hasn't got through yet.
            Status::Playing if self.speaking => {}
            Status::Paused if self.speaking => held.paused = true,
            // Even if it says that it plays: the pause may still be coming.
            Status::Playing | Status::Paused => self.play(id, now),
        }
    }

    fn pause(&mut self, id: Id, now: Instant) {
        self.players.pause(&id);
        let held = Held {
            since: now,
            paused: false,
        };
        self.held.insert(id, held);
    }

    fn play(&mut self, id: Id, now: Instant) {
        self.players.play(&id);
        self.held.remove(&id);
        let resumed = Resumed {
            since: now,
            answered: false,
        };
        self.resumed.insert(id, resumed);
    }

    /// Whether everyone who was paused has got the message.
    fn is_through(&self) -> bool {
        self.held.is_empty() && self.resumed.values().all(|r| r.answered)
    }

    fn wakes_at(&self) -> Option<Instant> {
        self.resumed.values().map(|r| r.since + SETTLE).min()
    }

    fn tidy_up(&mut self, now: Instant) {
        self.resumed
            .retain(|_, r| now.duration_since(r.since) < SETTLE);
        if self.watching && !self.speaking && self.held.is_empty() && self.resumed.is_empty() {
            self.watching = false;
            self.players.rest();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{News::*, Status::*, *};
    use std::sync::{Arc, Mutex};

    /// Writes down what it's told.
    #[derive(Default, Clone)]
    struct Fake(Arc<Mutex<Vec<String>>>);

    impl Fake {
        fn note(&self, what: &str, player: &str) {
            let line = format!("{what} {player}");
            self.0.lock().unwrap().push(line.trim().to_owned());
        }
    }

    impl Players for Fake {
        fn start(&mut self, _: Tell) {}
        fn look(&mut self) {
            self.note("look", "");
        }
        fn ask(&mut self, player: &Id) {
            self.note("ask", &player.0);
        }
        fn pause(&mut self, player: &Id) {
            self.note("pause", &player.0);
        }
        fn play(&mut self, player: &Id) {
            self.note("play", &player.0);
        }
        fn rest(&mut self) {
            self.note("rest", "");
        }
    }

    struct Test {
        memory: Memory,
        fake: Fake,
        now: Instant,
    }

    fn id(name: &str) -> Id {
        Id(name.into())
    }

    impl Test {
        fn new() -> Self {
            let fake = Fake::default();
            Self {
                memory: Memory::new(Box::new(fake.clone())),
                fake,
                now: Instant::now(),
            }
        }

        /// A recording during which these were paused and said so.
        fn speaking(playing: &[&str]) -> Self {
            let mut test = Self::new();
            test.hush();
            for name in playing {
                test.news(Plays(id(name)));
                test.news(Is(id(name), Paused));
            }
            test.told();
            test
        }

        fn hush(&mut self) {
            self.memory.hush(self.now);
            self.memory.tidy_up(self.now);
        }

        fn go_on(&mut self) {
            self.memory.go_on();
            self.memory.tidy_up(self.now);
        }

        fn news(&mut self, news: News) {
            self.memory.news(news, self.now);
            self.memory.tidy_up(self.now);
        }

        fn wait(&mut self, seconds: f64) {
            self.now += Duration::from_secs_f64(seconds);
            self.memory.tidy_up(self.now);
        }

        /// What the players were told since the last time.
        fn told(&self) -> Vec<String> {
            let mut told = std::mem::take(&mut *self.fake.0.lock().unwrap());
            told.sort();
            told
        }
    }

    #[test]
    fn who_plays_is_paused_and_goes_on_afterwards() {
        let mut t = Test::new();
        t.hush();
        assert_eq!(t.told(), ["look"]);
        t.news(Plays(id("music")));
        t.news(Plays(id("video")));
        assert_eq!(t.told(), ["pause music", "pause video"]);
        t.news(Is(id("music"), Paused));
        t.news(Is(id("video"), Paused));
        t.wait(5.);
        t.go_on();
        assert_eq!(t.told(), ["ask music", "ask video"]);
        t.news(Is(id("music"), Paused));
        assert_eq!(t.told(), ["play music"]);
        t.news(Is(id("video"), Paused));
        assert_eq!(t.told(), ["play video"]);
        // The answers and later changes don't start anyone twice.
        t.news(Is(id("music"), Paused));
        t.news(Is(id("music"), Playing));
        t.news(Played(id("music")));
        t.wait(2.);
        assert_eq!(t.told(), ["rest"]);
        t.news(Is(id("music"), Paused));
        assert_eq!(t.told(), [""; 0]);
    }

    #[test]
    fn nobody_is_paused_after_the_recording() {
        let mut t = Test::new();
        t.hush();
        t.go_on();
        t.news(Plays(id("slow to answer")));
        assert_eq!(t.told(), ["look", "rest"]);
    }

    #[test]
    fn whoever_the_user_started_stopped_or_closed_is_left_alone() {
        for change in [
            Is(id("music"), Playing),
            Is(id("music"), Stopped),
            Gone(id("music")),
        ] {
            // Found out while speaking, or only at the end.
            for early in [true, false] {
                let mut t = Test::speaking(&["music"]);
                t.wait(3.);
                if early {
                    t.news(change.clone());
                    t.go_on();
                } else {
                    t.go_on();
                    t.news(change.clone());
                }
                t.wait(3.);
                t.told().iter().for_each(|told| {
                    assert!(["ask music", "rest"].contains(&told.as_str()), "{told}");
                });
            }
        }
    }

    #[test]
    fn whoever_the_user_started_and_paused_again_stays_paused() {
        let mut t = Test::speaking(&["music"]);
        t.wait(3.);
        t.news(Is(id("music"), Playing));
        t.news(Is(id("music"), Paused));
        t.go_on();
        assert_eq!(t.told(), ["rest"]);
    }

    #[test]
    fn a_player_that_says_it_plays_before_it_pauses_still_goes_on() {
        let mut t = Test::new();
        t.hush();
        t.news(Plays(id("music")));
        t.news(Is(id("music"), Playing));
        t.news(Is(id("music"), Paused));
        t.wait(3.);
        t.go_on();
        t.news(Is(id("music"), Paused));
        assert!(t.told().contains(&"play music".into()));
    }

    #[test]
    fn a_tap_shorter_than_the_pause_takes_still_brings_the_music_back() {
        let mut t = Test::new();
        t.hush();
        t.news(Plays(id("music")));
        t.go_on();
        t.told();
        // The pause arrives only now, so without this it would stay paused.
        t.news(Is(id("music"), Playing));
        assert_eq!(t.told(), ["play music"]);
        t.news(Is(id("music"), Paused));
        assert_eq!(t.told(), [""; 0]);
    }

    #[test]
    fn talking_again_before_anyone_answered_brings_the_music_back_once() {
        let mut t = Test::speaking(&["music"]);
        t.wait(3.);
        t.go_on();
        t.hush();
        t.news(Is(id("music"), Paused));
        assert_eq!(t.told(), ["ask music", "look"]);
        t.go_on();
        t.news(Is(id("music"), Paused));
        assert_eq!(t.told(), ["ask music", "play music"]);
    }

    #[test]
    fn talking_again_while_the_music_is_coming_back_brings_it_back_once() {
        let mut t = Test::speaking(&["music"]);
        t.wait(3.);
        t.go_on();
        t.news(Is(id("music"), Paused));
        t.told();
        t.wait(0.2);
        t.hush();
        assert_eq!(t.told(), ["look", "pause music"]);
        // First it says what was true before it was told, then that it plays,
        // and then it pauses again.
        for status in [Paused, Playing, Paused] {
            t.news(Is(id("music"), status));
        }
        t.wait(3.);
        assert_eq!(t.told(), [""; 0]);
        t.go_on();
        t.news(Is(id("music"), Paused));
        t.wait(3.);
        assert_eq!(t.told(), ["ask music", "play music", "rest"]);
    }

    #[test]
    fn someone_who_was_started_again_is_paused_for_the_next_recording() {
        let mut t = Test::speaking(&["music"]);
        t.wait(3.);
        t.go_on();
        t.hush();
        t.news(Plays(id("music")));
        assert_eq!(t.told(), ["ask music", "look", "pause music"]);
        // But not twice for the same one.
        t.news(Plays(id("music")));
        assert_eq!(t.told(), [""; 0]);
    }

    #[test]
    fn one_that_does_not_answer_is_told_to_go_on_anyway() {
        let mut t = Test::new();
        t.hush();
        t.news(Plays(id("stuck")));
        t.wait(3.);
        t.go_on();
        t.told();
        t.news(Silent(id("stuck")));
        assert_eq!(t.told(), ["play stuck"]);
        // It isn't asked while someone speaks, and nobody else is meant.
        t.news(Silent(id("other")));
        assert_eq!(t.told(), [""; 0]);
    }

    #[test]
    fn quitting_waits_for_the_music_but_not_for_long() {
        /// Has one song on, and answers after a while.
        struct Slow(Fake, Option<Tell>, Duration);
        impl Players for Slow {
            fn start(&mut self, tell: Tell) {
                self.1 = Some(tell);
            }
            fn look(&mut self) {
                self.1.as_ref().unwrap().news(Plays(id("music")));
            }
            fn ask(&mut self, player: &Id) {
                self.0.ask(player);
            }
            fn pause(&mut self, player: &Id) {
                self.0.pause(player);
            }
            fn play(&mut self, player: &Id) {
                self.0.play(player);
                let (tell, player, takes) = (self.1.clone().unwrap(), player.clone(), self.2);
                std::thread::spawn(move || {
                    std::thread::sleep(takes);
                    tell.news(Played(player));
                });
            }
        }
        for (takes, wait) in [(100, 100..500), (60_000, 500..5_000)] {
            let fake = Fake::default();
            let takes = Duration::from_millis(takes);
            let media = Media::start(Box::new(Slow(fake.clone(), None, takes)));
            media.hush();
            while fake.0.lock().unwrap().is_empty() {
                std::thread::sleep(Duration::from_millis(1));
            }
            let started = Instant::now();
            media.finish();
            let took = started.elapsed().as_millis();
            assert!(wait.contains(&took), "{took} ms");
            assert_eq!(*fake.0.lock().unwrap(), ["pause music", "play music"]);
        }
        let started = Instant::now();
        Media::start(Box::new(Fake::default())).finish();
        assert!(started.elapsed() < Duration::from_millis(400));
    }
}
