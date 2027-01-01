//! Everything the user can choose, in one TOML file.

use crate::{
    net::protocol::{WORDS_AT_MOST, clean_word},
    paths::{Paths, write_private},
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Whether the first-run questions have been answered.
    pub setup_done: bool,
    /// The languages spoken, best first. Never empty after setup.
    pub languages: Vec<String>,
    /// Always this one, instead of detecting which is spoken.
    pub language: Option<String>,
    /// The speech model on this computer.
    pub model: Option<String>,
    pub dictation: Dictation,
    pub computers: Computers,
    pub vocabulary: Vocabulary,
    pub output: Output,
    /// Where the first-run questions were left.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setup: Option<crate::setup::Progress>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dictation {
    /// In Hyprland's spelling, such as "SUPER + CTRL + space".
    pub key: String,
    /// `None` is Shift and the key.
    pub cancel_key: Option<String>,
    pub press: Press,
    /// `None` is the system's default microphone.
    pub microphone: Option<String>,
    /// What it's called, for when it isn't plugged in.
    pub microphone_name: Option<String>,
    pub insert: Insert,
    /// What types and presses keys.
    pub typing_tool: TypingTool,
    /// The user's own script, for `Insert::Script`.
    pub script: Option<String>,
    pub keep_history: bool,
    pub overlay: bool,
    /// Pause music and videos during a recording.
    pub pause_media: bool,
    pub max_seconds: u32,
    pub unload_model_after_seconds: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Press {
    Hold,
    Once,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Insert {
    Type,
    /// With the keys that the focused app pastes with.
    Paste,
    CtrlV,
    CtrlShiftV,
    ShiftInsert,
    /// A script of the user's own gets the text.
    Script,
    /// The text only goes to the clipboard.
    None,
}

/// The program that types and presses keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TypingTool {
    /// Whatever works on this desktop.
    #[default]
    Auto,
    Wtype,
    Kwtype,
    Dotool,
    Ydotool,
    Xdotool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Computers {
    /// The paired computer that transcribes, or `None` for this one.
    pub transcribe_on: Option<String>,
    /// Transcribe here while the other computer can't be reached.
    pub step_in: bool,
    /// Let paired computers use this one.
    pub share: bool,
    pub port: u16,
}

pub const DEFAULT_PORT: u16 = 7411;

/// Names and jargon to correct in every transcript.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Vocabulary {
    pub enabled: bool,
    /// Matched loosely: a term survives being slightly misheard.
    pub terms: Vec<String>,
    /// Matched exactly, for short words that loose matching would confuse.
    pub replacements: Vec<Replacement>,
    /// The share of a term that may be wrong and still match.
    pub max_error_ratio: f64,
    pub min_term_chars: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Replacement {
    pub from: String,
    pub to: String,
}

/// How a text comes out. See [`crate::output`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Output {
    /// Whether `words` are left out.
    pub leave_out: bool,
    pub words: Vec<String>,
    pub letters: Letters,
    pub full_stop: FullStop,
    /// So the next text doesn't stick to this one.
    pub space_after: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Letters {
    /// As the model wrote them.
    #[default]
    AsHeard,
    CapitalStart,
    Small,
}

/// The one at the end of the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FullStop {
    #[default]
    AsHeard,
    Always,
    Never,
}

/// Why a word or a replacement wasn't added.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// Empty, or far too long.
    Odd,
    /// It's there already, spelled the same.
    Known,
    /// There are too many.
    Full,
}

impl Default for Dictation {
    fn default() -> Self {
        Self {
            key: "F8".into(),
            cancel_key: None,
            press: Press::Hold,
            microphone: None,
            microphone_name: None,
            insert: Insert::Type,
            typing_tool: TypingTool::Auto,
            script: None,
            keep_history: true,
            overlay: true,
            pause_media: false,
            max_seconds: 300,
            unload_model_after_seconds: 600,
        }
    }
}

impl Default for Computers {
    fn default() -> Self {
        Self {
            transcribe_on: None,
            step_in: true,
            share: false,
            port: DEFAULT_PORT,
        }
    }
}

impl Default for Vocabulary {
    fn default() -> Self {
        Self {
            enabled: true,
            terms: Vec::new(),
            replacements: Vec::new(),
            max_error_ratio: 0.25,
            min_term_chars: 5,
        }
    }
}

impl Default for Output {
    fn default() -> Self {
        // "er" isn't among them, because it's a word in German. The window
        // shows the last one first.
        let words = ["öhm", "ähm", "äh", "hm", "erm", "uhm", "uh", "um"];
        Self {
            leave_out: false,
            words: words.map(str::to_owned).into(),
            letters: Letters::AsHeard,
            full_stop: FullStop::AsHeard,
            space_after: false,
        }
    }
}

