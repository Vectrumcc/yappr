//! Yappr's key on GNOME. The GlobalShortcuts portal tells when it goes down
//! and up, so holding it to talk works. GNOME asks the user once and from
//! then on owns the key: it can only be changed in GNOME's own window.

use super::{
    News, Shortcut,
    bus::{Bus, Object},
    memory::Memory,
    portal::{self, No, Options, Portal, token},
};
use crate::insert::Environment;
use futures_util::{
    StreamExt,
    stream::{Stream, select},
};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedReceiver;
use zbus::{
    MatchRule, Message,
    message::Type,
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value},
};

pub const INTERFACE: &str = "org.freedesktop.portal.GlobalShortcuts";
/// After logging in, the portal may still have to start.
const PATIENCE: Duration = Duration::from_secs(10);
/// Time to read GNOME's question and maybe choose another key.
const DECIDE: Duration = Duration::from_secs(300);
const BETWEEN_TRIES: Duration = Duration::from_secs(5);
const TRIES: u32 = 5;

const TALK: &str = "talk";
const CANCEL: &str = "cancel";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Talk,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pressed {
    pub key: Key,
    /// `false` when it's let go.
    pub down: bool,
}

/// What the running shortcut can be told.
#[derive(Debug)]
pub enum Order {
    /// Show GNOME's window for changing the key.
    Change,
}

/// Turns "SUPER + CTRL + space" into the portal's "LOGO+CTRL+space". `None`
/// for keys that have no name there; the user then picks one in GNOME's
/// question.
pub fn trigger(key: &str) -> Option<String> {
    let mut parts: Vec<&str> = key.split('+').map(str::trim).collect();
    let name = key_name(parts.pop()?)?;
    let mut trigger = String::new();
    for part in parts {
        let modifier = match part.to_uppercase().as_str() {
            "SUPER" | "LOGO" | "WIN" | "MOD4" => "LOGO",
            "CTRL" | "CONTROL" => "CTRL",
            "ALT" | "MOD1" => "ALT",
            "SHIFT" => "SHIFT",
            _ => return None,
        };
        trigger += modifier;
        trigger.push('+');
    }
    Some(trigger + &name)
}

/// The same with Shift, for cancelling.
fn cancel_trigger(key: &str) -> Option<String> {
    let has_shift = key
        .split('+')
        .any(|p| p.trim().eq_ignore_ascii_case("shift"));
    (!has_shift).then(|| trigger(&format!("SHIFT + {key}")))?
}

/// Hyprland doesn't mind how a key is written, but the portal does.
fn key_name(key: &str) -> Option<String> {
    const NAMES: [&str; 17] = [
        "space",
        "Insert",
        "Pause",
        "Return",
        "Tab",
        "Escape",
        "Print",
        "Home",
        "End",
        "Delete",
        "BackSpace",
        "Menu",
        "Page_Up",
        "Page_Down",
        "Scroll_Lock",
        "Caps_Lock",
        "Num_Lock",
    ];
    if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    if let Some(name) = NAMES.iter().find(|n| n.eq_ignore_ascii_case(key)) {
        return Some((*name).to_owned());
    }
    let is_function = key[1..].parse::<u8>().is_ok() && key.starts_with(['f', 'F']);
    Some(if key.len() == 1 {
        key.to_lowercase()
    } else if is_function {
        key.to_uppercase()
    } else {
        key.to_owned()
    })
}

/// Finds the key in what GNOME says about it, such as "Press <Super>F8". The
/// words around it are translated, so only what is certainly a key counts.
fn key_in(description: &str, suggested: &str) -> Option<String> {
    let word = description
        .split_whitespace()
        .find(|w| w.starts_with('<') || w.eq_ignore_ascii_case(suggested))?;
    let (modifiers, name) = word.rsplit_once('>').unwrap_or(("", word));
    let modifiers = modifiers.to_lowercase();
    let mut known = 0;
    let mut key = String::new();
    for (theirs, ours) in [
        (["<super", "<mod4"], "SUPER"),
        (["<ctrl", "<control"], "CTRL"),
        (["<alt", "<mod1"], "ALT"),
        (["<shift", "<shft"], "SHIFT"),
    ] {
        if modifiers.split('>').any(|m| theirs.iter().any(|t| m == *t)) {
            known += 1;
            key += ours;
            key += " + ";
        }
    }
    let all = modifiers.split('>').filter(|m| !m.is_empty()).count();
    (known == all && !name.is_empty()).then(|| key + name)
}

