//! What `Updates.kt` calls, and the one [`Updates`] of the app. Left out of an
//! app that something else updates.

use std::sync::OnceLock;
use yappr_phone::update::Updates;

static UPDATES: OnceLock<Updates> = OnceLock::new();

/// There from the moment Android has said which version is installed.
pub fn get() -> Option<&'static Updates> {
    UPDATES.get()
}

#[cfg(target_os = "android")]
mod android {
    use super::{UPDATES, get};
    use crate::{
        PHONE,
        android::{json, text},
    };
    use jni::{
        JNIEnv,
        objects::{JClass, JString},
        sys::{jboolean, jint, jlong, jstring},
    };
    use std::path::Path;
    use yappr_phone::update::{App, Outcome, Updates, source};

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_github_johannso_yappr_Updates_nativeOpen<'l>(
        mut env: JNIEnv<'l>,
        _: JClass<'l>,
        dir: JString<'l>,
        version: JString<'l>,
    ) -> jboolean {
        let (Some(dir), Some(version)) = (text(&mut env, &dir), text(&mut env, &version)) else {
            return 0;
        };
        let opened = PHONE.get().and_then(|phone| {
            let updates = Updates::open(phone, &version, source(Path::new(&dir))?)?;
            UPDATES.set(updates).ok()
        });
        opened.is_some() as jboolean
    }

    /// The number of what begins now, or 0 if nothing does.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_github_johannso_yappr_Updates_nativeBegin<'l>(
        _: JNIEnv<'l>,
        _: JClass<'l>,
    ) -> jlong {
        get().and_then(Updates::begin).map_or(0, |run| run as jlong)
    }

    /// The file and its checksum, or null. Takes as long as the download.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_github_johannso_yappr_Updates_nativeGet<'l>(
        env: JNIEnv<'l>,
        _: JClass<'l>,
        run: jlong,
    ) -> jstring {
        json(&env, get().and_then(|u| u.get(run as u64)))
    }

    /// Both are an [`App`] as JSON. `new` is null if Android can't read it.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_github_johannso_yappr_Updates_nativeAllow<'l>(
        mut env: JNIEnv<'l>,
        _: JClass<'l>,
        run: jlong,
        installed: JString<'l>,
        new: JString<'l>,
    ) -> jboolean {
        let mut app = |json: &JString| -> Option<App> {
            if json.is_null() {
                return None;
            }
            serde_json::from_str(&text(&mut env, json)?).ok()
        };
        let (installed, new) = (app(&installed), app(&new));
        let allowed = get()
            .zip(installed)
            .is_some_and(|(u, installed)| u.allow(run as u64, &installed, new.as_ref()));
        allowed as jboolean
    }

    /// Waits until nobody dictates. False if it shouldn't be installed now.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_github_johannso_yappr_Updates_nativeQuiet<'l>(
        _: JNIEnv<'l>,
        _: JClass<'l>,
        run: jlong,
    ) -> jboolean {
        get().is_some_and(|u| u.quiet(run as u64)) as jboolean
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_github_johannso_yappr_Updates_nativeEnded<'l>(
        _: JNIEnv<'l>,
        _: JClass<'l>,
        run: jlong,
        status: jint,
        verification: jint,
    ) {
        if let Some(updates) = get() {
            updates.ended(run as u64, Outcome::from_android(status, verification));
        }
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_github_johannso_yappr_Updates_nativeCancel<'l>(
        _: JNIEnv<'l>,
        _: JClass<'l>,
    ) {
        if let Some(updates) = get() {
            updates.cancel();
        }
    }
}
