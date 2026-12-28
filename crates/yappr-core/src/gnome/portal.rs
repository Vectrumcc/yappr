//! Desktop portals: how an app asks for things that need the user's consent.
//! The answer to a request arrives later, as a signal.

use super::bus::{self, Bus, Object, within};
use futures_util::StreamExt;
use serde::Serialize;
use std::{
    collections::HashMap,
    fmt,
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};
use zbus::{
    MatchRule,
    message::Type,
    zvariant::{DynamicType, OwnedValue, Value},
};

pub const NAME: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
/// Has to be the name of the installed desktop file. The portal remembers
/// answers under it.
const APP: &str = "yappr";

pub type Options<'a> = HashMap<&'a str, Value<'a>>;

#[derive(Debug)]
pub enum No {
    /// The user said it.
    Declined,
    /// Nobody answered in time.
    Late,
    Failed(String),
}

impl fmt::Display for No {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Declined => f.write_str("the answer was no"),
            Self::Late => f.write_str("nobody answered"),
            Self::Failed(why) => f.write_str(why),
        }
    }
}

impl From<zbus::Error> for No {
    fn from(e: zbus::Error) -> Self {
        Self::Failed(e.to_string())
    }
}

#[derive(Debug, Clone)]
pub struct Portal {
    pub bus: Bus,
}

/// A name for something that is about to be created.
pub fn token() -> String {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    format!("yappr{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

fn desktop() -> Object {
    Object::new(NAME, PATH)
}

impl Portal {
    pub fn new(bus: Bus) -> Self {
        Self { bus }
    }

    /// Says who is asking. Older portals don't know this and find out
    /// themselves. It has to be the first thing they hear.
    pub async fn introduce(&self) {
        let result: zbus::Result<()> = self
            .bus
            .call(
                &desktop(),
                "org.freedesktop.host.portal.Registry",
                "Register",
                &(APP, Options::new()),
            )
            .await;
        if let Err(e) = result {
            log::debug!("the portal doesn't know Yappr: {e}");
        }
    }

    /// `None` if this desktop doesn't have it.
    pub async fn version(&self, interface: &str) -> zbus::Result<Option<u32>> {
        match self.bus.get(&desktop(), interface, "version").await {
            Ok(version) => Ok(Some(version)),
            Err(e) if bus::did_nothing(&e) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub async fn call<B>(&self, interface: &str, method: &str, body: &B) -> zbus::Result<()>
    where
        B: Serialize + DynamicType,
    {
        self.bus.call(&desktop(), interface, method, body).await
    }

    /// Asks and waits for the answer. `token` has to be the `handle_token` in
    /// `body`.
    pub async fn request<B>(
        &self,
        interface: &str,
        method: &str,
        token: &str,
        body: &B,
        limit: Duration,
    ) -> Result<HashMap<String, OwnedValue>, No>
    where
        B: Serialize + DynamicType,
    {
        let me = self.bus.connection.unique_name();
        let me = me.map(|n| n.trim_start_matches(':').replace('.', "_"));
        let handle = format!("{PATH}/request/{}/{token}", me.unwrap_or_default());
        // Listening comes first, or a quick answer would be missed.
        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .interface("org.freedesktop.portal.Request")?
            .member("Response")?
            .path(handle.as_str())?
            .build();
        let mut answers = self.bus.listen(rule).await?;
        let _: zbus::zvariant::OwnedObjectPath =
            self.bus.call(&desktop(), interface, method, body).await?;
        let Some(answer) = within(limit, answers.next()).await else {
            // Takes the question off the screen.
            let handle = Object::new(NAME, &handle);
            let closed: zbus::Result<()> = self
                .bus
                .call(&handle, "org.freedesktop.portal.Request", "Close", &())
                .await;
            if let Err(e) = closed {
                log::debug!("the portal's question is still open: {e}");
            }
            return Err(No::Late);
        };
        let answer = answer.ok_or_else(|| No::Failed("the portal went away".into()))??;
        let body = answer.body();
        let (response, results): (u32, HashMap<String, OwnedValue>) =
            body.deserialize().map_err(zbus::Error::from)?;
        match response {
            0 => Ok(results),
            1 => Err(No::Declined),
            _ => Err(No::Failed("the portal couldn't do it".into())),
        }
    }

    pub async fn create_session(&self, interface: &str) -> Result<Object, No> {
        let (request, session) = (token(), token());
        let options = Options::from([
            ("handle_token", request.as_str().into()),
            ("session_handle_token", session.as_str().into()),
        ]);
        let answer = self
            .request(
                interface,
                "CreateSession",
                &request,
                &(options,),
                bus::ANSWER,
            )
            .await?;
        // Should be a path, but the portals send a string.
        let handle = match answer.get("session_handle").map(|v| &**v) {
            Some(Value::Str(s)) => s.to_string(),
            Some(Value::ObjectPath(p)) => p.to_string(),
            _ => return Err(No::Failed("the portal didn't name its session".into())),
        };
        Ok(Object::new(NAME, &handle))
    }

    pub async fn close_session(&self, session: &Object) {
        let closed: zbus::Result<()> = self
            .bus
            .call(session, "org.freedesktop.portal.Session", "Close", &())
            .await;
        if let Err(e) = closed {
            log::debug!("the portal's session is already closed: {e}");
        }
    }

    pub async fn is_open(&self, session: &Object) -> bool {
        let version: zbus::Result<u32> = self
            .bus
            .get(session, "org.freedesktop.portal.Session", "version")
            .await;
        version.is_ok()
    }
}