/// Holding a key can repeat it. Only the first press counts.
#[derive(Default)]
struct Held {
    talk: Option<Instant>,
    cancel: Option<Instant>,
}

/// Longer than the pause before a key starts to repeat. After it, a press is
/// a new one even if letting go was never reported.
const REPEATS_WITHIN: Duration = Duration::from_millis(1500);

impl Held {
    fn is_news(&mut self, pressed: Pressed, now: Instant) -> bool {
        let last = match pressed.key {
            Key::Talk => &mut self.talk,
            Key::Cancel => &mut self.cancel,
        };
        if !pressed.down {
            *last = None;
            return true;
        }
        let repeated = last.is_some_and(|t| now.duration_since(t) < REPEATS_WITHIN);
        *last = Some(now);
        !repeated
    }
}

/// Why listening ended.
enum End {
    /// There's nothing to wait for.
    Over,
    /// The portal restarted. The key works again after asking it anew.
    Gone,
}

/// Listens until `orders` is closed or the key can't be had. Runs on a thread
/// of its own. `ask` allows a question on the screen.
pub fn listen(
    environment: &Environment,
    memory: &Memory,
    key: &str,
    ask: bool,
    mut orders: UnboundedReceiver<Order>,
    tell: &dyn Fn(News),
) {
    if !ask && !memory.get().shortcut {
        // Only finds out whether it could be asked. No answer isn't a no.
        let version = async_io::block_on(async {
            let bus = Bus::session(environment, PATIENCE).await.ok()?;
            Portal::new(bus).version(INTERFACE).await.ok()
        });
        let state = match version {
            Some(None) => Shortcut::Missing,
            _ => Shortcut::Off,
        };
        tell(News::Shortcut(state));
        return;
    }
    if !memory.get().shortcut {
        tell(News::Shortcut(Shortcut::Asking));
    }
    async_io::block_on(async {
        let mut tries = 0;
        loop {
            let started = Instant::now();
            match hold(environment, memory, key, &mut orders, tell).await {
                Ok(End::Over) => return,
                Ok(End::Gone) => log::info!("the key is gone; asking GNOME for it again"),
                Err(No::Failed(e)) if memory.get().shortcut => {
                    log::warn!("GNOME doesn't give Yappr its key: {e}");
                }
                Err(e) => {
                    log::info!("GNOME doesn't give Yappr a key: {e}");
                    memory.change(|k| k.shortcut = false);
                    tell(News::Shortcut(Shortcut::Refused));
                    return;
                }
            }
            if started.elapsed() > Duration::from_secs(60) {
                tries = 0;
            }
            tries += 1;
            if tries >= TRIES || orders.is_closed() {
                tell(News::Shortcut(Shortcut::Refused));
                return;
            }
            async_io::Timer::after(BETWEEN_TRIES).await;
        }
    });
}

async fn hold(
    environment: &Environment,
    memory: &Memory,
    key: &str,
    orders: &mut UnboundedReceiver<Order>,
    tell: &dyn Fn(News),
) -> Result<End, No> {
    let bus = Bus::session(environment, PATIENCE)
        .await
        .map_err(No::Failed)?;
    let portal = Portal::new(bus);
    portal.introduce().await;
    let Some(version) = portal.version(INTERFACE).await? else {
        tell(News::Shortcut(Shortcut::Missing));
        return Ok(End::Over);
    };
    let session = portal.create_session(INTERFACE).await?;
    let result = listen_in(&portal, &session, version, memory, key, orders, tell).await;
    portal.close_session(&session).await;
    result
}

