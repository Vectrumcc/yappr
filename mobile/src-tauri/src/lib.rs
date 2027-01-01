//! The phone app around `yappr-phone`, which decides everything. The screens
//! reach it through the commands here, the keyboard and the bubble through
//! `android.rs`. All of them share one [`Phone`], because Android runs them in
//! one process.

use serde::Serialize;
use std::{
    path::Path,
    sync::{Mutex, OnceLock, PoisonError},
};
use tauri::{AppHandle, Emitter, Manager};
use yappr_link::{
    client::PairError,
    languages::{self, Language},
    protocol::Refusal,
};
#[cfg(all(target_os = "android", target_pointer_width = "64"))]
use yappr_phone::own;
use yappr_phone::{
    Event, Phone, Settings, Snapshot, history::Entry, own::Offer, taught::Word, typing::Typing,
};

#[cfg(target_os = "android")]
mod android;

/// Opens it the first time, whoever comes first.
fn open(dir: &Path, name: &str) -> Option<&'static Phone> {
    static OPENING: Mutex<()> = Mutex::new(());
    let _one_at_a_time = OPENING.lock().unwrap_or_else(PoisonError::into_inner);
    if PHONE.get().is_none() {
        match Phone::open_with(dir, name, engine(dir)) {
            Ok(phone) => {
                let _ = TYPING.set(Typing::open(dir));
                know_words(&phone);
                let same = phone.clone();
                phone.watch(move |event| {
                    if *event == Event::Words {
                        know_words(&same);
                    }
                });
                let _ = PHONE.set(phone);
            }
            Err(e) => log::error!("Yappr can't start: {e:#}"),
        }
    }
    PHONE.get()
}

type Own = Option<(yappr_phone::Store, Box<dyn yappr_phone::Engine>)>;

/// What runs a model on the phone itself.
#[cfg(all(target_os = "android", target_pointer_width = "64"))]
fn engine(dir: &Path) -> Own {
    use yappr_engine::{engine::LocalEngine, worker::Speeds};
    let store = own::store(dir);
    let engine = LocalEngine::new(store.clone(), own::cache(dir), Speeds::default());
    Some((store, Box::new(engine.at_most(own::LONGEST_PIECE))))
}

/// It can't be built for phones with 32 bits, and a computer needs none to show
/// the screens.
#[cfg(not(all(target_os = "android", target_pointer_width = "64")))]
fn engine(_: &Path) -> Own {
    None
}

/// The keyboard suggests the words someone added and never corrects them.
fn know_words(phone: &Phone) {
    if let Some(typing) = TYPING.get() {
        typing.set_taught(phone.words().into_iter().map(|w| w.text).collect());
    }
}

fn add_word(phone: &Phone, word: &str) -> bool {
    if let Some(typing) = TYPING.get() {
        typing.allow(word.trim());
    }
    phone.teach(word)
}

static PHONE: OnceLock<Phone> = OnceLock::new();
/// The keyboard's part that knows words. It's there as soon as the phone is.
static TYPING: OnceLock<Typing> = OnceLock::new();

type Result<T> = std::result::Result<T, String>;

fn phone() -> Result<&'static Phone> {
    PHONE.get().ok_or_else(|| "storage".to_owned())
}

#[tauri::command]
fn snapshot() -> Result<Snapshot> {
    Ok(phone()?.snapshot())
}

/// The screens have words for these.
fn code(e: PairError) -> &'static str {
    match e {
        PairError::NotACode => "not-a-code",
        PairError::Unreachable => "unreachable",
        PairError::WrongCertificate => "wrong-computer",
        PairError::Refused(Refusal::BadCode) => "used-code",
        PairError::Refused(Refusal::TooManyAttempts) => "too-many",
        PairError::Refused(Refusal::YouAreTooOld) => "phone-too-old",
        PairError::Refused(Refusal::IAmTooOld) => "computer-too-old",
        PairError::Refused(_) => "refused",
    }
}

#[tauri::command]
async fn pair(text: String) -> Result<()> {
    let phone = phone()?;
    // It waits for the network, which Tauri's own threads mustn't do.
    let paired = tauri::async_runtime::spawn_blocking(move || phone.pair(&text));
    let result = paired.await.map_err(|_| "unreachable".to_owned())?;
    result.map_err(|e| code(e).to_owned())
}

