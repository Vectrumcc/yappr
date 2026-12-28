//! Reads Handy's settings and says them in Yappr's words. Each value is read
//! on its own, so one odd value doesn't lose the others.

use crate::{
    catalog::Catalog,
    languages,
    recorder::Device,
    settings::{Insert, Press, Settings, Vocabulary},
};
use serde::Deserialize;
use serde_json::Value;
use std::{fs, io::Read, path::Path};

/// Only what is of use here. Everything else, above all the keys for AI
/// services, is skipped while reading and never gets a place in memory.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Stored {
    bindings: Value,
    shortcut_activation: Value,
    /// Before 0.10 instead of `shortcut_activation`.
    push_to_talk: Value,
    selected_model: Value,
    selected_microphone: Value,
    selected_language: Value,
    spoken_languages: Value,
    custom_words: Value,
    word_correction_threshold: Value,
    model_unload_timeout: Value,
    overlay_style: Value,
    /// Its `none` hid the overlay before there was `overlay_style`.
    overlay_position: Value,
    history_limit: Value,
    recording_retention_period: Value,
    paste_method: Value,
    typing_tool: Value,
    external_script_path: Value,
    clipboard_handling: Value,
    post_process_enabled: Value,
    mute_while_recording: Value,
    auto_submit: Value,
    audio_feedback: Value,
    translate_to_english: Value,
    chinese_script: Value,
}

/// Overwrites what was read once it isn't needed. The file has other people's
/// secrets in it.
struct Wiped(Vec<u8>);

impl Drop for Wiped {
    fn drop(&mut self) {
        self.0.fill(0);
        std::hint::black_box(&self.0);
    }
}

/// Handy's file is a few kilobytes. Anything larger is something else.
const LARGEST: u64 = 16 << 20;

/// `None` if the file can't be read as a whole.
fn read(path: &Path) -> Option<Stored> {
    #[derive(Deserialize)]
    struct Store {
        #[serde(default)]
        settings: Stored,
    }
    let file = fs::File::open(path)
        .inspect_err(|e| log::warn!("Handy's settings can't be opened: {e}"))
        .ok()?;
    let size = file.metadata().map_or(0, |m| m.len()).min(LARGEST);
    // Enough room from the start, so growing leaves no copies behind.
    let mut text = Wiped(Vec::with_capacity(size as usize + 1));
    file.take(LARGEST)
        .read_to_end(&mut text.0)
        .inspect_err(|e| log::warn!("Handy's settings can't be read: {e}"))
        .ok()?;
    match serde_json::from_slice::<Store>(&text.0) {
        Ok(store) => Some(store.settings),
        Err(e) => {
            // Never the message itself: it may quote the file.
            log::warn!("Handy's settings are damaged in line {}", e.line());
            None
        }
    }
}

/// What Handy's settings mean for Yappr. `None` where Handy has no value, and
/// then Yappr's own stays.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Translated {
    pub languages: Option<Vec<String>>,
    /// `Some(None)` is to detect which is spoken.
    pub language: Option<Option<String>>,
    /// Yappr's name for the selected model, whether or not it's here.
    pub model: Option<String>,
    /// Handy remembers the name, not the id.
    pub microphone: Option<String>,
    pub words: Vec<String>,
    pub max_error_ratio: Option<f64>,
    pub unload_model_after_seconds: Option<u64>,
    pub overlay: Option<bool>,
    pub press: Option<Press>,
    pub keep_history: Option<bool>,
    pub insert: Option<Insert>,
    pub later: Later,
    /// What Yappr can't do or does differently, in sentences.
    pub left: Vec<String>,
}

/// Values for settings that this version doesn't have yet, already in the
/// spelling they will have: `[dictation]` with `key`, `insert`, `typing_tool`
/// and `script`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Later {
    /// "CTRL + ALT + space"
    pub key: Option<String>,
    /// Never `script`: Handy hands the text to a script as an argument, and
    /// Yappr doesn't. The same script would get nothing.
    pub insert: Option<&'static str>,
    pub typing_tool: Option<&'static str>,
    pub script: Option<String>,
}