async fn listen_in(
    portal: &Portal,
    session: &Object,
    version: u32,
    memory: &Memory,
    key: &str,
    orders: &mut UnboundedReceiver<Order>,
    tell: &dyn Fn(News),
) -> Result<End, No> {
    // Listening comes first, or a quick press would be missed.
    let mut signals = signals(&portal.bus, session).await?;
    let on = |shortcuts: &[(String, Option<String>)]| {
        let talk = shortcuts.iter().find(|(id, _)| id == TALK);
        let words = talk.and_then(|(_, words)| words.as_deref());
        Shortcut::On {
            key: words.and_then(|w| key_in(w, key)),
            can_change: version >= 2,
        }
    };
    let shortcuts = bind(portal, session, key).await?;
    memory.change(|k| k.shortcut = true);
    tell(News::Shortcut(on(&shortcuts)));

    let mut held = Held::default();
    loop {
        tokio::select! {
            order = orders.recv() => match order {
                None => return Ok(End::Over),
                Some(Order::Change) => {
                    let path = ObjectPath::try_from(session.path.as_str())
                        .map_err(zbus::Error::from)?;
                    let body = (path, "", Options::new());
                    if let Err(e) = portal.call(INTERFACE, "ConfigureShortcuts", &body).await {
                        log::warn!("GNOME can't show its window for keys: {e}");
                    }
                }
            },
            signal = signals.next() => match signal.map(|m| understand(&m, session)) {
                None | Some(Heard::End) => return Ok(End::Gone),
                Some(Heard::Pressed(pressed)) => {
                    if held.is_news(pressed, Instant::now()) {
                        tell(News::Key(pressed));
                    }
                }
                Some(Heard::Changed(shortcuts)) => tell(News::Shortcut(on(&shortcuts))),
                Some(Heard::Other) => {}
            },
        }
    }
}

/// The names of the keys, with what GNOME says about each.
async fn bind(
    portal: &Portal,
    session: &Object,
    key: &str,
) -> Result<Vec<(String, Option<String>)>, No> {
    let describe = |words: &'static str, trigger: Option<String>| {
        let mut about = Options::from([("description", words.into())]);
        if let Some(trigger) = trigger {
            about.insert("preferred_trigger", trigger.into());
        }
        about
    };
    let wanted = vec![
        (TALK, describe("Talk", trigger(key))),
        (
            CANCEL,
            describe("Throw the recording away", cancel_trigger(key)),
        ),
    ];
    let request = token();
    let options = Options::from([("handle_token", request.as_str().into())]);
    let path = ObjectPath::try_from(session.path.as_str()).map_err(zbus::Error::from)?;
    let answer = portal
        .request(
            INTERFACE,
            "BindShortcuts",
            &request,
            &(path, wanted, "", options),
            DECIDE,
        )
        .await?;
    let shortcuts = answer.get("shortcuts").map(|v| &**v);
    Ok(shortcuts.map(names_in).unwrap_or_default())
}

/// Takes apart a list of names, each with a dictionary.
fn names_in(shortcuts: &Value<'_>) -> Vec<(String, Option<String>)> {
    let Value::Array(all) = shortcuts else {
        return Vec::new();
    };
    let one = |shortcut: &Value<'_>| {
        let Value::Structure(s) = shortcut else {
            return None;
        };
        let [Value::Str(id), Value::Dict(about)] = s.fields() else {
            return None;
        };
        let words = about.iter().find_map(|(name, value)| {
            let value = match value {
                Value::Value(inner) => inner,
                other => other,
            };
            match (name, value) {
                (Value::Str(n), Value::Str(v)) if n.as_str() == "trigger_description" => {
                    Some(v.to_string())
                }
                _ => None,
            }
        });
        Some((id.to_string(), words))
    };
    all.iter().filter_map(one).collect()
}

enum Heard {
    Pressed(Pressed),
    Changed(Vec<(String, Option<String>)>),
    End,
    Other,
}

/// The key, the end of the session, and the end of the portal.
async fn signals(
    bus: &Bus,
    session: &Object,
) -> zbus::Result<impl Stream<Item = Message> + Unpin + use<>> {
    let signal = || MatchRule::builder().msg_type(Type::Signal);
    let keys = signal().interface(INTERFACE)?.build();
    let closed = signal()
        .interface("org.freedesktop.portal.Session")?
        .path(session.path.as_str())?
        .build();
    let owner = signal()
        .interface("org.freedesktop.DBus")?
        .member("NameOwnerChanged")?
        .add_arg(portal::NAME)?
        .build();
    let all = select(
        bus.listen(keys).await?,
        select(bus.listen(closed).await?, bus.listen(owner).await?),
    );
    Ok(all.filter_map(|m| std::future::ready(m.ok())))
}

