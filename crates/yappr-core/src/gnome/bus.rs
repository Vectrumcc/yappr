//! Calls over D-Bus. Nothing here waits forever.

use crate::{desktop::variable, insert::Environment};
use futures_util::future::{Either, select};
use serde::{Deserialize, Serialize};
use std::{
    io,
    pin::pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use zbus5::{
    Connection, MatchRule, MessageStream,
    zvariant::{DynamicType, OwnedObjectPath, OwnedValue, Type},
};

/// Long enough for an app that is busy, short enough to wait for.
pub const ANSWER: Duration = Duration::from_secs(2);

/// `None` if it takes longer.
pub async fn within<F: Future>(limit: Duration, work: F) -> Option<F::Output> {
    let (work, clock) = (pin!(work), pin!(async_io::Timer::after(limit)));
    match select(work, clock).await {
        Either::Left((done, _)) => Some(done),
        Either::Right(_) => None,
    }
}

/// Something that can be called: a program's name on the bus and a path in it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Object {
    pub app: String,
    pub path: String,
}

impl Object {
    pub fn new(app: &str, path: &str) -> Self {
        Self {
            app: app.to_owned(),
            path: path.to_owned(),
        }
    }
}

impl From<(String, OwnedObjectPath)> for Object {
    fn from((app, path): (String, OwnedObjectPath)) -> Self {
        Self::new(&app, path.as_str())
    }
}

#[derive(Debug, Clone)]
pub struct Bus {
    pub connection: Connection,
    limit: Duration,
    /// Something was sent only in part. More would be read as the rest of it.
    stuck: Arc<AtomicBool>,
}

/// zbus only limits the wait for an answer. Sending waits as long as nobody
/// reads, so everything gets a limit of its own that is a little longer.
const SENDING: Duration = Duration::from_millis(500);

impl Bus {
    /// The bus of the desktop in `environment`, which isn't always the one
    /// this process was started with.
    pub async fn session(environment: &Environment, answer: Duration) -> Result<Self, String> {
        let address = variable(environment, "DBUS_SESSION_BUS_ADDRESS")
            .map(str::to_owned)
            .or_else(|| {
                let runtime = variable(environment, "XDG_RUNTIME_DIR")?;
                Some(format!("unix:path={runtime}/bus"))
            })
            .ok_or("this session has no D-Bus")?;
        Self::at(&address, answer).await
    }

    pub async fn at(address: &str, answer: Duration) -> Result<Self, String> {
        let connect = async {
            zbus5::connection::Builder::address(address)?
                .method_timeout(answer)
                .build()
                .await
        };
        match within(ANSWER, connect).await {
            Some(Ok(connection)) => Ok(Self {
                connection,
                limit: answer + SENDING,
                stuck: Arc::default(),
            }),
            Some(Err(e)) => Err(format!("D-Bus can't be reached: {e}")),
            None => Err("D-Bus doesn't answer".into()),
        }
    }

    async fn limited<T>(&self, work: impl Future<Output = zbus5::Result<T>>) -> zbus5::Result<T> {
        let late = || zbus5::Error::InputOutput(Arc::new(io::ErrorKind::TimedOut.into()));
        if self.stuck.load(Ordering::Relaxed) {
            return Err(late());
        }
        within(self.limit, work).await.unwrap_or_else(|| {
            self.stuck.store(true, Ordering::Relaxed);
            Err(late())
        })
    }

    pub async fn listen(&self, rule: MatchRule<'_>) -> zbus5::Result<MessageStream> {
        self.limited(MessageStream::for_match_rule(rule, &self.connection, None))
            .await
    }

    pub async fn call<B, R>(
        &self,
        to: &Object,
        interface: &str,
        method: &str,
        body: &B,
    ) -> zbus5::Result<R>
    where
        B: Serialize + DynamicType,
        R: for<'de> Deserialize<'de> + Type,
    {
        let call = self.connection.call_method(
            Some(to.app.as_str()),
            to.path.as_str(),
            Some(interface),
            method,
            body,
        );
        let reply = self.limited(call).await?;
        reply.body().deserialize::<R>()
    }

    pub async fn get<T>(&self, of: &Object, interface: &str, property: &str) -> zbus5::Result<T>
    where
        T: TryFrom<OwnedValue>,
        zbus5::Error: From<T::Error>,
    {
        let value: OwnedValue = self
            .call(
                of,
                "org.freedesktop.DBus.Properties",
                "Get",
                &(interface, property),
            )
            .await?;
        Ok(value.try_into()?)
    }
}

/// Whether this error proves that the call had no effect. A lost or late
/// answer proves nothing, and neither does an error in an app's own words.
pub fn did_nothing(error: &zbus5::Error) -> bool {
    const REFUSALS: [&str; 8] = [
        "org.freedesktop.DBus.Error.AccessDenied",
        "org.freedesktop.DBus.Error.InvalidArgs",
        "org.freedesktop.DBus.Error.NameHasNoOwner",
        "org.freedesktop.DBus.Error.NotSupported",
        "org.freedesktop.DBus.Error.ServiceUnknown",
        "org.freedesktop.DBus.Error.UnknownInterface",
        "org.freedesktop.DBus.Error.UnknownMethod",
        "org.freedesktop.DBus.Error.UnknownObject",
    ];
    matches!(error, zbus5::Error::MethodError(name, ..) if REFUSALS.contains(&name.as_str()))
}

/// The kind of an error, without the words an app put into it. Those could
/// repeat what was typed.
pub fn kind(error: &zbus5::Error) -> String {
    match error {
        zbus5::Error::MethodError(name, ..) => name.to_string(),
        zbus5::Error::InputOutput(e) => e.kind().to_string(),
        _ => "an answer that makes no sense".into(),
    }
}
