//! Typing on the keyboard, with a text field that does what Android's would.

use std::path::PathBuf;
use yappr_phone::typing::{
    Choice, Edit, Hand, KeyboardSettings, Kind, List, Now, Press, Shift, Shortcut, Size, Typing,
    field::Field,
    keys,
    layout::{Does, Language, Page, Places},
    words_back,
};

const CHAT: u32 = 0x4041;

struct Screen {
    typing: Typing,
    settings: KeyboardSettings,
    field: Field,
    /// That before the cursor.
    text: String,
    after: String,
    /// Where the word that is being written begins.
    word: Option<usize>,
    shift: Shift,
    time: u64,
    /// The bar is up to date at every key.
    slow: bool,
}

fn folder() -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("yappr-typing-{}-{next}", std::process::id());
    let dir = std::env::temp_dir().join(name);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

impl Screen {
    fn new(language: &str, input: u32) -> Self {
        Self::at(&folder(), language, input, 0)
    }

    fn at(dir: &std::path::Path, language: &str, input: u32, options: u32) -> Self {
        let mut screen = Self {
            typing: Typing::open(dir),
            settings: KeyboardSettings {
                languages: language.split(' ').map(str::to_owned).collect(),
                ..Default::default()
            },
            field: Field::from_android(input, options),
            text: String::new(),
            after: String::new(),
            word: None,
            shift: Shift::Off,
            time: 0,
            slow: false,
        };
        screen.begin();
        screen.read();
        screen
    }

    fn read(&mut self) {
        while let Some(list) = self.typing.needs() {
            let file = format!("{}/words/{}", env!("CARGO_MANIFEST_DIR"), list.file());
            assert_eq!(List::from_file(&list.file()), Some(list));
            let text = std::fs::read_to_string(file).unwrap();
            self.typing.read(list, &text);
        }
    }

    fn begin(&mut self) {
        self.text.clear();
        self.after.clear();
        self.word = None;
        let now = self.typing.begin(self.field, &self.settings, "");
        self.take(now);
    }

    #[track_caller]
    fn take(&mut self, now: Now) {
        for edit in now.edits {
            let start = self.word.unwrap_or(self.text.len());
            match edit {
                Edit::Compose { text } => {
                    self.text.replace_range(start.., &text);
                    self.word = Some(start);
                }
                Edit::Commit { text } => {
                    self.text.replace_range(start.., &text);
                    self.word = None;
                }
                Edit::Finish => self.word = None,
                Edit::Delete { count, after } => {
                    assert_eq!(self.word, None, "a word is being written");
                    self.after.drain(..after);
                    for _ in 0..count {
                        self.text.pop();
                    }
                }
                Edit::Backspace => {
                    self.text.pop();
                }
                Edit::Resume { count } => {
                    let start = self.text.chars().count() - count;
                    self.word = self.text.char_indices().nth(start).map(|(at, _)| at);
                }
            }
        }
        assert_eq!(now.writing, self.word.is_some());
        self.shift = now.shift;
    }

    #[track_caller]
    fn press(&mut self, press: Press) {
        self.time += 1000;
        let now = self.typing.press(press, Some(&self.text), self.time);
        self.take(now);
        if self.slow {
            self.typing.suggestions();
        }
    }

    /// Letters as on the keys, a `<` for delete. Capitals press shift first.
    #[track_caller]
    fn write(&mut self, keys: &str) -> &mut Self {
        for key in keys.chars() {
            match key {
                ' ' => self.press(Press::Space),
                '<' => self.press(Press::Delete),
                '\n' => self.press(Press::Enter),
                key => {
                    if key.is_uppercase() && self.shift == Shift::Off {
                        self.press(Press::Shift);
                    }
                    let text = key.to_lowercase().to_string();
                    self.press(Press::Type(text, None));
                }
            }
        }
        self
    }

    fn bar(&self) -> Vec<(String, Kind)> {
        let words = self.typing.suggestions().words;
        words.into_iter().map(|w| (w.text, w.kind)).collect()
    }