impl Output {
    /// Adds a word to leave out. Case doesn't matter.
    pub fn skip(&mut self, word: &str) -> Result<(), Refused> {
        let quotes_and_marks = |c: char| "\"'“”„‚‘’«».,;:!?…".contains(c);
        let word = clean_word(word.trim().trim_matches(quotes_and_marks)).ok_or(Refused::Odd)?;
        // Anything else is never found as a word.
        if !word
            .chars()
            .all(|c| c.is_alphanumeric() || " -'’".contains(c))
        {
            return Err(Refused::Odd);
        }
        let small = word.to_lowercase();
        if self.words.iter().any(|w| w.to_lowercase() == small) {
            return Err(Refused::Known);
        }
        if self.words.len() >= WORDS_AT_MOST {
            return Err(Refused::Full);
        }
        self.words.push(word);
        Ok(())
    }
}

impl Vocabulary {
    /// What paired phones get to see.
    pub fn shared(&self) -> Vec<String> {
        let fine = |t: &&String| clean_word(t).is_some_and(|c| c == **t);
        let terms = self.terms.iter().filter(fine);
        terms.take(WORDS_AT_MOST).cloned().collect()
    }

    /// Adds a word. In another spelling it takes the place of the old one.
    pub fn teach(&mut self, word: &str) -> Result<(), Refused> {
        let word = clean_word(word).ok_or(Refused::Odd)?;
        if self.terms.contains(&word) {
            return Err(Refused::Known);
        }
        let small = word.to_lowercase();
        let full = self.terms.len() >= WORDS_AT_MOST;
        match self.terms.iter_mut().find(|t| t.to_lowercase() == small) {
            Some(term) => *term = word,
            None if !full => self.terms.push(word),
            None => return Err(Refused::Full),
        }
        Ok(())
    }

    pub fn unteach(&mut self, word: &str) {
        self.terms.retain(|t| t != word);
    }

    /// Adds a replacement. Case doesn't matter in what is heard, so there is
    /// one for each, and a new one takes the place of the old one.
    pub fn replace(&mut self, from: &str, to: &str) -> Result<(), Refused> {
        // Nothing at all would be found between any two letters.
        let from = clean_word(from).ok_or(Refused::Odd)?;
        let to = to.trim().to_owned();
        if to.is_empty() {
            return Err(Refused::Odd);
        }
        let new = Replacement { from, to };
        if self.replacements.contains(&new) {
            return Err(Refused::Known);
        }
        let small = new.from.to_lowercase();
        let mut all = self.replacements.iter_mut();
        match all.find(|r| r.from.to_lowercase() == small) {
            Some(old) => *old = new,
            None => self.replacements.push(new),
        }
        Ok(())
    }
}

const HEADER: &str =
    "# Yappr's settings. The app rewrites this file when you change something in it.\n\n";

impl Settings {
    /// What to listen for. Empty means any language.
    pub fn listen_for(&self) -> Vec<String> {
        match &self.language {
            Some(language) => vec![language.clone()],
            // Someone who picks "Detect" with one language expects more.
            None if self.languages.len() == 1 => Vec::new(),
            None => self.languages.clone(),
        }
    }

    fn parse(text: &str) -> Result<Self> {
        let mut settings: Self = toml::from_str(text)?;
        let d = &mut settings.dictation;
        d.max_seconds = d.max_seconds.clamp(5, 1800);
        d.tidy_keys();
        Ok(settings)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        write_private(
            path,
            (HEADER.to_owned() + &toml::to_string_pretty(self)?).as_bytes(),
        )
    }
}

/// How the settings came to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    Loaded,
    New,
    /// Taken over from the old Yappr. Its file was backed up under this name.
    Migrated(std::path::PathBuf),
    /// The file couldn't be read and was moved here.
    Damaged(std::path::PathBuf),
}

