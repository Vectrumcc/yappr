//! Yappr's icon in the desktop's tray: the logo, an ear while recording and a
//! brain while transcribing.
//!
//! The bar asks for the picture over D-Bus and is told when there is another
//! one. One thread takes care of that. Without a bar that has a tray it waits
//! for one, and nobody waits for it.

use crate::{desktop::variable, insert::Environment, media::address_in, view::Phase};
use futures_util::StreamExt;
use resvg::{
    tiny_skia::{self, Transform},
    usvg::{Options, Tree},
};
use std::time::Duration;
use tokio::sync::watch;
use zbus::{MatchRule, MessageStream, message::Type, object_server::SignalEmitter};

const PATH: &str = "/StatusNotifierItem";
/// Keeps the list of icons. It comes and goes with the bar.
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
/// How long the bar may take for an answer.
const PATIENCE: Duration = Duration::from_secs(2);
/// Bars take the one that fits best and scale it.
const SIZES: [u32; 6] = [16, 22, 24, 32, 48, 64];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Picture {
    Logo,
    Ear,
    Brain,
}

impl From<Phase> for Picture {
    fn from(phase: Phase) -> Self {
        match phase {
            Phase::Idle => Self::Logo,
            Phase::Recording => Self::Ear,
            Phase::Transcribing | Phase::Inserting => Self::Brain,
        }
    }
}

impl Picture {
    fn svg(self) -> &'static str {
        match self {
            Self::Logo => include_str!("../../../assets/logo/yappr.svg"),
            Self::Ear => include_str!("../../../assets/tray/ear.svg"),
            Self::Brain => include_str!("../../../assets/tray/brain.svg"),
        }
    }

    fn words(self) -> &'static str {
        match self {
            Self::Logo => "Ready",
            Self::Ear => "Recording",
            Self::Brain => "Transcribing",
        }
    }
}

/// Width, height, and for each pixel its opacity, red, green and blue.
type Pixels = (i32, i32, Vec<u8>);

fn draw(picture: Picture) -> Vec<Pixels> {
    let tree = Tree::from_str(picture.svg(), &Options::default())
        .expect("the pictures are part of the program");
    let draw = |size: u32| {
        let mut canvas = tiny_skia::Pixmap::new(size, size)?;
        let scale = size as f32 / tree.size().width();
        let scale = Transform::from_scale(scale, scale);
        resvg::render(&tree, scale, &mut canvas.as_mut());
        let pixels = canvas.pixels().iter().flat_map(|p| {
            let c = p.demultiply();
            [c.alpha(), c.red(), c.green(), c.blue()]
        });
        Some((size as i32, size as i32, pixels.collect()))
    };
    SIZES.into_iter().filter_map(draw).collect()
}

/// What the thread should do by now. Only the newest counts.
#[derive(Clone)]
struct Wanted {
    /// Where the desktop's D-Bus is. `None` until there is a desktop.
    address: Option<String>,
    picture: Picture,
}

pub struct Tray(watch::Sender<Wanted>);

impl Tray {
    /// `open` is called when someone clicks the icon.
    pub fn start(open: impl Fn() + Send + Sync + Clone + 'static) -> Self {
        let (tell, wanted) = watch::channel(Wanted {
            address: None,
            picture: Picture::Logo,
        });
        let thread = std::thread::Builder::new().name("tray".into());
        if let Err(e) = thread.spawn(move || zbus::block_on(run(wanted, open))) {
            log::warn!("there is no tray icon: {e}");
        }
        Self(tell)
    }

    pub fn show(&self, phase: Phase) {
        let picture = phase.into();
        self.0.send_if_modified(|wanted| {
            let changed = wanted.picture != picture;
            wanted.picture = picture;
            changed
        });
    }

    pub fn set_environment(&self, environment: &Environment) {
        let address = address_in(|name| variable(environment, name).map(str::to_owned));
        self.0.send_if_modified(|wanted| {
            let changed = wanted.address != address;
            wanted.address = address;
            changed
        });
    }
}