    fn offered(&self) -> Vec<String> {
        self.bar().into_iter().map(|(text, _)| text).collect()
    }

    #[track_caller]
    fn pick(&mut self, word: &str) {
        assert!(self.offered().iter().any(|w| w == word), "{:?}", self.bar());
        let now = self.typing.pick(word, Some(&self.text));
        self.take(now);
    }

    fn glide(&mut self, word: &str) {
        let places = Places::new(self.settings.current());
        let path: Vec<_> = word.chars().filter_map(|c| places.of(c)).collect();
        let now = self.typing.glide(&path, Some(&self.text));
        self.take(now);
    }
}

#[test]
fn slips_are_corrected_whether_or_not_the_bar_was_quick_enough() {
    for slow in [false, true] {
        let mut english = Screen::new("en", CHAT);
        english.slow = slow;
        english.write("teh wprld is becuase i dont know. ");
        assert_eq!(english.text, "The world is because I don't know. ");
        let mut german = Screen::new("de", CHAT);
        german.slow = slow;
        german.write("das haus ist nciht fuer dich, vieleicht. ");
        assert_eq!(german.text, "Das Haus ist nicht für dich, vielleicht. ");
    }
}

#[test]
fn what_is_right_stays() {
    for (language, text) in [
        ("en", "We can't meet on Monday, but maybe on Friday? OK! "),
        ("en", "It's 5pm and I have 20 of them. "),
        ("de", "Ich esse zum Essen Brot. Haben Sie kommen gesagt? "),
        (
            "de",
            "Die Haustürklingel und der Kinderwagenreifen sind neu. ",
        ),
    ] {
        let mut screen = Screen::new(language, CHAT);
        assert_eq!(screen.write(text).text, text);
    }
}

#[test]
fn delete_brings_back_what_was_typed_and_it_stays() {
    let mut screen = Screen::new("en", CHAT);
    screen.write("say wprld ");
    assert_eq!(screen.text, "Say world ");
    screen.write("<");
    assert_eq!(screen.text, "Say wprld");
    screen.write(" and wprld ");
    assert_eq!(screen.text, "Say wprld and wprld ");
}

#[test]
fn the_word_as_typed_can_be_kept() {
    let mut screen = Screen::new("en", CHAT);
    screen.write("hi wprld");
    let bar = screen.bar();
    assert_eq!(bar[0], ("wprld".into(), Kind::Typed));
    assert_eq!(bar[1], ("world".into(), Kind::Correction));
    screen.pick("wprld");
    assert_eq!(screen.text, "Hi wprld ");
}

#[test]
fn a_picked_word_brings_its_space_which_makes_way_for_a_full_stop() {
    let mut screen = Screen::new("en", CHAT);
    screen.write("see you tomorr");
    screen.pick("tomorrow");
    assert_eq!(screen.text, "See you tomorrow ");
    // Out of habit.
    screen.write(" ");
    assert_eq!(screen.text, "See you tomorrow ");
    screen.write("tomorr");
    screen.pick("tomorrow");
    screen.write(".");
    assert_eq!(screen.text, "See you tomorrow tomorrow. ");
    assert_eq!(screen.shift, Shift::Once);
}

#[test]
fn two_quick_spaces_end_the_sentence() {
    let mut screen = Screen::new("en", CHAT);
    screen.write("done");
    for _ in 0..2 {
        screen.time -= 800;
        screen.press(Press::Space);
    }
    assert_eq!(screen.text, "Done. ");
    screen.write("a  b");
    assert_eq!(screen.text, "Done. A  b", "slowly they stay spaces");
}

#[test]
fn shift_is_for_one_letter_and_twice_for_all() {
    let mut screen = Screen::new("en", 0x1);
    assert_eq!(screen.shift, Shift::Off, "this field wants no capitals");
    screen.press(Press::Shift);
    screen.write("ab");
    assert_eq!(screen.text, "Ab");
    screen.press(Press::Shift);
    screen.time -= 900;
    screen.press(Press::Shift);
    assert_eq!(screen.shift, Shift::Lock);
    screen.write("cd ß");
    assert_eq!(screen.text, "AbCD ẞ");
    screen.press(Press::Shift);
    assert_eq!(screen.shift, Shift::Off);
}