fn word(value: &Value) -> Option<&str> {
    value.as_str().map(str::trim).filter(|v| !v.is_empty())
}

fn is_on(value: &Value) -> bool {
    value.as_bool() == Some(true)
}

fn words(value: &Value) -> Vec<&str> {
    let list = value.as_array().map(Vec::as_slice).unwrap_or_default();
    list.iter().filter_map(word).collect()
}

/// `None` if the file can't be read.
pub fn translate(path: &Path, catalog: &Catalog) -> Option<Translated> {
    let old = read(path)?;
    let mut new = Translated {
        model: word(&old.selected_model).and_then(|m| find_model(catalog, m)),
        later: later(&old),
        ..Default::default()
    };
    translate_languages(&old, &mut new);
    new.microphone = word(&old.selected_microphone)
        .filter(|name| !name.eq_ignore_ascii_case("default"))
        .map(str::to_owned);

    for word in words(&old.custom_words) {
        if !new.words.iter().any(|w| w == word) {
            new.words.push(word.to_owned());
        }
    }
    // Handy also compares by sound, so its usual threshold would be too strict
    // here. Only one that somebody picked says something.
    new.max_error_ratio = old
        .word_correction_threshold
        .as_f64()
        .filter(|t| (t - USUAL_THRESHOLD).abs() > 0.001 && *t >= 0.)
        .map(|t| t.min(LOOSEST));

    new.unload_model_after_seconds = match word(&old.model_unload_timeout) {
        Some("never") => Some(NEVER),
        Some("immediately") => Some(0),
        Some("sec15") => Some(15),
        Some("min2") => Some(120),
        Some("min5") => Some(300),
        Some("min10") => Some(600),
        Some("min15") => Some(900),
        Some("hour1") => Some(3600),
        _ => None,
    };
    new.overlay = match (word(&old.overlay_style), word(&old.overlay_position)) {
        (Some("none"), _) | (None, Some("none")) => Some(false),
        (Some("minimal" | "live"), _) | (None, Some("top" | "bottom")) => Some(true),
        _ => None,
    };
    new.press = match (word(&old.shortcut_activation), old.push_to_talk.as_bool()) {
        (Some("push_to_talk" | "hold_or_toggle"), _) | (None, Some(true)) => Some(Press::Hold),
        (Some("toggle"), _) | (None, Some(false)) => Some(Press::Once),
        _ => None,
    };
    // Handy without a history means no history here either. The other way
    // round, nothing starts to be saved because of an import.
    let retention = word(&old.recording_retention_period);
    if old.history_limit.as_u64() == Some(0) && matches!(retention, None | Some("preserve_limit")) {
        new.keep_history = Some(false);
    }
    new.insert = match word(&old.paste_method) {
        Some("direct") => Some(Insert::Type),
        Some("ctrl_v" | "ctrl_shift_v" | "shift_insert") => Some(Insert::Paste),
        _ => None,
    };
    new.left = left(&old, &new);
    Some(new)
}

const USUAL_THRESHOLD: f64 = 0.18;
/// Above this, every other word would be corrected.
const LOOSEST: f64 = 0.5;
/// A year.
const NEVER: u64 = 365 * 24 * 3600;

fn translate_languages(old: &Stored, new: &mut Translated) {
    let mut spoken: Vec<String> = Vec::new();
    let mut add = |code: &str| {
        let found = languages::find(code).map(|l| l.code.to_owned());
        if let Some(code) = &found
            && !spoken.contains(code)
        {
            spoken.push(code.clone());
        }
        found
    };
    for code in words(&old.spoken_languages) {
        add(code);
    }
    new.language = match word(&old.selected_language) {
        Some("auto") => Some(None),
        // Someone who always dictates in a language speaks it.
        Some(code) => add(code).map(Some),
        None => None,
    };
    new.languages = Some(spoken).filter(|s| !s.is_empty());
}

