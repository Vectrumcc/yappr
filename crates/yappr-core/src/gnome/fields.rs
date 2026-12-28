//! The text field that has the keyboard, reached the way screen readers reach
//! it (AT-SPI).
//!
//! Nothing that is read from another app is logged or kept, only how long a
//! text is and where the cursor stands.

use super::{
    bus::{self, Bus, Object, within},
    insert::Tried,
};
use crate::insert::{Environment, is_terminal};
use futures_util::future::{join, join_all};
use std::{collections::HashMap, time::Duration};
use zbus5::zvariant::OwnedObjectPath;

const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const TEXT: &str = "org.a11y.atspi.Text";
const EDITABLE: &str = "org.a11y.atspi.EditableText";
const ROOT: &str = "/org/a11y/atspi/accessible/root";
const NOBODY: &str = "/org/a11y/atspi/null";

/// Positions in the list of states, from `atspi-constants.h`.
const IS_ACTIVE: u32 = 1;
const IS_EDITABLE: u32 = 7;
const IS_FOCUSED: u32 = 12;
const IS_SHOWING: u32 = 25;
const TERMINAL: u32 = 60;

/// Finding the field. An app that hangs mustn't hold up the others.
const SEARCH: Duration = Duration::from_millis(1500);
const PER_APP: Duration = Duration::from_millis(500);
/// Large pages have more parts than are worth looking at.
const MOST_PARTS: usize = 4000;
const AT_ONCE: usize = 64;
/// Several questions to one app, together.
const READ: Duration = Duration::from_secs(2);
/// Some apps insert the text a moment after they said so.
const SETTLE: Duration = Duration::from_millis(600);

/// Whether apps are asked to show their text fields at all.
pub async fn are_shown(session: &Bus) -> zbus5::Result<bool> {
    session
        .get(&service(), "org.a11y.Status", "IsEnabled")
        .await
}

fn service() -> Object {
    Object::new("org.a11y.Bus", "/org/a11y/bus")
}

/// Where the keyboard is.
pub struct Focus {
    bus: Bus,
    /// The only editable field with the keyboard, if there is exactly one.
    field: Option<Object>,
    pub terminal: bool,
}

impl Focus {
    pub async fn find(environment: &Environment) -> Result<Self, String> {
        let session = Bus::session(environment, bus::ANSWER).await?;
        match are_shown(&session).await {
            Ok(true) => {}
            Ok(false) => return Err("apps don't show their text fields".into()),
            Err(e) => return Err(format!("there is no accessibility service: {e}")),
        }
        let address: String = session
            .call(&service(), "org.a11y.Bus", "GetAddress", &())
            .await
            .map_err(|e| format!("there is no accessibility bus: {e}"))?;
        let bus = Bus::at(&address, bus::ANSWER).await?;
        within(SEARCH, search(bus))
            .await
            .ok_or("looking for the text field took too long")?
            .map_err(|e| format!("the text field can't be found: {}", bus::kind(&e)))
    }

    /// Puts `text` where the cursor is. Everything before the one call that
    /// inserts only reads, so any trouble there means nothing has happened.
    pub async fn insert(&self, text: &str) -> Tried {
        let Some(field) = &self.field else {
            return Tried::Nothing("no text field has the keyboard".into());
        };
        let before = match within(READ, self.read(field)).await {
            Some(Ok(before)) => before,
            Some(Err(e)) => return Tried::Nothing(e),
            None => return Tried::Nothing("the app is too slow".into()),
        };
        let answer: zbus5::Result<bool> = self
            .bus
            .call(
                field,
                EDITABLE,
                "InsertText",
                &(before.cursor, text, before.toolkit_length(text)),
            )
            .await;
        match answer {
            Err(e) if bus::did_nothing(&e) => {
                return Tried::Nothing(format!("the app can't insert: {}", bus::kind(&e)));
            }
            Err(e) => {
                return Tried::Unsure(format!("the app didn't confirm: {}", bus::kind(&e)));
            }
            Ok(_) => {}
        }
        let after = within(READ, self.settled_length(field, before.length)).await;
        let after = after.flatten();
        match (answer, after) {
            (_, Some(after)) if after != before.length => {
                let moving = self.move_cursor(field, before.cursor, after - before.length);
                within(READ, moving).await;
                Tried::Done
            }
            (Ok(false), Some(_)) => Tried::Nothing("the app refused".into()),
            // Many apps always say yes.
            _ => Tried::Unsure("the text didn't show up in the app".into()),
        }
    }