#[test]
fn a_dictated_text_leaves_the_word_before_it_alone() {
    let mut screen = Screen::new("en", CHAT);
    screen.write("wprl");
    let now = screen.typing.insert("and this was said.");
    screen.take(now);
    assert_eq!(screen.text, "Wprl and this was said.");
    screen.write(" next");
    assert_eq!(screen.text, "Wprl and this was said. Next");
}

#[test]
fn what_is_typed_after_a_dictated_text_stands_apart() {
    let mut screen = Screen::new("en", CHAT);
    let now = screen.typing.insert("This was said.");
    screen.take(now);
    screen.write("next");
    assert_eq!(screen.text, "This was said. Next");
    let now = screen.typing.insert("and this");
    screen.take(now);
    screen.write(", too");
    assert_eq!(screen.text, "This was said. Next and this, too");
}

#[test]
fn a_word_isnt_written_twice_when_the_keyboard_closes() {
    let mut screen = Screen::new("en", CHAT);
    screen.write("see wprld");
    // Android finishes the word itself, and the keyboard hears of it later.
    screen.word = None;
    let now = screen.typing.finish();
    screen.take(now);
    assert_eq!(screen.text, "See wprld");
    screen.write(" wprl");
    screen.word = None;
    let now = screen.typing.insert("This was said.");
    screen.take(now);
    assert_eq!(screen.text, "See wprld wprl This was said.");
}

#[test]
fn a_field_that_never_answers_can_still_be_typed_into() {
    let mut screen = Screen::new("en", CHAT);
    for key in "teh end. so".chars() {
        let press = match key {
            ' ' => Press::Space,
            key => Press::Type(key.to_string(), None),
        };
        screen.time += 1000;
        let now = screen.typing.press(press, None, screen.time);
        screen.take(now);
    }
    assert_eq!(screen.text, "The end. So");
}

#[test]
fn the_cursor_can_go_back_into_a_word() {
    let mut screen = Screen::new("en", CHAT);
    screen.text = "Say wprld".into();
    let now = screen.typing.moved(&screen.text, "", " again", true);
    screen.take(now);
    assert_eq!(screen.offered()[0], "wprld");
    // It was there before, so nobody asked for a correction.
    screen.write(" ");
    assert_eq!(screen.text, "Say wprld ");

    screen.text = "Say wprld".into();
    let now = screen.typing.moved(&screen.text, "", "", true);
    screen.take(now);
    screen.pick("world");
    assert_eq!(screen.text, "Say world ");

    let now = screen.typing.moved("Say wo", "", "rld", true);
    assert!(now.edits.is_empty(), "it's in the middle of a word");
}

#[test]
fn gliding_writes_words_with_spaces_between() {
    let mut screen = Screen::new("en", CHAT);
    screen.glide("hello");
    assert_eq!(screen.text, "Hello");
    assert!(screen.offered().len() > 1);
    screen.glide("world");
    assert_eq!(screen.text, "Hello world");
    screen.write("<");
    assert_eq!(screen.text, "Hello ", "it leaves as it came");
    screen.glide("people");
    screen.write(".");
    assert_eq!(screen.text, "Hello people.");
    screen.glide("thanks");
    assert_eq!(screen.text, "Hello people. Thanks");
    screen.write("a lot");
    assert_eq!(screen.text, "Hello people. Thanks a lot");
}

#[test]
fn the_next_word_is_known_after_a_while() {
    let dir = folder();
    let mut screen = Screen::at(&dir, "en", CHAT, 0);
    screen.write("good morning. good morning. good evening. good ");
    assert_eq!(screen.offered(), ["morning", "evening"]);
    screen.pick("morning");
    assert!(screen.text.ends_with("Good morning "));
    screen.typing.save();

    let mut again = Screen::at(&dir, "en", CHAT, 0);
    again.write("good ");
    assert_eq!(again.offered(), ["morning", "evening"]);
    assert!(again.typing.has_learned());
    again.typing.forget().unwrap();
    assert!(again.offered().is_empty());
    again.typing.save();
    assert!(!dir.join("learned.json").exists());
}