/// Handy calls a model `repository/file`, by its file name alone, or by a
/// short name from before there was a list.
fn find_model(catalog: &Catalog, selected: &str) -> Option<String> {
    let name = match selected {
        "small" => "whisper-small",
        "medium" => "whisper-medium",
        "turbo" => "whisper-large-v3-turbo",
        "large" => "whisper-large-v3",
        other => other.rsplit('/').next().unwrap_or(other),
    };
    let stem = name.strip_suffix(".gguf").unwrap_or(name);
    catalog
        .speech_models()
        .find(|m| {
            m.id == stem
                || m.files
                    .values()
                    .any(|f| f.filename.strip_suffix(".gguf") == Some(stem))
        })
        .map(|m| m.id.clone())
}

/// The values for settings that other versions have. Once this one has them,
/// [`Translated::apply`] can copy them over, and what [`left_for_later`] says
/// about them has to go.
fn later(old: &Stored) -> Later {
    Later {
        key: old
            .bindings
            .get("transcribe")
            .and_then(|b| b.get("current_binding"))
            .and_then(word)
            .and_then(hyprland_key),
        insert: match word(&old.paste_method) {
            Some("direct") => Some("type"),
            Some("ctrl_v") => Some("ctrl_v"),
            Some("ctrl_shift_v") => Some("ctrl_shift_v"),
            Some("shift_insert") => Some("shift_insert"),
            Some("none") => Some("none"),
            _ => None,
        },
        typing_tool: match word(&old.typing_tool) {
            Some("auto") => Some("auto"),
            Some("wtype") => Some("wtype"),
            Some("kwtype") => Some("kwtype"),
            Some("dotool") => Some("dotool"),
            Some("ydotool") => Some("ydotool"),
            Some("xdotool") => Some("xdotool"),
            _ => None,
        },
        script: word(&old.external_script_path).map(str::to_owned),
    }
}

/// "ctrl+alt+space" becomes "CTRL + ALT + space". `None` for what Hyprland
/// can't bind, such as Fn or modifiers alone.
pub fn hyprland_key(handy: &str) -> Option<String> {
    const MODIFIERS: [&str; 4] = ["SUPER", "CTRL", "ALT", "SHIFT"];
    let mut held = [false; 4];
    let mut key = None;
    // "numpad +" is the only name with a plus in it.
    let plain = handy.to_lowercase().replace("numpad +", "numpad plus");
    for part in plain.split('+').map(str::trim) {
        let part = part
            .strip_suffix("_left")
            .or_else(|| part.strip_suffix("_right"))
            .unwrap_or(part);
        let modifier = match part {
            "super" | "meta" | "win" | "windows" | "command" | "cmd" => Some(0),
            "ctrl" | "control" => Some(1),
            "alt" | "option" => Some(2),
            "shift" => Some(3),
            _ => None,
        };
        match modifier {
            Some(n) => held[n] = true,
            None if key.is_some() => return None,
            None => key = Some(key_name(part)?),
        }
    }
    let modifiers = MODIFIERS.iter().zip(held).filter(|(_, held)| *held);
    let mut parts: Vec<String> = modifiers.map(|(name, _)| (*name).to_owned()).collect();
    parts.push(key?);
    Some(parts.join(" + "))
}