#[tauri::command]
fn unpair(id: String) -> Result<()> {
    phone()?.unpair(&id);
    Ok(())
}

#[tauri::command]
fn choose(id: String) -> Result<()> {
    phone()?.choose(&id);
    Ok(())
}

#[tauri::command]
fn reconnect() -> Result<()> {
    phone()?.reconnect();
    Ok(())
}

#[tauri::command]
fn change_settings(settings: Settings) -> Result<()> {
    phone()?.change_settings(|s| {
        // This one is only changed by `choose`. The screens may still show the
        // one before.
        let computer = s.computer.take();
        let keyboard = std::mem::take(&mut s.keyboard);
        *s = Settings {
            computer,
            ..settings
        };
        s.keyboard.keep_from(&keyboard);
    });
    Ok(())
}

#[tauri::command]
fn history() -> Result<Vec<Entry>> {
    Ok(phone()?.history())
}

#[tauri::command]
fn again(id: u64) -> Result<()> {
    phone()?.again(id).map_err(|e| format!("{e:?}"))
}

#[tauri::command]
fn delete(id: u64) -> Result<()> {
    phone()?.delete(id);
    Ok(())
}

#[tauri::command]
fn clear_history() -> Result<()> {
    phone()?.clear_history();
    Ok(())
}

/// The own words the keyboard learned, and which follow each other.
#[tauri::command]
fn forget_words() -> Result<()> {
    let typing = TYPING.get().ok_or("storage")?;
    typing.forget().map_err(|e| {
        log::error!("{e:#}");
        "storage".to_owned()
    })
}

/// Those someone added on purpose, here or on a computer.
#[tauri::command]
fn words() -> Result<Vec<Word>> {
    Ok(phone()?.words())
}

/// False if it can't be a word.
#[tauri::command]
fn teach(word: String) -> Result<bool> {
    Ok(add_word(phone()?, &word))
}

#[tauri::command]
fn unteach(word: String) -> Result<()> {
    phone()?.unteach(&word);
    Ok(())
}

#[derive(Serialize)]
struct Loudness {
    count: u64,
    levels: Vec<f32>,
}

/// How loud it was lately, newest first, for the dots.
#[tauri::command]
fn levels() -> Result<Loudness> {
    let (count, levels) = phone()?.levels().recent();
    Ok(Loudness { count, levels })
}

/// A short choice of models for the phone itself. Empty if there can't be one.
#[tauri::command]
fn models() -> Result<Vec<Offer>> {
    Ok(phone()?.models())
}

#[tauri::command]
fn download_model(id: String) -> Result<()> {
    phone()?.download_model(&id);
    Ok(())
}

#[tauri::command]
fn cancel_model() -> Result<()> {
    phone()?.cancel_model();
    Ok(())
}

#[tauri::command]
fn delete_model(id: String) -> Result<()> {
    phone()?.delete_model(&id);
    Ok(())
}

/// Every language, those most people look for first.
#[tauri::command]
fn languages() -> Vec<Language> {
    let common = languages::COMMON.iter().filter_map(|c| languages::find(c));
    let rest = languages::all()
        .iter()
        .filter(|l| !languages::COMMON.contains(&l.code));
    common.chain(rest).copied().collect()
}

fn listen(app: AppHandle) {
    // On Android `MainActivity.kt` was first. This is for working on the
    // screens on a computer.
    if let Ok(dir) = app.path().app_data_dir() {
        open(&dir.join("yappr"), "phone");
    }
    if let Some(phone) = PHONE.get() {
        phone.watch(move |event| {
            let _ = app.emit("phone", event);
        });
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    // The scanner only exists on phones.
    #[cfg(mobile)]
    let builder = builder.plugin(tauri_plugin_barcode_scanner::init());
    builder
        .setup(|app| {
            listen(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            pair,
            unpair,
            choose,
            reconnect,
            change_settings,
            history,
            again,
            delete,
            clear_history,
            forget_words,
            words,
            teach,
            unteach,
            models,
            download_model,
            cancel_model,
            delete_model,
            levels,
            languages,
        ])
        .run(tauri::generate_context!())
        .expect("the app can be started");
}