#[test]
fn own_words_are_suggested_and_no_longer_corrected() {
    let mut screen = Screen::new("en", CHAT);
    screen.write("Yappr. We like Yappr and Yappr ");
    screen.write("and Yapp");
    assert!(
        screen.offered().contains(&"Yappr".to_owned()),
        "{}: {:?}",
        screen.text,
        screen.bar()
    );
}

#[test]
fn nothing_is_remembered_where_it_must_not_be() {
    const PRIVATE: u32 = 0x100_0000;
    for (input, options) in [(CHAT, PRIVATE), (0x81, 0), (0x21, 0), (0x11, 0)] {
        let dir = folder();
        let mut screen = Screen::at(&dir, "en", input, options);
        screen.write("geheimnis wprld geheimnis geheimnis geheimnis\n");
        screen.typing.save();
        assert!(!screen.typing.has_learned(), "{input:x}");
        assert!(!dir.join("learned.json").exists());
    }
    let mut screen = Screen::new("en", CHAT);
    screen.settings.learn = false;
    screen.begin();
    screen.write("good morning. good ");
    assert!(!screen.typing.has_learned());
}

#[test]
fn passwords_and_addresses_come_out_letter_by_letter() {
    for input in [0x81, 0x21, 0x11, 0x0] {
        let mut screen = Screen::new("en", input);
        screen.write("teh.Wprld ");
        assert_eq!(screen.text, "teh.Wprld ", "{input:x}");
        assert!(screen.offered().is_empty());
    }
}

#[test]
fn correcting_can_be_turned_off() {
    let mut screen = Screen::new("en", CHAT);
    screen.settings.correct = false;
    screen.begin();
    screen.write("teh wprld ");
    assert_eq!(screen.text, "Teh wprld ");
}

#[test]
fn without_a_list_the_keys_still_type() {
    let mut screen = Screen::new("en", CHAT);
    screen.settings.languages = vec!["de".into()];
    screen.begin();
    assert_eq!(screen.typing.needs(), Some(List::Words(Language::German)));
    screen.write("teh Wprld. ");
    assert_eq!(screen.text, "Teh Wprld. ");
}

#[test]
fn a_damaged_file_only_costs_what_was_learned() {
    let dir = folder();
    std::fs::write(dir.join("learned.json"), "{\"words\": 3").unwrap();
    let mut screen = Screen::at(&dir, "en", CHAT, 0);
    assert_eq!(screen.write("good morning ").text, "Good morning ");
}

#[test]
fn the_phones_languages_are_the_first_ones() {
    let strings = |codes: &[&str]| codes.iter().map(|&c| c.to_owned()).collect::<Vec<_>>();
    let mut settings = KeyboardSettings::default();
    settings.speak(&strings(&["fr-FR", "de-AT", "en-GB", "de-DE"]));
    assert_eq!(settings.languages, ["de", "en"]);
    settings.speak(&strings(&["en-US"]));
    assert_eq!(settings.languages, ["de", "en"], "nobody asks again");
    assert_eq!(settings.current(), Language::German);

    let mut settings = KeyboardSettings::default();
    settings.speak(&strings(&["ja-JP"]));
    assert_eq!(settings.current(), Language::English);
}

