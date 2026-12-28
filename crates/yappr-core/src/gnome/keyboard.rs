//! A keyboard from the RemoteDesktop portal, for apps whose text fields can't
//! be reached. It only ever pastes: Mutter leaves out every letter that the
//! current keyboard layout doesn't have, without saying so.

use super::{
    bus::{self, Bus, Object},
    insert::Tried,
    memory::Memory,
    portal::{No, Options, Portal, token},
};
use crate::insert::{Environment, tools::Keys};
use std::time::Duration;
use zbus5::zvariant::{ObjectPath, Value};

pub const INTERFACE: &str = "org.freedesktop.portal.RemoteDesktop";
/// Time to read GNOME's question and decide.
const DECIDE: Duration = Duration::from_secs(60);
/// The window with the question closes, and the app gets the keyboard back.
const AFTER_QUESTION: Duration = Duration::from_millis(400);
/// Keys still on their way would get lost with the session.
const LAST_KEYS: Duration = Duration::from_millis(100);

const KEYBOARD: u32 = 1;
const UNTIL_REVOKED: u32 = 2;

const CONTROL: i32 = 0xffe3;
const SHIFT: i32 = 0xffe1;
const V: i32 = 0x76;
const INSERT: i32 = 0xff63;

pub struct Keyboard {
    portal: Portal,
    session: Object,
    /// GNOME gives it again without asking.
    pub remembered: bool,
}

impl Keyboard {
    /// Asks the user, unless they agreed before.
    pub async fn open(environment: &Environment, memory: &Memory) -> Result<Self, String> {
        let bus = Bus::session(environment, bus::ANSWER).await?;
        let portal = Portal::new(bus);
        portal.introduce().await;
        let version = portal.version(INTERFACE).await;
        let version = version
            .map_err(|e| format!("the portal doesn't answer: {e}"))?
            .ok_or("this desktop has no portal for it")?;
        let session = portal
            .create_session(INTERFACE)
            .await
            .map_err(|e| e.to_string())?;
        match start(&portal, &session, version, memory).await {
            Ok(remembered) => Ok(Self {
                portal,
                session,
                remembered,
            }),
            Err(e) => {
                portal.close_session(&session).await;
                if matches!(e, No::Declined) {
                    memory.change(|k| {
                        k.keyboard = None;
                        k.no_keyboard = true;
                    });
                }
                Err(e.to_string())
            }
        }
    }

    pub async fn is_open(&self) -> bool {
        self.portal.is_open(&self.session).await
    }

    pub async fn close(self) {
        async_io::Timer::after(LAST_KEYS).await;
        self.portal.close_session(&self.session).await;
    }

    pub async fn paste(&self, keys: Keys) -> Tried {
        let (held, last): (&[i32], i32) = match keys {
            Keys::CtrlV => (&[CONTROL], V),
            Keys::CtrlShiftV => (&[CONTROL, SHIFT], V),
            Keys::ShiftInsert => (&[SHIFT], INSERT),
        };
        let mut down = Vec::new();
        let mut result = Tried::Done;
        for key in held {
            down.push(*key);
            if let Err(e) = self.key(*key, true).await {
                result = Tried::Nothing(format!("the keyboard is gone: {}", bus::kind(&e)));
                break;
            }
        }
        if result == Tried::Done {
            result = match self.key(last, true).await {
                Ok(()) => Tried::Done,
                Err(e) if bus::did_nothing(&e) => {
                    Tried::Nothing(format!("the key was refused: {}", bus::kind(&e)))
                }
                Err(e) => Tried::Unsure(format!("the key got lost: {}", bus::kind(&e))),
            };
            down.push(last);
        }
        // Whatever happened, no key may stay down.
        for key in down.into_iter().rev() {
            if let Err(e) = self.key(key, false).await {
                log::debug!("a key can't be let go: {}", bus::kind(&e));
            }
        }
        result
    }

    async fn key(&self, symbol: i32, down: bool) -> zbus5::Result<()> {
        let body = (
            ObjectPath::try_from(self.session.path.as_str())?,
            Options::new(),
            symbol,
            u32::from(down),
        );
        self.portal
            .call(INTERFACE, "NotifyKeyboardKeysym", &body)
            .await
    }
}

/// Whether GNOME will remember the answer.
async fn start(
    portal: &Portal,
    session: &Object,
    version: u32,
    memory: &Memory,
) -> Result<bool, No> {
    let path = ObjectPath::try_from(session.path.as_str()).map_err(zbus5::Error::from)?;
    let known = memory.get().keyboard;
    let request = token();
    let mut options = Options::from([
        ("handle_token", request.as_str().into()),
        ("types", KEYBOARD.into()),
    ]);
    if version >= 2 {
        options.insert("persist_mode", UNTIL_REVOKED.into());
        if let Some(known) = &known {
            options.insert("restore_token", known.as_str().into());
        }
    }
    portal
        .request(
            INTERFACE,
            "SelectDevices",
            &request,
            &(&path, options),
            bus::ANSWER,
        )
        .await?;

    let request = token();
    let options = Options::from([("handle_token", request.as_str().into())]);
    let asked = std::time::Instant::now();
    let answer = portal
        .request(INTERFACE, "Start", &request, &(&path, "", options), DECIDE)
        .await?;
    let next = match answer.get("restore_token").map(|v| &**v) {
        Some(Value::Str(s)) => Some(s.to_string()),
        _ => None,
    };
    let remembered = next.is_some();
    // Tokens work once, so the new one replaces the old one at once.
    memory.change(|k| {
        k.keyboard = next;
        k.no_keyboard = false;
    });
    match answer.get("devices").map(|v| &**v) {
        Some(Value::U32(devices)) if devices & KEYBOARD != 0 => {}
        _ => return Err(No::Failed("GNOME didn't include the keyboard".into())),
    }
    if known.is_none() || asked.elapsed() > Duration::from_secs(1) {
        async_io::Timer::after(AFTER_QUESTION).await;
    }
    Ok(remembered)
}