    async fn read(&self, field: &Object) -> Result<Before, String> {
        let bus = &self.bus;
        let reading = |e: zbus5::Error| format!("the field can't be read: {}", bus::kind(&e));
        let cursor: i32 = bus.get(field, TEXT, "CaretOffset").await.map_err(reading)?;
        if cursor < 0 {
            return Err("the app doesn't say where the cursor is".into());
        }
        // Inserting next to a selection isn't what typing would do. Pressing
        // keys replaces it, so that's left to the keyboard.
        let selections: i32 = bus
            .call(field, TEXT, "GetNSelections", &())
            .await
            .map_err(reading)?;
        for n in 0..selections {
            let (start, end): (i32, i32) = bus
                .call(field, TEXT, "GetSelection", &(n,))
                .await
                .map_err(reading)?;
            if start != end {
                return Err("something is selected".into());
            }
        }
        let length = bus
            .get(field, TEXT, "CharacterCount")
            .await
            .map_err(reading)?;
        let app = Object::new(&field.app, ROOT);
        let toolkit: String = bus
            .get(&app, "org.a11y.atspi.Application", "ToolkitName")
            .await
            .map_err(reading)?;
        Ok(Before {
            cursor,
            length,
            counts_utf16: toolkit.to_lowercase().starts_with("qt"),
        })
    }

    /// The length once it differs from `before`, or the same if it doesn't.
    async fn settled_length(&self, field: &Object, before: i32) -> Option<i32> {
        let started = std::time::Instant::now();
        loop {
            let now: i32 = self.bus.get(field, TEXT, "CharacterCount").await.ok()?;
            if now != before || started.elapsed() >= SETTLE {
                return Some(now);
            }
            async_io::Timer::after(Duration::from_millis(30)).await;
        }
    }

    /// Some toolkits leave the cursor in front of the new text. The next
    /// dictation would then land there as well.
    async fn move_cursor(&self, field: &Object, before: i32, inserted: i32) {
        let now: zbus5::Result<i32> = self.bus.get(field, TEXT, "CaretOffset").await;
        if now.is_ok_and(|now| now == before) && inserted > 0 {
            let moved: zbus5::Result<bool> = self
                .bus
                .call(field, TEXT, "SetCaretOffset", &(before + inserted,))
                .await;
            if let Err(e) = moved {
                log::debug!("the cursor can't be moved: {}", bus::kind(&e));
            }
        }
    }
}

struct Before {
    cursor: i32,
    length: i32,
    counts_utf16: bool,
}

impl Before {
    /// GTK and most others want bytes. Qt wants UTF-16 units, and would fill
    /// up a text that is shorter than announced.
    fn toolkit_length(&self, text: &str) -> i32 {
        let length = if self.counts_utf16 {
            text.encode_utf16().count()
        } else {
            text.len()
        };
        i32::try_from(length).unwrap_or(i32::MAX)
    }
}

fn has(states: &[u32], state: u32) -> bool {
    let word = states.get((state / 32) as usize).copied().unwrap_or(0);
    word & (1 << (state % 32)) != 0
}

async fn states(bus: &Bus, of: &Object) -> zbus5::Result<Vec<u32>> {
    bus.call(of, ACCESSIBLE, "GetState", &()).await
}

async fn children(bus: &Bus, of: &Object) -> zbus5::Result<Vec<Object>> {
    let found: Vec<(String, OwnedObjectPath)> =
        bus.call(of, ACCESSIBLE, "GetChildren", &()).await?;
    Ok(found
        .into_iter()
        .map(Object::from)
        .filter(|o| o.path != NOBODY)
        .collect())
}