#[test]
fn the_globe_offers_each_language_and_both() {
    let shown = |s: &KeyboardSettings| {
        let choices = s.choices().into_iter();
        let line = |c: Choice| format!("{}{} {}", if c.chosen { "*" } else { "" }, c.name, c.keys);
        choices.map(line).collect::<Vec<_>>()
    };
    let mut settings = KeyboardSettings {
        languages: vec!["en".into(), "de".into()],
        ..Default::default()
    };
    assert_eq!(
        shown(&settings),
        [
            "English QWERTY",
            "Deutsch QWERTZ",
            "*English · Deutsch QWERTY"
        ]
    );
    settings.choose("de");
    assert_eq!(settings.read(), [Language::German]);
    assert_eq!(
        shown(&settings),
        [
            "English QWERTY",
            "*Deutsch QWERTZ",
            "Deutsch · English QWERTZ"
        ]
    );
    settings.choose("");
    assert_eq!(
        settings.read(),
        [Language::German, Language::English],
        "the keys stay"
    );
}

#[test]
fn the_globe_also_says_what_is_spoken() {
    let strings = |codes: &[&str]| codes.iter().map(|&c| c.to_owned()).collect::<Vec<_>>();
    let mut settings = KeyboardSettings {
        languages: strings(&["en", "de"]),
        ..Default::default()
    };
    assert_eq!(settings.spoken(&strings(&["de", "fr"])), ["de", "fr", "en"]);
    settings.choose("de");
    assert_eq!(settings.spoken(&strings(&["de", "fr"])), ["de"]);
    settings.languages = strings(&["en"]);
    let any: [String; 0] = [];
    assert_eq!(
        settings.spoken(&strings(&["es"])),
        any,
        "nobody chose English for speaking"
    );
}

#[test]
fn hearing_about_what_was_just_typed_changes_nothing() {
    let mut screen = Screen::new("en", CHAT);
    screen.write("say wprld ");
    let now = screen.typing.moved(&screen.text, "", "", true);
    assert!(now.edits.is_empty());
    screen.write("<");
    assert_eq!(screen.text, "Say wprld", "it can still be undone");
}

#[test]
fn deleting_a_space_goes_back_into_the_word() {
    let mut screen = Screen::new("en", CHAT);
    screen.write("say hello <");
    assert_eq!((screen.text.as_str(), screen.word), ("Say hello", None));
    let now = screen.typing.moved(&screen.text, "", "", true);
    screen.take(now);
    assert_eq!(screen.word, Some(4));
}

#[test]
fn two_languages_can_be_mixed() {
    let mut screen = Screen::new("de en", CHAT);
    screen.write("das haus ist nciht fuer dich. sorry, i dont know what teh problem is. ");
    assert_eq!(
        screen.text,
        "Das Haus ist nicht für dich. Sorry, I don't know what the problem is. "
    );
    screen.write("ich habe das restaurant vergessn. ");
    assert!(
        screen.text.ends_with("Ich habe das Restaurant vergessen. "),
        "{}",
        screen.text
    );
}

#[test]
fn the_language_on_the_keys_is_the_only_one_if_wanted() {
    let mut screen = Screen::new("de en", CHAT);
    screen.settings.together = false;
    screen.begin();
    screen.write("das haus ist wihtout ");
    assert!(!screen.text.ends_with("without "), "{}", screen.text);
    screen.settings.together = true;
    screen.begin();
    screen.read();
    screen.write("what is this wihtout ");
    assert!(screen.text.ends_with("without "), "{}", screen.text);
}

#[test]
fn the_space_bar_names_the_languages() {
    let name = |together| {
        let settings = KeyboardSettings {
            languages: vec!["de".into(), "en".into()],
            language: Some("en".into()),
            together,
            ..Default::default()
        };
        let keys = keys(Field::from_android(CHAT, 0), Page::Letters, &settings);
        let mut all = keys.rows.into_iter().flatten();
        all.find(|k| k.does == Does::Space).unwrap().text
    };
    assert_eq!(name(true), "English · Deutsch");
    assert_eq!(name(false), "English");
}