/// Loads the settings, taking over the old app's on the first start.
pub fn load(paths: &Paths) -> Result<(Settings, Origin)> {
    let path = paths.settings();
    match fs::read_to_string(&path) {
        Ok(text) => match Settings::parse(&text) {
            Ok(settings) => return Ok((settings, Origin::Loaded)),
            Err(e) => {
                log::error!("{} can't be read: {e:#}", path.display());
                let kept = unused_name(&path, "damaged");
                fs::rename(&path, &kept)?;
                let settings = Settings::default();
                settings.save(&path)?;
                return Ok((settings, Origin::Damaged(kept)));
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e).with_context(|| format!("can't read {}", path.display())),
    }
    for old in paths.old_settings() {
        let Ok(text) = fs::read_to_string(&old) else {
            continue;
        };
        let settings = migrate(&text);
        let backup = unused_name(&old, "before-1.0");
        write_private(&backup, text.as_bytes())?;
        settings.save(&path)?;
        return Ok((settings, Origin::Migrated(backup)));
    }
    let settings = Settings::default();
    settings.save(&path)?;
    Ok((settings, Origin::New))
}

pub(crate) fn unused_name(path: &Path, suffix: &str) -> std::path::PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    (0..)
        .map(|n| match n {
            0 => path.with_file_name(format!("{name}.{suffix}")),
            n => path.with_file_name(format!("{name}.{suffix}-{n}")),
        })
        .find(|p| !p.exists())
        .expect("some name is free")
}