fn understand(signal: &Message, session: &Object) -> Heard {
    let header = signal.header();
    let member = header.member().map(|m| m.as_str()).unwrap_or_default();
    let body = signal.body();
    match member {
        "Activated" | "Deactivated" => {
            type Body = (
                OwnedObjectPath,
                String,
                u64,
                std::collections::HashMap<String, OwnedValue>,
            );
            let Ok((from, id, ..)) = body.deserialize::<Body>() else {
                return Heard::Other;
            };
            let key = match id.as_str() {
                TALK => Key::Talk,
                CANCEL => Key::Cancel,
                _ => return Heard::Other,
            };
            if from.as_str() != session.path {
                return Heard::Other;
            }
            Heard::Pressed(Pressed {
                key,
                down: member == "Activated",
            })
        }
        "ShortcutsChanged" => {
            type About = std::collections::HashMap<String, OwnedValue>;
            let Ok((from, all)) = body.deserialize::<(OwnedObjectPath, Vec<(String, About)>)>()
            else {
                return Heard::Other;
            };
            if from.as_str() != session.path {
                return Heard::Other;
            }
            let words = |about: &About| match about.get("trigger_description").map(|v| &**v) {
                Some(Value::Str(s)) => Some(s.to_string()),
                _ => None,
            };
            Heard::Changed(all.iter().map(|(id, a)| (id.clone(), words(a))).collect())
        }
        "Closed" | "NameOwnerChanged" => Heard::End,
        _ => Heard::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_spelled_the_way_the_portal_wants() {
        let cases = [
            ("F8", "F8"),
            ("f12", "F12"),
            ("SUPER + CTRL + space", "LOGO+CTRL+space"),
            ("SUPER + CTRL + ALT + SHIFT + D", "LOGO+CTRL+ALT+SHIFT+d"),
            ("super+SPACE", "LOGO+space"),
            ("insert", "Insert"),
            ("SHIFT + Page_Down", "SHIFT+Page_Down"),
            ("XF86AudioMicMute", "XF86AudioMicMute"),
        ];
        for (ours, theirs) in cases {
            assert_eq!(trigger(ours).as_deref(), Some(theirs), "{ours}");
        }
        for odd in ["", "SUPER +", "code:202", "mouse:275", "HYPER + a", "ü"] {
            assert_eq!(trigger(odd), None, "{odd}");
        }
    }

    #[test]
    fn cancelling_adds_shift_unless_it_is_taken() {
        assert_eq!(cancel_trigger("F8").as_deref(), Some("SHIFT+F8"));
        let with_super = cancel_trigger("SUPER + space");
        assert_eq!(with_super.as_deref(), Some("SHIFT+LOGO+space"));
        assert_eq!(cancel_trigger("SHIFT + F8"), None);
        assert_eq!(cancel_trigger("code:202"), None);
    }

    #[test]
    fn the_key_is_found_in_translated_words() {
        let key = |words| key_in(words, "F8");
        assert_eq!(key("Press F8").as_deref(), Some("F8"));
        assert_eq!(key("F8 drücken").as_deref(), Some("F8"));
        assert_eq!(
            key("Press <Super><Control>space").as_deref(),
            Some("SUPER + CTRL + space")
        );
        assert_eq!(
            key("Press <shift><alt>a or <super>b").as_deref(),
            Some("ALT + SHIFT + a")
        );
        // Not guessed: the words could be anything.
        assert_eq!(key("Press F9"), None);
        assert_eq!(key("Press <hyper>a"), None);
        assert_eq!(key(""), None);
    }

    #[test]
    fn a_repeating_key_counts_once() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let talk = |down| Pressed {
            key: Key::Talk,
            down,
        };
        let mut held = Held::default();
        assert!(held.is_news(talk(true), at(0)));
        assert!(!held.is_news(talk(true), at(500)));
        assert!(!held.is_news(talk(true), at(530)));
        let cancel = Pressed {
            key: Key::Cancel,
            down: true,
        };
        assert!(held.is_news(cancel, at(540)));
        assert!(held.is_news(talk(false), at(600)));
        assert!(held.is_news(talk(true), at(610)));
        // Letting go was never reported, but this is clearly a new press.
        assert!(held.is_news(talk(true), at(9000)));
    }
}