#[test]
fn own_shortcuts_become_what_they_stand_for() {
    let mut screen = Screen::new("de", CHAT);
    let long = format!(
        "mit freundlichen Grüßen\nJoni {}",
        "und so weiter ".repeat(9)
    );
    screen.settings.shortcuts = vec![
        Shortcut {
            from: "mfg".into(),
            to: long.clone(),
        },
        Shortcut::default(),
    ];
    screen.begin();
    screen.write("mfg");
    let capital = long.replacen('m', "M", 1);
    assert_eq!(screen.bar()[1], (capital.clone(), Kind::Shortcut));
    screen.write(" ");
    assert_eq!(screen.text, format!("{capital} "));
    screen.write("<");
    assert_eq!(screen.text, "Mfg", "delete brings it back");
    screen.write(" also mfg.");
    assert_eq!(screen.text, format!("Mfg also {long}."));
    screen.write(" ");
    assert!(!screen.typing.has_learned() || screen.typing.suggestions().words.is_empty());
}

#[test]
fn a_long_shortcut_can_be_undone_though_the_field_tells_only_its_end() {
    let mut screen = Screen::new("en", CHAT);
    let to = "All the best from me and everyone else who lives in this house, really";
    screen.settings.shortcuts = vec![Shortcut {
        from: "atb".into(),
        to: to.into(),
    }];
    screen.begin();
    screen.write("hello. atb ");
    let end: String = screen.text.chars().skip(screen.text.len() - 64).collect();
    let now = screen.typing.press(Press::Delete, Some(&end), 1);
    screen.take(now);
    assert_eq!(screen.text, "Hello. Atb");
}

#[test]
fn an_unwanted_word_is_never_offered_again() {
    let mut screen = Screen::new("en", CHAT);
    screen.write("see you tomorr");
    assert!(screen.offered().contains(&"tomorrow".to_owned()));
    screen.typing.never_suggest("tomorrow");
    assert!(!screen.offered().contains(&"tomorrow".to_owned()));
    screen.write(" ");
    assert!(!screen.text.contains("tomorrow"), "{}", screen.text);
}

#[test]
fn a_word_picked_in_the_middle_brings_no_second_space() {
    for (after, wanted) in [
        (" again", "Say world"),
        (", ok", "Say world"),
        ("", "Say world "),
    ] {
        let mut screen = Screen::new("en", CHAT);
        screen.text = "Say wprld".into();
        let now = screen.typing.moved(&screen.text, "", after, true);
        screen.take(now);
        screen.pick("world");
        assert_eq!(screen.text, wanted, "before {after:?}");
    }
}

#[test]
fn whole_words_are_counted_backwards() {
    let after = |text: &str| {
        let text16: Vec<u16> = text.encode_utf16().collect();
        let left = |n: usize| String::from_utf16(&text16[..text16.len() - n]).unwrap();
        words_back(text).into_iter().map(left).collect::<Vec<_>>()
    };
    assert_eq!(after("I don't know"), ["I don't ", "I ", ""]);
    assert_eq!(after("so, ok?! "), ["so, ok", "so, ", "so", ""]);
    assert_eq!(after("great 👍🏽"), ["great ", ""]);
    assert!(after("").is_empty());
}

/// `cargo test --release -p yappr-phone --test typing -- --ignored --nocapture`
#[test]
#[ignore = "measures"]
fn how_long_two_languages_take() {
    let mut screen = Screen::new("de en", CHAT);
    for word in [
        "t",
        "sch",
        "becuase",
        "unverstaendlihc",
        "internationalisatoin",
    ] {
        let mut slowest = std::time::Duration::ZERO;
        for letter in word.chars() {
            screen.write(&letter.to_string());
            let start = std::time::Instant::now();
            screen.typing.suggestions();
            slowest = slowest.max(start.elapsed());
        }
        let start = std::time::Instant::now();
        screen.write(" ");
        println!("{word}: {slowest:?}, space {:?}", start.elapsed());
        let start = std::time::Instant::now();
        screen.glide("unterstützung");
        println!("  gliding {:?}", start.elapsed());
    }
}

