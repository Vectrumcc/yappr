//! What the pill would have said. GNOME offers no way to show a window that
//! can't take the keyboard, and text ending up in the pill would be lost.

use super::bus::{ANSWER, Bus, Object, within};
use crate::insert::Environment;
use futures_util::StreamExt;
use std::{collections::HashMap, time::Duration};
use zbus5::{MatchRule, message::Type, zvariant::Value};

const INTERFACE: &str = "org.freedesktop.Notifications";
/// GNOME takes a notification away when its sender leaves, so this is also
/// how long it can be clicked.
const SHOWN: Duration = Duration::from_secs(10);

/// Shows a notification and waits until it's gone. `true` if "Retry" was
/// clicked. For a thread of its own.
pub fn show(environment: &Environment, title: &str, words: &str, retry: bool) -> bool {
    async_io::block_on(async {
        let shown = async {
            let bus = Bus::session(environment, ANSWER).await?;
            ask(&bus, title, words, retry)
                .await
                .map_err(|e| e.to_string())
        };
        match shown.await {
            Ok(clicked) => clicked,
            Err(e) => {
                log::warn!("a notification can't be shown: {e}");
                false
            }
        }
    })
}

async fn ask(bus: &Bus, title: &str, words: &str, retry: bool) -> zbus5::Result<bool> {
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(INTERFACE)?
        .build();
    let mut signals = bus.listen(rule).await?;
    let actions: &[&str] = if retry { &["retry", "Retry"] } else { &[] };
    let hints = HashMap::from([
        ("desktop-entry", Value::from("yappr")),
        // It doesn't have to be kept in the list of notifications.
        ("transient", Value::from(true)),
    ]);
    let time = i32::try_from(SHOWN.as_millis()).unwrap_or(-1);
    let id: u32 = bus
        .call(
            &Object::new(INTERFACE, "/org/freedesktop/Notifications"),
            INTERFACE,
            "Notify",
            &("Yappr", 0u32, "yappr", title, words, actions, hints, time),
        )
        .await?;
    let clicked = async {
        while let Some(signal) = signals.next().await {
            let signal = signal?;
            let body = signal.body();
            match signal.header().member().map(|m| m.as_str()) {
                Some("ActionInvoked") => {
                    let (which, action): (u32, String) = body.deserialize()?;
                    if which == id && action == "retry" {
                        return Ok(true);
                    }
                }
                Some("NotificationClosed") => {
                    let (which, _): (u32, u32) = body.deserialize()?;
                    if which == id {
                        return Ok(false);
                    }
                }
                _ => {}
            }
        }
        Ok(false)
    };
    within(SHOWN, clicked).await.unwrap_or(Ok(false))
}