async fn run(mut wanted: watch::Receiver<Wanted>, open: impl Fn() + Send + Sync + Clone + 'static) {
    loop {
        let address = wanted.borrow_and_update().address.clone();
        if let Some(address) = &address
            && let Err(e) = be_there(address, &mut wanted, open.clone()).await
        {
            log::warn!("there is no tray icon: {e}");
        }
        // Only another desktop makes another try worth it.
        if wanted.wait_for(|w| w.address != address).await.is_err() {
            return;
        }
    }
}

/// Returns when the desktop is another one.
async fn be_there(
    address: &str,
    wanted: &mut watch::Receiver<Wanted>,
    open: impl Fn() + Send + Sync + 'static,
) -> zbus::Result<()> {
    let picture = wanted.borrow().picture;
    let item = Item {
        open: Box::new(open),
        picture,
        pixels: draw(picture),
    };
    let name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
    let connection = zbus::connection::Builder::address(address)
        .method_timeout(PATIENCE)
        .serve_at(PATH, item)
        .name(name.as_str())
        .build()
        .await?;
    let item = connection
        .object_server()
        .interface::<_, Item>(PATH)
        .await?;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")
        .interface("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .add_arg(WATCHER)
        .build()?;
    let mut bars = MessageStream::for_match_rule(rule, &connection, None).await?;
    let sign_up = || async {
        let path = "/StatusNotifierWatcher";
        let method = "RegisterStatusNotifierItem";
        let answer = connection
            .call_method(Some(WATCHER), path, Some(WATCHER), method, &name.as_str())
            .await;
        if let Err(e) = answer {
            log::debug!("no tray takes the icon: {e}");
        }
    };
    sign_up().await;
    loop {
        tokio::select! {
            bar = bars.next() => {
                let Some(bar) = bar else { return Ok(()) };
                let bar = bar?;
                let body = bar.body();
                let (_, _, owner): (&str, &str, &str) = body.deserialize()?;
                // A new bar knows nothing of the icons the last one had.
                if !owner.is_empty() {
                    sign_up().await;
                }
            }
            changed = wanted.changed() => {
                if changed.is_err() {
                    return Ok(());
                }
                let now = wanted.borrow_and_update().clone();
                if now.address.as_deref() != Some(address) {
                    return Ok(());
                }
                let pixels = draw(now.picture);
                {
                    let mut item = item.get_mut().await;
                    item.picture = now.picture;
                    item.pixels = pixels;
                }
                Item::new_icon(item.signal_emitter()).await?;
                Item::new_tool_tip(item.signal_emitter()).await?;
            }
        }
    }
}

/// What the bar sees.
struct Item {
    open: Box<dyn Fn() + Send + Sync>,
    picture: Picture,
    /// Bars ask more than once.
    pixels: Vec<Pixels>,
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    #[zbus(property)]
    fn id(&self) -> &str {
        "yappr"
    }

    #[zbus(property)]
    fn title(&self) -> &str {
        "Yappr"
    }

    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }

    /// With a name, the bar would look for a picture of its own.
    #[zbus(property)]
    fn icon_name(&self) -> &str {
        ""
    }

    #[zbus(property(emits_changed_signal = "false"))]
    fn icon_pixmap(&self) -> &[Pixels] {
        &self.pixels
    }

    /// The name and pixels of a picture, then the title and the text.
    #[zbus(property(emits_changed_signal = "false"))]
    fn tool_tip(&self) -> (&str, Vec<Pixels>, &str, &str) {
        ("", Vec::new(), "Yappr", self.picture.words())
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    fn activate(&self, _x: i32, _y: i32) {
        (self.open)();
    }

    /// There is no menu, and a click that does nothing looks broken.
    fn context_menu(&self, _x: i32, _y: i32) {
        (self.open)();
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {
        (self.open)();
    }

    fn scroll(&self, _delta: i32, _orientation: &str) {}

    #[zbus(signal)]
    async fn new_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_tool_tip(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}