#[test]
fn an_emoji_is_offered_for_a_word_and_takes_its_place() {
    let pizza = ("🍕".to_owned(), Kind::Emoji);
    let mut screen = Screen::new("de en", CHAT);
    screen.write("heute pizza");
    assert_eq!(screen.bar().last(), Some(&pizza));
    screen.pick("🍕");
    assert_eq!(screen.text, "Heute 🍕 ");
    screen.write("pizza ");
    assert_eq!(
        screen.bar().last(),
        Some(&pizza),
        "it can come after it, too"
    );
    screen.pick("🍕");
    assert!(screen.text.ends_with("izza 🍕 "), "{}", screen.text);
    assert_ne!(screen.bar().last(), Some(&pizza), "once is enough");
    screen.write("pizza. ");
    assert_ne!(screen.bar().last(), Some(&pizza), "that sentence is over");

    screen.settings.emoji = false;
    screen.begin();
    screen.write("pizza");
    assert_ne!(screen.bar().last(), Some(&pizza));
}

#[test]
fn the_screens_dont_undo_what_was_changed_on_the_keyboard() {
    let on_the_keyboard = KeyboardSettings {
        languages: vec!["de".into(), "en".into()],
        language: Some("en".into()),
        together: false,
        one_handed: true,
        hand: Hand::Left,
        ..Default::default()
    };
    let mut from_the_screen = KeyboardSettings {
        languages: vec!["de".into(), "en".into()],
        size: Size::Large,
        ..Default::default()
    };
    from_the_screen.keep_from(&on_the_keyboard);
    assert_eq!(from_the_screen.current(), Language::English);
    assert!(!from_the_screen.together);
    assert!(from_the_screen.one_handed && from_the_screen.hand == Hand::Left);
    assert_eq!(from_the_screen.size, Size::Large);
}

#[test]
fn settings_from_before_are_still_read() {
    let old =
        r#"{"languages":["de"],"language":null,"correct":false,"learn":true,"number_row":true}"#;
    let settings: KeyboardSettings = serde_json::from_str(old).unwrap();
    assert!(!settings.correct && settings.number_row);
    assert!(settings.together && settings.emoji && !settings.one_handed);
}

