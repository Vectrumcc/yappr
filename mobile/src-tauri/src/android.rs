//! What `Phone.kt` calls. None of this may panic: that would take the whole
//! app down.

use crate::PHONE;
use jni::{
    JNIEnv,
    objects::{JByteArray, JClass, JFloatArray, JString},
    sys::{jboolean, jfloat, jfloatArray, jint, jlong, jstring},
};
use std::{
    path::Path,
    ptr::null_mut,
    sync::{
        Mutex, OnceLock, PoisonError,
        mpsc::{Receiver, channel},
    },
};
use yappr_dots::{Colours, Scene, Small};
use yappr_phone::{Phone, Place, To};

/// What happened and Kotlin hasn't heard of yet.
static EVENTS: OnceLock<Mutex<Receiver<String>>> = OnceLock::new();

fn phone() -> Option<&'static Phone> {
    PHONE.get()
}

fn place(number: jint) -> Place {
    match number {
        0 => Place::App,
        1 => Place::Keyboard,
        _ => Place::Bubble,
    }
}

fn text(env: &mut JNIEnv, string: &JString) -> Option<String> {
    env.get_string(string).ok().map(String::from)
}

fn string(env: &JNIEnv, text: Option<String>) -> jstring {
    text.and_then(|t| env.new_string(t).ok())
        .map_or(null_mut(), |s| s.into_raw())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_johannso_yappr_Phone_nativeOpen<'l>(
    mut env: JNIEnv<'l>,
    _: JClass<'l>,
    dir: JString<'l>,
    name: JString<'l>,
) -> jboolean {
    android_logger::init_once(
        android_logger::Config::default()
            .with_tag("yappr")
            .with_max_level(log::LevelFilter::Info),
    );
    let (Some(dir), Some(name)) = (text(&mut env, &dir), text(&mut env, &name)) else {
        return 0;
    };
    let Some(phone) = crate::open(Path::new(&dir), &name) else {
        return 0;
    };
    EVENTS.get_or_init(|| {
        let (sender, receiver) = channel();
        phone.watch(move |event| {
            if let Ok(json) = serde_json::to_string(event) {
                let _ = sender.send(json);
            }
        });
        Mutex::new(receiver)
    });
    1
}

/// Waits for the next event. Null means there will never be one.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_johannso_yappr_Phone_nativeNextEvent<'l>(
    env: JNIEnv<'l>,
    _: JClass<'l>,
) -> jstring {
    let next = EVENTS.get().and_then(|events| {
        let events = events.lock().unwrap_or_else(PoisonError::into_inner);
        events.recv().ok()
    });
    string(&env, next)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_johannso_yappr_Phone_nativeSnapshot<'l>(
    env: JNIEnv<'l>,
    _: JClass<'l>,
) -> jstring {
    let snapshot = phone().and_then(|p| serde_json::to_string(&p.snapshot()).ok());
    string(&env, snapshot)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_johannso_yappr_Phone_nativeEnter<'l>(
    _: JNIEnv<'l>,
    _: JClass<'l>,
    at: jint,
) {
    if let Some(phone) = phone() {
        phone.enter(place(at));
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_johannso_yappr_Phone_nativeLeave<'l>(
    _: JNIEnv<'l>,
    _: JClass<'l>,
    at: jint,
) {
    if let Some(phone) = phone() {
        phone.leave(place(at));
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_johannso_yappr_Phone_nativeReconnect<'l>(
    _: JNIEnv<'l>,
    _: JClass<'l>,
) {
    if let Some(phone) = phone() {
        phone.reconnect();
    }
}

/// The recording's number, or 0 if there can't be one.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_johannso_yappr_Phone_nativeStart<'l>(
    _: JNIEnv<'l>,
    _: JClass<'l>,
    at: jint,
    to_computer: jboolean,
    private: jboolean,
) -> jlong {
    let to = if to_computer == 0 {
        To::Phone
    } else {
        To::Computer
    };
    phone()
        .and_then(|p| p.start(place(at), to, private != 0).ok())
        .map_or(0, |id| id as jlong)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_johannso_yappr_Phone_nativeAudio<'l>(
    env: JNIEnv<'l>,
    _: JClass<'l>,
    id: jlong,
    pcm: JByteArray<'l>,
) {
    if let (Some(phone), Ok(pcm)) = (phone(), env.convert_byte_array(&pcm)) {
        phone.audio(id as u64, &pcm);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_johannso_yappr_Phone_nativeStop<'l>(
    _: JNIEnv<'l>,
    _: JClass<'l>,
    id: jlong,
) {
    if let Some(phone) = phone() {
        phone.stop(id as u64);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_johannso_yappr_Phone_nativeCancel<'l>(
    _: JNIEnv<'l>,
    _: JClass<'l>,
    id: jlong,
) {
    if let Some(phone) = phone() {
        phone.cancel(id as u64);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_johannso_yappr_Phone_nativeTyped<'l>(
    _: JNIEnv<'l>,
    _: JClass<'l>,
    id: jlong,
) {
    if let Some(phone) = phone() {
        phone.typed(id as u64);
    }
}

/// How many levels there have been, for smooth movement between them.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_johannso_yappr_Phone_nativeLevels<'l>(
    _: JNIEnv<'l>,
    _: JClass<'l>,
) -> jlong {
    phone().map_or(0, |p| p.levels().recent().0 as jlong)
}

/// How loud it is right now, from 0 to 1, for the glow around the bubble.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_johannso_yappr_Phone_nativeLoudness<'l>(
    _: JNIEnv<'l>,
    _: JClass<'l>,
) -> jfloat {
    let levels = phone().map(|p| p.levels().recent().1).unwrap_or_default();
    // 0.05 is a quiet room.
    levels.first().map_or(0., |l| (l - 0.05).clamp(0., 1.))
}

fn floats(env: &JNIEnv, values: &[f32]) -> jfloatArray {
    let Ok(array) = env.new_float_array(values.len() as jint) else {
        return null_mut();
    };
    match env.set_float_array_region(&array, 0, values) {
        Ok(()) => array.into_raw(),
        Err(_) => null_mut(),
    }
}

/// The large display. `part` is how much of a sixteenth of a second has passed
/// since the last level.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_johannso_yappr_Phone_nativeDots<'l>(
    env: JNIEnv<'l>,
    _: JClass<'l>,
    scene: jint,
    frame: jfloat,
    part: jfloat,
    colours: JFloatArray<'l>,
) -> jfloatArray {
    let mut given = [0.; 15];
    if env.get_float_array_region(&colours, 0, &mut given).is_err() {
        // Kotlin sees the exception that is waiting now.
        return null_mut();
    }
    let levels = phone().map(|p| p.levels().recent().1).unwrap_or_default();
    let colours = Colours::from_flat(&given);
    let dots = yappr_dots::flat(Scene::from_number(scene), frame, part, &levels, &colours);
    floats(&env, &dots)
}

/// The radius of every dot of the small one.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_johannso_yappr_Phone_nativeSmallDots<'l>(
    env: JNIEnv<'l>,
    _: JClass<'l>,
    state: jint,
    frame: jfloat,
    part: jfloat,
) -> jfloatArray {
    let levels = phone().map(|p| p.levels().recent().1).unwrap_or_default();
    let dots = yappr_dots::flat_small(Small::from_number(state), frame, part, &levels);
    floats(&env, &dots)
}