/// Hyprland uses the names of the X keyboard.
fn key_name(handy: &str) -> Option<String> {
    if let Some(number) = handy.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
        return (1..=24).contains(&number).then(|| format!("F{number}"));
    }
    let mut letters = handy.chars();
    if let (Some(c), None) = (letters.next(), letters.next())
        && c.is_ascii_alphanumeric()
    {
        return Some(c.to_ascii_uppercase().to_string());
    }
    let name = match handy {
        "space" => "space",
        "esc" | "escape" => "Escape",
        "enter" | "return" => "Return",
        "tab" => "Tab",
        "backspace" => "BackSpace",
        "delete" => "Delete",
        "insert" => "Insert",
        "home" => "Home",
        "end" => "End",
        "pageup" => "Page_Up",
        "pagedown" => "Page_Down",
        "up" => "Up",
        "down" => "Down",
        "left" => "Left",
        "right" => "Right",
        "pause" => "Pause",
        "menu" => "Menu",
        "printscreen" => "Print",
        "scrolllock" => "Scroll_Lock",
        "capslock" => "Caps_Lock",
        "numlock" => "Num_Lock",
        ";" | "semicolon" => "semicolon",
        "=" | "equal" => "equal",
        "," | "comma" => "comma",
        "-" | "minus" => "minus",
        "." | "period" => "period",
        "/" | "slash" => "slash",
        "`" | "grave" => "grave",
        "[" => "bracketleft",
        "]" => "bracketright",
        "\\" | "backslash" => "backslash",
        "'" | "quote" => "apostrophe",
        "numpad plus" => "KP_Add",
        "numpad -" => "KP_Subtract",
        "numpad *" => "KP_Multiply",
        "numpad /" => "KP_Divide",
        "numpad ." => "KP_Decimal",
        "numpadenter" => "KP_Enter",
        other => {
            let digit = other.strip_prefix("numpad")?.trim();
            return (digit.len() == 1 && digit.chars().all(|c| c.is_ascii_digit()))
                .then(|| format!("KP_{digit}"));
        }
    };
    Some(name.to_owned())
}

/// Only things the user had switched on. Nobody misses the others.
fn left(old: &Stored, new: &Translated) -> Vec<String> {
    let mut left = left_for_later(old, &new.later);
    let mut say = |applies: bool, words: &str| {
        if applies {
            left.push(words.to_owned());
        }
    };
    say(
        word(&old.shortcut_activation) == Some("hold_or_toggle"),
        "In Handy, one key could be held or tapped. Yappr now expects you to hold it.",
    );
    say(
        is_on(&old.post_process_enabled),
        "Yappr has no AI that rewrites your text.",
    );
    say(
        is_on(&old.mute_while_recording),
        "Yappr doesn’t mute other sounds while you speak.",
    );
    say(
        is_on(&old.auto_submit),
        "Yappr doesn’t press Enter after your text.",
    );
    say(
        is_on(&old.audio_feedback),
        "Yappr has no sounds for start and stop.",
    );
    say(
        is_on(&old.translate_to_english),
        "Yappr doesn’t translate into English.",
    );
    say(
        word(&old.clipboard_handling) == Some("copy_to_clipboard"),
        "Yappr doesn’t leave your text on the clipboard.",
    );
    say(
        word(&old.chinese_script).is_some_and(|s| s != "as_transcribed"),
        "Yappr writes Chinese characters the way the model does.",
    );
    say(
        matches!(
            word(&old.recording_retention_period),
            Some("days3" | "weeks2" | "months3")
        ),
        "Yappr doesn’t delete old dictations by itself.",
    );
    let shortest = Vocabulary::default().min_term_chars;
    let short: Vec<&str> = new
        .words
        .iter()
        .filter(|w| w.chars().count() < shortest)
        .map(String::as_str)
        .collect();
    if !short.is_empty() {
        left.push(format!(
            "Yappr doesn’t correct words this short: {}.",
            short.join(", ")
        ));
    }
    left
}

/// About the values in [`Later`].
fn left_for_later(old: &Stored, later: &Later) -> Vec<String> {
    let mut left = Vec::new();
    if let Some(key) = &later.key {
        left.push(format!(
            "{key} still belongs to Handy. Yappr has a key of its own."
        ));
    }
    if word(&old.paste_method) == Some("none") {
        left.push("Yappr always puts your text at the cursor.".into());
    }
    if word(&old.paste_method) == Some("external_script") {
        left.push(
            "Your script isn’t in use. Handy gives it the text in a way that other \
             programs can read, and Yappr doesn’t do that."
                .into(),
        );
    }
    if let Some(tool) = later
        .typing_tool
        .filter(|t| !matches!(*t, "auto" | "wtype"))
    {
        left.push(format!("Yappr types with wtype, not with {tool}."));
    }
    left
}