#[test]
fn only_pinned_texts_are_written_down() {
    let dir = folder();
    let mut screen = Screen::at(&dir, "en", CHAT, 0);
    screen.settings.clipboard = true;
    screen.begin();
    assert!(screen.typing.copied("a secret", 0));
    screen.typing.save();
    assert!(!dir.join("pinned.json").exists());
    screen.typing.pin_clip("my address", true, 0);
    let file = std::fs::read_to_string(dir.join("pinned.json")).unwrap();
    assert_eq!(file, r#"["my address"]"#);

    let again = Typing::open(&dir);
    assert_eq!(again.clips(0).len(), 1);
    screen.settings.clipboard = false;
    screen.begin();
    assert_eq!(screen.typing.clips(0).len(), 1, "the secret is forgotten");
}

/// Someone speaks, and then taps into the text.
fn spoken(language: &str, text: &str, tapped: &str) -> Screen {
    let mut screen = Screen::new(language, CHAT);
    let now = screen.typing.insert(text);
    screen.take(now);
    let (before, after) = tapped.split_once('|').unwrap();
    assert_eq!(format!("{before}{after}"), screen.text);
    screen.text = before.into();
    screen.after = after.into();
    let now = screen.typing.moved(before, "", after, true);
    screen.take(now);
    screen
}

#[test]
fn a_word_that_was_heard_wrong_can_be_swapped_for_one_that_sounds_alike() {
    for (language, tapped, word, wanted) in [
        (
            "en",
            "I left it over th|eir.",
            "there",
            "I left it over there.",
        ),
        ("en", "Is that you're| car?", "your", "Is that your car?"),
        (
            "de",
            "Ich glaube, da|s er kommt.",
            "dass",
            "Ich glaube, dass er kommt.",
        ),
        (
            "de en",
            "Er ist s|eid gestern da.",
            "seit",
            "Er ist seit gestern da.",
        ),
        ("de", "Das ess|en ist gut.", "Essen", "Das Essen ist gut."),
    ] {
        let mut screen = spoken(language, &tapped.replace('|', ""), tapped);
        let bar = screen.bar();
        assert_eq!(bar[0].1, Kind::Typed);
        screen.pick(word);
        assert_eq!(screen.text.clone() + &screen.after, wanted);
        assert!(screen.text.ends_with(word), "the cursor is behind it");
    }
}

#[test]
fn a_selected_word_can_be_swapped_too() {
    let mut screen = Screen::new("en", CHAT);
    let now = screen.typing.insert("I left it over their.");
    screen.take(now);
    let now = screen.typing.moved("I left it over ", "their", ".", false);
    assert!(now.edits.is_empty());
    assert!(screen.offered().contains(&"there".to_owned()));
    let now = screen.typing.pick("there", Some("I left it over "));
    let there = Edit::Commit {
        text: "there".into(),
    };
    assert_eq!(now.edits, [there], "it takes the place of what is selected");
}

#[test]
fn added_words_come_first_among_those_that_sound_alike() {
    let mut screen = Screen::new("en", CHAT);
    screen
        .typing
        .set_taught(vec!["Yappr".into(), "Sanity Ventures".into()]);
    let now = screen.typing.insert("I use yapper every day");
    screen.take(now);
    screen.typing.moved("I use yap", "", "per every day", true);
    assert_eq!(screen.offered()[1], "Yappr");
    // They're right when typed, too.
    screen.begin();
    assert_eq!(screen.write("i like Yappr ").text, "I like Yappr ");
}

#[test]
fn only_spoken_words_are_taken_for_heard_wrong() {
    let screen = Screen::new("en", CHAT);
    screen.typing.insert("Something else.");
    let now = screen.typing.moved("I left it over th", "", "eir.", true);
    assert!(now.edits.is_empty());
    assert!(screen.offered().is_empty());
    // Nor in a password.
    let screen = Screen::new("en", 0x81);
    screen.typing.insert("their");
    screen.typing.moved("th", "", "eir", true);
    assert!(screen.offered().is_empty());
}

#[test]
fn typing_on_forgets_the_word_around_the_cursor() {
    let mut screen = spoken("en", "over their", "over th|eir");
    screen.write("x");
    assert_eq!(screen.text.clone() + &screen.after, "over thxeir");
    assert!(!screen.offered().contains(&"there".to_owned()));
    let mut screen = spoken("en", "over their", "over th|eir");
    // The field says that the cursor is elsewhere by now.
    screen.text = "over the ".into();
    let now = screen.typing.pick("there", Some(&screen.text));
    assert!(now.edits.is_empty());
}

#[test]
fn an_added_word_is_offered_though_it_was_unwanted_before() {
    let mut screen = Screen::new("en", CHAT);
    screen.typing.never_suggest("Hyprland");
    screen.typing.set_taught(vec!["Hyprland".into()]);
    screen.write("hyprl");
    assert!(!screen.offered().contains(&"Hyprland".to_owned()));
    screen.typing.allow("Hyprland");
    screen.write("a");
    assert!(screen.offered().contains(&"Hyprland".to_owned()));
}

#[test]
fn words_that_are_read_late_still_count_for_what_was_typed() {
    let dir = folder();
    let typing = Typing::open(&dir);
    let settings = KeyboardSettings {
        languages: vec!["de".into(), "en".into()],
        ..Default::default()
    };
    typing.begin(Field::from_android(CHAT, 0), &settings, "");
    let now = typing.press(Press::Type("h".into(), None), Some(""), 0);
    let mut lists = 0;
    while let Some(list) = typing.needs() {
        let file = format!("{}/words/{}", env!("CARGO_MANIFEST_DIR"), list.file());
        typing.read(list, &std::fs::read_to_string(file).unwrap());
        typing.set_taught(vec!["Hyprland".into()]);
        let found = typing.suggestions();
        assert_eq!(found.number, now.number, "after {}", list.file());
        assert!(found.words.len() > 1);
        lists += 1;
    }
    assert_eq!(lists, 4);
}