/// Takes over what still exists in this version: microphone, recording limit,
/// insertion method and vocabulary. Each is read on its own, so one odd value
/// doesn't lose the others.
fn migrate(old: &str) -> Settings {
    let mut new = Settings::default();
    let Ok(old) = toml::from_str::<toml::Table>(old) else {
        log::warn!("the old settings can't be read; starting with the defaults");
        return new;
    };
    let get = |section: &str, key: &str| old.get(section).and_then(|s| s.get(key));

    new.dictation.microphone = get("audio", "device")
        .and_then(toml::Value::as_str)
        .filter(|name| !name.is_empty() && *name != "default")
        .map(str::to_owned);
    if let Some(seconds) = get("audio", "max_seconds").and_then(toml::Value::as_integer) {
        new.dictation.max_seconds = seconds.clamp(5, 1800) as u32;
    }
    // Every other method went through the clipboard.
    new.dictation.insert = match get("inject", "backend").and_then(toml::Value::as_str) {
        None | Some("wtype") => Insert::Type,
        Some(_) => Insert::Paste,
    };
    if let Some(vocabulary) = old.get("vocabulary") {
        match vocabulary.clone().try_into() {
            Ok(vocabulary) => new.vocabulary = vocabulary,
            Err(e) => log::warn!("the old vocabulary can't be read: {e}"),
        }
    }
    new
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::testing::Temp;

    const OLD: &str = r#"
[audio]
device = "alsa_input.usb-Blue_Yeti"
max_seconds = 90
vad_padding_ms = 200

[asr]
model = "parakeet-tdt-v3"

[inject]
backend = "ydotool"
trailing_space = false

[vocabulary]
enabled = true
terms = ["Hyprland", "sanity.ventures"]
max_error_ratio = 0.3
min_term_chars = 6

[[vocabulary.replacements]]
from = "squi"
to = "GUI"
"#;

    fn check_migrated(paths: &Paths, old: &Path) {
        let (settings, origin) = load(paths).unwrap();
        assert_eq!(
            settings.dictation.microphone.as_deref(),
            Some("alsa_input.usb-Blue_Yeti")
        );
        assert_eq!(settings.dictation.max_seconds, 90);
        assert_eq!(settings.dictation.insert, Insert::Paste);
        assert_eq!(settings.vocabulary.terms, ["Hyprland", "sanity.ventures"]);
        assert_eq!(settings.vocabulary.replacements[0].to, "GUI");
        assert_eq!(settings.vocabulary.min_term_chars, 6);
        assert!(!settings.setup_done);
        let Origin::Migrated(backup) = origin else {
            panic!("{origin:?}");
        };
        assert_eq!(fs::read_to_string(backup).unwrap(), OLD);
        assert_eq!(fs::read_to_string(old).unwrap(), OLD);
        // Only once.
        assert_eq!(load(paths).unwrap(), (settings, Origin::Loaded));
    }

    #[test]
    fn old_settings_are_taken_over_from_the_state_folder() {
        let temp = Temp::new();
        let paths = temp.paths();
        let old = paths.state.join("config.toml");
        fs::write(&old, OLD).unwrap();
        // The older place loses.
        fs::write(
            paths.config.join("config.toml"),
            "[audio]\nmax_seconds = 7\n",
        )
        .unwrap();
        check_migrated(&paths, &old);
    }

    #[test]
    fn old_settings_are_taken_over_from_the_config_folder() {
        let temp = Temp::new();
        let paths = temp.paths();
        let old = paths.config.join("config.toml");
        fs::write(&old, OLD).unwrap();
        check_migrated(&paths, &old);
    }

    #[test]
    fn one_odd_old_value_does_not_lose_the_others() {
        let settings = migrate(
            "[audio]\ndevice = 5\nmax_seconds = 60\n[inject]\nbackend = \"wtype\"\n\
             [vocabulary]\nterms = \"oops\"\n",
        );
        assert_eq!(settings.dictation.microphone, None);
        assert_eq!(settings.dictation.max_seconds, 60);
        assert_eq!(settings.dictation.insert, Insert::Type);
        assert_eq!(settings.vocabulary, Vocabulary::default());
        assert_eq!(migrate("not toml ["), Settings::default());
    }

    #[test]
    fn a_new_installation_starts_with_the_defaults() {
        let temp = Temp::new();
        let paths = temp.paths();
        let (settings, origin) = load(&paths).unwrap();
        assert_eq!((settings, origin), (Settings::default(), Origin::New));
        assert!(paths.settings().exists());
    }

    #[test]
    fn a_damaged_file_is_kept_and_replaced() {
        let temp = Temp::new();
        let paths = temp.paths();
        fs::write(paths.settings(), "languages = 3").unwrap();
        let (settings, origin) = load(&paths).unwrap();
        assert_eq!(settings, Settings::default());
        let Origin::Damaged(kept) = origin else {
            panic!("{origin:?}");
        };
        assert_eq!(fs::read_to_string(kept).unwrap(), "languages = 3");
    }

    #[test]
    fn settings_from_another_version_still_load() {
        let settings = Settings::parse(
            "languages = [\"de\"]\nfrom_the_future = 1\n[dictation]\nkey = \"F7\"\n",
        )
        .unwrap();
        assert_eq!(settings.languages, ["de"]);
        assert_eq!(settings.dictation.key, "F7");
        assert_eq!(settings.dictation.cancel_key, None);
        assert_eq!(settings.dictation.max_seconds, 300);
        assert!(!settings.dictation.pause_media);
    }

    #[test]
    fn keys_written_by_hand_are_spelled_like_everyone_expects() {
        let keys = |key: &str, cancel: &str| {
            let text = format!("[dictation]\nkey = '{key}'\ncancel_key = '{cancel}'\n");
            let d = Settings::parse(&text).unwrap().dictation;
            (d.key, d.cancel_key)
        };
        assert_eq!(
            keys("ctrl+super+Space", "Super + Esc"),
            ("SUPER + CTRL + space".into(), Some("SUPER + Escape".into()))
        );
        assert_eq!(keys("banana", "banana"), ("F8".into(), None));
    }

    #[test]
    fn settings_survive_a_round_trip() {
        let mut settings = Settings::default();
        settings.computers.transcribe_on = Some("abc".into());
        settings.dictation.press = Press::Once;
        settings.dictation.key = "SUPER + CTRL + space".into();
        settings.dictation.cancel_key = Some("SUPER + Escape".into());
        settings.vocabulary.replacements.push(Replacement {
            from: "a \"b\"".into(),
            to: "ü\n".into(),
        });
        let text = toml::to_string_pretty(&settings).unwrap();
        assert_eq!(Settings::parse(&text).unwrap(), settings);
    }

    #[test]
    fn older_settings_leave_every_text_as_it_is() {
        let old = "[vocabulary]\nterms = [\"Hyprland\"]\n";
        let output = Settings::parse(old).unwrap().output;
        assert_eq!(output, Output::default());
        assert!(!output.leave_out && !output.space_after);
        assert_eq!(output.letters, Letters::AsHeard);
        assert_eq!(output.full_stop, FullStop::AsHeard);
        assert!(output.words.contains(&"um".into()));
    }

    #[test]
    fn how_a_text_comes_out_keeps_its_names() {
        let written = "[output]\nleave_out = true\nwords = []\nletters = \"capital_start\"\n\
            full_stop = \"never\"\nspace_after = true\n";
        let mut settings = Settings::parse(written).unwrap();
        let expected = Output {
            leave_out: true,
            words: Vec::new(),
            letters: Letters::CapitalStart,
            full_stop: FullStop::Never,
            space_after: true,
        };
        assert_eq!(settings.output, expected);
        let text = toml::to_string_pretty(&settings).unwrap();
        assert!(text.contains(written), "{text}");

        settings.output.letters = Letters::Small;
        settings.output.full_stop = FullStop::Always;
        let text = toml::to_string_pretty(&settings).unwrap();
        assert!(text.contains("\"small\"") && text.contains("\"always\""));
        assert_eq!(Settings::parse(&text).unwrap(), settings);
    }

    #[test]
    fn a_word_to_leave_out_is_there_once() {
        let mut output = Output::default();
        let before = output.words.len();
        assert_eq!(output.skip(" “You  know,” "), Ok(()));
        assert_eq!(output.words[before..], ["You know"]);
        assert_eq!(output.skip("you know"), Err(Refused::Known));
        assert_eq!(output.skip("Um..."), Err(Refused::Known));
        for odd in ["", " ", "...", "c++", "a@b", &"a".repeat(500)] {
            assert_eq!(output.skip(odd), Err(Refused::Odd), "{odd}");
        }
        assert_eq!(output.words.len(), before + 1);
    }

    #[test]
    fn a_word_is_there_once_in_the_latest_spelling() {
        let mut v = Vocabulary::default();
        assert_eq!(v.teach("  hyprland "), Ok(()));
        assert_eq!(v.teach("Kubernetes"), Ok(()));
        assert_eq!(v.teach("Hyprland"), Ok(()));
        assert_eq!(v.terms, ["Hyprland", "Kubernetes"]);
        assert_eq!(v.teach("Hyprland"), Err(Refused::Known));
        assert_eq!(v.teach(" "), Err(Refused::Odd));
        assert_eq!(v.teach(&"a".repeat(500)), Err(Refused::Odd));
        assert_eq!(v.terms.len(), 2);
    }

    #[test]
    fn a_full_list_of_words_still_takes_another_spelling() {
        let mut v = Vocabulary {
            terms: (0..WORDS_AT_MOST).map(|n| format!("word{n}")).collect(),
            ..Vocabulary::default()
        };
        assert_eq!(v.teach("another"), Err(Refused::Full));
        assert_eq!(v.teach("Word7"), Ok(()));
        assert_eq!(v.terms.len(), WORDS_AT_MOST);
        assert_eq!(v.terms[7], "Word7");
    }

    #[test]
    fn what_is_heard_has_one_replacement() {
        let mut v = Vocabulary::default();
        assert_eq!(v.replace("k8", "k8s"), Ok(()));
        assert_eq!(v.replace("vs  coat", " VS Code "), Ok(()));
        assert_eq!(v.replace("K8", "Kubernetes"), Ok(()));
        let all: Vec<_> = v.replacements.iter().map(|r| (&*r.from, &*r.to)).collect();
        assert_eq!(all, [("K8", "Kubernetes"), ("vs coat", "VS Code")]);
        assert_eq!(v.replace("K8", "Kubernetes"), Err(Refused::Known));
        assert_eq!(v.replace("", "x"), Err(Refused::Odd));
        assert_eq!(v.replace("x", "  "), Err(Refused::Odd));
        assert_eq!(v.replacements.len(), 2);
    }

    #[test]
    fn ways_to_insert_keep_their_names() {
        let read = |line: &str| Settings::parse(&format!("[dictation]\n{line}\n")).unwrap();
        for (name, insert) in [
            ("type", Insert::Type),
            ("paste", Insert::Paste),
            ("ctrl_v", Insert::CtrlV),
            ("ctrl_shift_v", Insert::CtrlShiftV),
            ("shift_insert", Insert::ShiftInsert),
            ("script", Insert::Script),
            ("none", Insert::None),
        ] {
            let mut settings = read(&format!("insert = \"{name}\""));
            assert_eq!(settings.dictation.insert, insert);
            settings.dictation.script = Some("~/bin/insert".into());
            let text = toml::to_string_pretty(&settings).unwrap();
            assert!(text.contains(&format!("insert = \"{name}\"")), "{text}");
            assert_eq!(Settings::parse(&text).unwrap(), settings);
        }
        for (name, tool) in [
            ("auto", TypingTool::Auto),
            ("wtype", TypingTool::Wtype),
            ("kwtype", TypingTool::Kwtype),
            ("dotool", TypingTool::Dotool),
            ("ydotool", TypingTool::Ydotool),
            ("xdotool", TypingTool::Xdotool),
        ] {
            let settings = read(&format!("typing_tool = \"{name}\""));
            assert_eq!(settings.dictation.typing_tool, tool);
            let text = toml::to_string_pretty(&settings).unwrap();
            assert!(
                text.contains(&format!("typing_tool = \"{name}\"")),
                "{text}"
            );
        }
    }

    #[test]
    fn settings_from_before_there_were_tools_behave_the_same() {
        let settings = Settings::parse("[dictation]\ninsert = \"paste\"\n").unwrap();
        assert_eq!(settings.dictation.insert, Insert::Paste);
        assert_eq!(settings.dictation.typing_tool, TypingTool::Auto);
        assert_eq!(settings.dictation.script, None);
        assert_eq!(Settings::default().dictation.insert, Insert::Type);
    }
}