impl Translated {
    /// Handy only knows the microphone's name. The id is better, because two
    /// can have the same name.
    fn microphone_id(&self, devices: &[Device]) -> Option<String> {
        let name = self.microphone.as_ref()?;
        let found = devices.iter().find(|d| d.name == *name);
        Some(found.map_or_else(|| name.clone(), |d| d.id.clone()))
    }

    /// Everything but the model, which has to be here first. Words are added
    /// to the ones that are there.
    pub fn apply(&self, devices: &[Device], s: &mut Settings) {
        fn put<T: Clone>(to: &mut T, from: &Option<T>) {
            if let Some(value) = from {
                to.clone_from(value);
            }
        }
        put(&mut s.languages, &self.languages);
        put(&mut s.language, &self.language);
        if let Some(id) = self.microphone_id(devices) {
            s.dictation.microphone = Some(id);
            s.dictation.microphone_name.clone_from(&self.microphone);
        }
        for word in &self.words {
            if !s.vocabulary.terms.contains(word) {
                s.vocabulary.terms.push(word.clone());
            }
        }
        put(&mut s.vocabulary.max_error_ratio, &self.max_error_ratio);
        put(
            &mut s.dictation.unload_model_after_seconds,
            &self.unload_model_after_seconds,
        );
        put(&mut s.dictation.overlay, &self.overlay);
        put(&mut s.dictation.press, &self.press);
        put(&mut s.dictation.keep_history, &self.keep_history);
        put(&mut s.dictation.insert, &self.insert);
    }