async fn search(bus: Bus) -> zbus5::Result<Focus> {
    let registry = Object::new("org.a11y.atspi.Registry", ROOT);
    let apps = children(&bus, &registry).await?;
    let looking = apps.iter().map(|app| async {
        within(PER_APP, active_windows(&bus, app))
            .await
            .unwrap_or_default()
    });
    let windows: Vec<Object> = join_all(looking).await.into_iter().flatten().collect();
    let focused = join_all(windows.iter().map(|w| focused_in(&bus, w))).await;
    let focused: Vec<Object> = focused.into_iter().flatten().collect();

    let mut terminal = false;
    let mut fields = Vec::new();
    for object in focused {
        let role: zbus5::Result<u32> = bus.call(&object, ACCESSIBLE, "GetRole", &()).await;
        if role.is_ok_and(|r| r == TERMINAL) {
            terminal = true;
        } else if is_field(&bus, &object).await && !fields.contains(&object) {
            fields.push(object);
        }
    }
    // Terminals that show nothing of themselves still have a name.
    for window in &windows {
        let app = Object::new(&window.app, ROOT);
        let name: zbus5::Result<String> = bus.get(&app, ACCESSIBLE, "Name").await;
        terminal |= name.is_ok_and(|n| is_terminal(&n));
    }
    // With two of them, one app isn't telling the truth, and guessing could
    // put the text into the wrong one.
    let field = match fields.len() {
        1 if !terminal => fields.pop(),
        _ => None,
    };
    Ok(Focus {
        bus,
        field,
        terminal,
    })
}

async fn active_windows(bus: &Bus, app: &Object) -> Vec<Object> {
    let windows = children(bus, app).await.unwrap_or_default();
    let states = join_all(windows.iter().map(|w| states(bus, w))).await;
    windows
        .into_iter()
        .zip(states)
        .filter(|(_, states)| states.as_ref().is_ok_and(|s| has(s, IS_ACTIVE)))
        .map(|(window, _)| window)
        .collect()
}

async fn is_field(bus: &Bus, object: &Object) -> bool {
    let states = states(bus, object).await;
    let interfaces: zbus5::Result<Vec<String>> =
        bus.call(object, ACCESSIBLE, "GetInterfaces", &()).await;
    states.is_ok_and(|s| has(&s, IS_EDITABLE))
        && interfaces.is_ok_and(|all| {
            [TEXT, EDITABLE]
                .iter()
                .all(|wanted| all.iter().any(|i| i == wanted))
        })
}

/// What has the keyboard in `window`. Asking the app to search is quicker,
/// but not every app can.
async fn focused_in(bus: &Bus, window: &Object) -> Vec<Object> {
    const ALL: i32 = 1;
    let rule = (
        vec![1i32 << IS_FOCUSED, 0],
        ALL,
        HashMap::<&str, &str>::new(),
        ALL,
        Vec::<i32>::new(),
        ALL,
        Vec::<&str>::new(),
        ALL,
        false,
    );
    let found: zbus5::Result<Vec<(String, OwnedObjectPath)>> = bus
        .call(
            window,
            "org.a11y.atspi.Collection",
            "GetMatches",
            &(rule, 1u32, 8i32, true),
        )
        .await;
    match found {
        Ok(found) if !found.is_empty() => found.into_iter().map(Object::from).collect(),
        _ => walk(bus, window).await,
    }
}

/// Looks at everything that can be seen in `window`, level by level.
async fn walk(bus: &Bus, window: &Object) -> Vec<Object> {
    let mut waiting = vec![window.clone()];
    let mut seen = 0;
    while !waiting.is_empty() && seen < MOST_PARTS {
        let batch: Vec<Object> = waiting.drain(..waiting.len().min(AT_ONCE)).collect();
        seen += batch.len();
        let looked = join_all(
            batch
                .iter()
                .map(|object| join(states(bus, object), children(bus, object))),
        )
        .await;
        let mut focused = Vec::new();
        for (object, (states, children)) in batch.into_iter().zip(looked) {
            let Ok(states) = states else { continue };
            if has(&states, IS_FOCUSED) && object != *window {
                focused.push(object);
            } else if has(&states, IS_SHOWING) || object == *window {
                waiting.extend(children.unwrap_or_default());
            }
        }
        if !focused.is_empty() {
            return focused;
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_are_single_bits_in_two_numbers() {
        let states = [1 << IS_EDITABLE | 1 << IS_FOCUSED, 1];
        assert!(has(&states, IS_EDITABLE) && has(&states, IS_FOCUSED) && has(&states, 32));
        assert!(!has(&states, IS_ACTIVE) && !has(&states, 33) && !has(&[], IS_ACTIVE));
    }

    #[test]
    fn qt_counts_differently() {
        let length = |counts_utf16| {
            Before {
                cursor: 0,
                length: 0,
                counts_utf16,
            }
            .toolkit_length("grüße 👻")
        };
        assert_eq!((length(false), length(true)), (12, 8));
    }
}