    /// What [`Self::apply`] changes, for people.
    pub fn list(&self) -> Vec<String> {
        let mut list = Vec::new();
        let mut say = |applies: bool, words: &str| {
            if applies {
                list.push(words.to_owned());
            }
        };
        say(
            self.languages.is_some() || self.language.is_some(),
            "your languages",
        );
        say(self.microphone.is_some(), "your microphone");
        let own = match self.words.len() {
            1 => "a word of your own".to_owned(),
            n => format!("{n} words of your own"),
        };
        say(!self.words.is_empty(), &own);
        say(self.max_error_ratio.is_some(), "how words are corrected");
        say(self.press.is_some(), "holding or pressing the key");
        say(self.insert.is_some(), "typing or pasting");
        say(self.overlay == Some(true), "the overlay");
        say(self.overlay == Some(false), "no overlay");
        say(self.keep_history == Some(false), "no history");
        say(
            self.unload_model_after_seconds.is_some(),
            "when an unused model is unloaded",
        );
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{catalog::catalog, paths::testing::Temp};
    use serde_json::json;

    const SECRET: &str = "sk-do-not-touch-this";

    fn from(settings: Value) -> Translated {
        let temp = Temp::new();
        let file = temp.0.join("settings_store.json");
        fs::write(&file, json!({ "settings": settings }).to_string()).unwrap();
        translate(&file, catalog()).unwrap()
    }

    /// As Handy 0.10 writes it, with everything changed.
    fn current() -> Value {
        json!({
            "settings_schema_version": 3,
            "bindings": {
                "transcribe": {
                    "id": "transcribe", "name": "Transcribe", "description": "",
                    "default_binding": "ctrl+alt+space", "current_binding": "ctrl+shift+d"
                },
                "cancel": {
                    "id": "cancel", "name": "Cancel", "description": "",
                    "default_binding": "escape", "current_binding": "escape"
                }
            },
            "shortcut_activation": "toggle",
            "selected_model": "handy-computer/whisper-small-gguf/whisper-small-Q8_0.gguf",
            "selected_microphone": "Blue Yeti",
            "selected_language": "de",
            "spoken_languages": ["en", "de", "zh-Hans", "klingon"],
            "custom_words": ["Hyprland", "GUI", "Hyprland"],
            "word_correction_threshold": 0.3,
            "model_unload_timeout": "min15",
            "overlay_style": "live",
            "overlay_position": "bottom",
            "history_limit": 0,
            "recording_retention_period": "preserve_limit",
            "paste_method": "ctrl_shift_v",
            "typing_tool": "ydotool",
            "external_script_path": null,
            "post_process_enabled": true,
            "post_process_api_keys": { "openai": SECRET },
            "mute_while_recording": true
        })
    }

    #[test]
    fn current_settings_are_translated() {
        let new = from(current());
        let mut s = Settings::default();
        new.apply(&[], &mut s);
        assert_eq!(s.languages, ["en", "de", "zh"]);
        assert_eq!(s.language.as_deref(), Some("de"));
        assert_eq!(new.model.as_deref(), Some("whisper-small"));
        assert_eq!(s.model, None, "not before it's here");
        assert_eq!(s.dictation.microphone.as_deref(), Some("Blue Yeti"));
        assert_eq!(s.dictation.microphone_name.as_deref(), Some("Blue Yeti"));
        assert_eq!(s.vocabulary.terms, ["Hyprland", "GUI"]);
        assert_eq!(s.vocabulary.max_error_ratio, 0.3);
        assert_eq!(s.dictation.unload_model_after_seconds, 900);
        assert!(s.dictation.overlay && !s.dictation.keep_history);
        assert_eq!(s.dictation.press, Press::Once);
        assert_eq!(s.dictation.insert, Insert::Paste);
        assert_eq!(s.dictation.key, "F8", "that's for later");
        let left = new.left.join("\n");
        for words in ["AI", "mute", "short: GUI.", "ydotool", "CTRL + SHIFT + D"] {
            assert!(left.contains(words), "{words} in {left}");
        }
    }

    /// Written by 0.9 and before.
    #[test]
    fn older_settings_are_translated() {
        let new = from(json!({
            "push_to_talk": true,
            "selected_model": "turbo",
            "selected_language": "zh-Hant",
            "overlay_position": "none",
            "log_level": 2,
            "transcribe_gpu_device": 1,
            "paste_method": "direct",
        }));
        assert_eq!(new.press, Some(Press::Hold));
        assert_eq!(new.model.as_deref(), Some("whisper-large-v3-turbo"));
        assert_eq!(new.language, Some(Some("zh".into())));
        assert_eq!(new.languages, Some(vec!["zh".into()]));
        assert_eq!(new.overlay, Some(false));
        assert_eq!(new.insert, Some(Insert::Type));
        let new = from(json!({ "push_to_talk": false, "overlay_position": "top" }));
        assert_eq!((new.press, new.overlay), (Some(Press::Once), Some(true)));
        // The newer names win if both are there.
        let new = from(json!({
            "push_to_talk": true, "shortcut_activation": "toggle",
            "overlay_position": "none", "overlay_style": "minimal",
        }));
        assert_eq!((new.press, new.overlay), (Some(Press::Once), Some(true)));
    }

    #[test]
    fn what_handy_does_not_say_stays_as_it_is() {
        let mut mine = Settings {
            languages: vec!["pl".into()],
            language: Some("pl".into()),
            ..Default::default()
        };
        mine.dictation.microphone = Some("mine".into());
        mine.dictation.press = Press::Once;
        mine.dictation.overlay = false;
        mine.dictation.keep_history = false;
        mine.vocabulary.terms = vec!["Yappr".into()];
        for nothing in [
            json!({}),
            json!({
                "selected_microphone": null, "custom_words": [], "spoken_languages": [],
                "word_correction_threshold": 0.18, "history_limit": 5,
                "recording_retention_period": "preserve_limit", "selected_model": "",
            }),
        ] {
            let new = from(nothing);
            let mut after = mine.clone();
            new.apply(&[], &mut after);
            assert_eq!(after, mine);
            assert!(new.list().is_empty() && new.left.is_empty(), "{new:?}");
        }
        from(json!({ "custom_words": ["Hyprland", "Yappr"] })).apply(&[], &mut mine);
        assert_eq!(mine.vocabulary.terms, ["Yappr", "Hyprland"]);
    }

    #[test]
    fn one_odd_value_does_not_lose_the_others() {
        let new = from(json!({
            "spoken_languages": "en",
            "custom_words": ["Hyprland", 5, null, " "],
            "selected_microphone": { "name": "x" },
            "model_unload_timeout": "a fortnight",
            "shortcut_activation": 7,
            "push_to_talk": "yes",
            "bindings": [],
            "paste_method": "telepathy",
            "word_correction_threshold": -1,
            "overlay_style": "minimal",
        }));
        assert_eq!(new.words, ["Hyprland"]);
        assert_eq!(new.overlay, Some(true));
        assert_eq!(
            new,
            Translated {
                words: vec!["Hyprland".into()],
                overlay: Some(true),
                ..Default::default()
            }
        );
    }

    #[test]
    fn a_damaged_file_gives_nothing() {
        let temp = Temp::new();
        let file = temp.0.join("settings_store.json");
        assert!(translate(&file, catalog()).is_none(), "missing");
        for text in ["", "{\"settings\": {\"selected_", "{\"settings\": 5}"] {
            fs::write(&file, text).unwrap();
            assert!(translate(&file, catalog()).is_none(), "{text}");
        }
        // Handy writes this before it has any.
        fs::write(&file, "{}").unwrap();
        assert_eq!(translate(&file, catalog()), Some(Translated::default()));
    }

    #[test]
    fn keys_for_ai_services_are_left_alone() {
        let new = from(current());
        let mut s = Settings::default();
        new.apply(&[], &mut s);
        assert!(!format!("{new:?}{s:?}").contains(SECRET));
    }

    #[test]
    fn a_connected_microphone_is_found_by_its_name() {
        let device = |id: &str, name: &str| Device {
            id: id.into(),
            name: name.into(),
            is_default: false,
        };
        let devices = [device("a", "Webcam"), device("b", "Blue Yeti")];
        let new = from(json!({ "selected_microphone": "Blue Yeti" }));
        let mut s = Settings::default();
        new.apply(&devices, &mut s);
        assert_eq!(s.dictation.microphone.as_deref(), Some("b"));
        assert_eq!(s.dictation.microphone_name.as_deref(), Some("Blue Yeti"));
        assert_eq!(
            from(json!({ "selected_microphone": "Default" })).microphone,
            None
        );
    }

    #[test]
    fn shortcuts_get_hyprlands_spelling() {
        for (handy, ours) in [
            ("ctrl+space", "CTRL + space"),
            ("shift+alt+ctrl+super+a", "SUPER + CTRL + ALT + SHIFT + A"),
            ("option_left+f13", "ALT + F13"),
            ("f8", "F8"),
            ("control + pageup", "CTRL + Page_Up"),
            ("ctrl+numpad +", "CTRL + KP_Add"),
            ("numpad 5", "KP_5"),
            ("super+`", "SUPER + grave"),
            ("esc", "Escape"),
        ] {
            assert_eq!(hyprland_key(handy).as_deref(), Some(ours), "{handy}");
        }
        for impossible in ["", "ctrl", "fn+space", "a+b", "f99", "numpad", "wheel"] {
            assert_eq!(hyprland_key(impossible), None, "{impossible}");
        }
    }

    #[test]
    fn values_for_later_have_the_agreed_spelling() {
        assert_eq!(
            from(current()).later,
            Later {
                key: Some("CTRL + SHIFT + D".into()),
                insert: Some("ctrl_shift_v"),
                typing_tool: Some("ydotool"),
                script: None,
            }
        );
        for (handy, ours) in [
            ("direct", "type"),
            ("ctrl_v", "ctrl_v"),
            ("shift_insert", "shift_insert"),
            ("none", "none"),
        ] {
            let later = from(json!({ "paste_method": handy })).later;
            assert_eq!(later.insert, Some(ours));
        }
    }

    /// Handy passes the text as an argument, which others can read.
    #[test]
    fn a_script_comes_along_but_is_not_switched_on() {
        let new = from(json!({
            "paste_method": "external_script", "external_script_path": "/home/me/type.sh",
        }));
        assert_eq!(new.later.script.as_deref(), Some("/home/me/type.sh"));
        assert_eq!((new.later.insert, new.insert), (None, None));
        assert!(new.left.iter().any(|l| l.contains("script isn’t in use")));
    }
}
