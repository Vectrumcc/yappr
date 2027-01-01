//! Types sentences like someone in a hurry and counts what the keyboard makes of
//! them. This is for comparing one version with another:
//!
//! ```bash
//! scripts/words.py --sentences /tmp/sentences
//! cargo run --release -p yappr-phone --example how_well -- /tmp/sentences
//! ```
//!
//! The folder has `test.de.txt` and the like with a sentence per line, none of
//! which the word lists were made from, and `words.de.txt` with how likely each
//! word is, to tell whose it is. After the folder may come `tune` for other
//! sentences, how many chats, and how much the fingers shake.
//!
//! `LANGUAGES=fr,en` measures someone who writes these, `de,en` without it. It may
//! be one or more than two as well. `SHOW=1` prints each word that came out wrong,
//! `FAST=1` leaves out what is above the keys, and `GLIDE=1` glides the words.
//! `WORDS=folder` takes other lists than those in `words`.

use std::{
    collections::{HashMap, HashSet},
    ops::AddAssign,
    path::Path,
    time::{Duration, Instant},
};
use yappr_phone::typing::{
    Edit, KeyboardSettings, Kind, List, Now, Press, Shift, Typing,
    field::Field,
    layout::{Language, Places, Point, plain},
};

const CHAT: u32 = 0x4041;
/// As much of the text as the keyboard gets to see, see `AROUND` in
/// `YapprKeyboardService.kt`.
const AROUND: usize = 256;
const THREADS: usize = 4;

/// Small and always the same.
struct Random(u64);

impl Random {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }

    fn under(&mut self, count: usize) -> usize {
        ((self.next() * count as f32) as usize).min(count - 1)
    }

    fn often(&mut self, chance: f32) -> bool {
        self.next() < chance
    }

    /// Around 0, mostly between -1 and 1.
    fn around(&mut self) -> f32 {
        (0..12).map(|_| self.next()).sum::<f32>() - 6.
    }
}

#[derive(Debug, Clone, Default)]
struct Count {
    words: usize,
    /// Came out of the fingers wrong, and how many of these were put right.
    slips: usize,
    fixed: usize,
    /// Came out right, and was made wrong.
    spoiled: usize,
    capitals: usize,
    offered: usize,
    foreign: usize,
    letters: usize,
    /// Letters until the word was above the keys.
    needed: usize,
    next: usize,
    next_known: usize,
    /// Words from the other language that were changed.
    borrowed: usize,
    lost: usize,
    /// The same for names and slang that no list has, though typed just so.
    own: usize,
    own_lost: usize,
    looked: usize,
    took: Duration,
    longest: Duration,
}

impl AddAssign for Count {
    fn add_assign(&mut self, o: Self) {
        self.words += o.words;
        self.slips += o.slips;
        self.fixed += o.fixed;
        self.spoiled += o.spoiled;
        self.capitals += o.capitals;
        self.offered += o.offered;
        self.foreign += o.foreign;
        self.letters += o.letters;
        self.needed += o.needed;
        self.next += o.next;
        self.next_known += o.next_known;
        self.borrowed += o.borrowed;
        self.lost += o.lost;
        self.own += o.own;
        self.own_lost += o.own_lost;
        self.looked += o.looked;
        self.took += o.took;
        self.longest = self.longest.max(o.longest);
    }
}

fn percent(part: usize, of: usize) -> f32 {
    100. * part as f32 / of.max(1) as f32
}

impl Count {
    fn print(&self, name: &str) {
        let right = self.words - self.slips;
        println!(
            "{name:<16} {:>6} words | wrong {:>5.2}% | fixed {:>5.1}% | spoiled {:>5.2}% | capitals {:>5.2}% | foreign {:>5.2}% | letters {:>5.1}% | next {:>5.1}% | borrowed lost {:>5.1}% | own lost {:>5.1}% | {:>4.0} µs, {:>5.1} ms",
            self.words,
            percent(self.slips - self.fixed + self.spoiled, self.words),
            percent(self.fixed, self.slips),
            percent(self.spoiled, right),
            percent(self.capitals, self.words),
            percent(self.foreign, self.offered),
            percent(self.needed, self.letters),
            percent(self.next_known, self.next),
            percent(self.lost, self.borrowed),
            percent(self.own_lost, self.own),
            self.took.as_secs_f32() * 1e6 / self.looked.max(1) as f32,
            self.longest.as_secs_f32() * 1e3,
        );
    }
}

/// What Spanish puts before a sentence.
const OPENING: [char; 2] = ['¿', '¡'];

/// Names and slang that aren't in the lists.
const OWN: &[&str] = &[
    "Klarna",
    "Zeynep",
    "Hyprlock",
    "Ghostty",
    "bruh",
    "Malte",
    "Obsidian",
    "Wolt",
    "Enpal",
    "Flink",
    "Hyprland",
    "Yappr",
    "digga",
    "Mireya",
    "Kubi",
    "yeet",
    "Tjark",
    "Finja",
    "Omarchy",
    "lowkey",
    "Elif",
    "Zoey",
    "Bubatz",
    "Smombie",
    "Vercel",
    "Figma",
    "Dönerladen",
    "Kiezkneipe",
    "rizz",
    "Supabase",
    "Tauri",
];

#[derive(Clone, Copy, PartialEq)]
enum From {
    Sentence,
    Other,
    Own,
}

struct Sentences {
    language: Language,
    all: Vec<String>,
    chances: HashMap<String, f32>,
    /// Words that only belong to the others.
    foreign: HashSet<String>,
    borrows: &'static [&'static str],
}

struct Screen<'a> {
    typing: &'a Typing,
    places: Places,
    /// Without umlauts on the keys.
    plain: bool,
    /// How much the fingers miss, where 1 is someone in a hurry.
    shaking: f32,
    text: String,
    word: Option<usize>,
    shift: Shift,
    time: u64,
}

impl Screen<'_> {
    fn before(&self) -> String {
        let count = self.text.chars().count();
        self.text
            .chars()
            .skip(count.saturating_sub(AROUND))
            .collect()
    }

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
                Edit::Delete { count, .. } => (0..count).for_each(|_| {
                    self.text.pop();
                }),
                Edit::Backspace => {
                    self.text.pop();
                }
                Edit::Finish | Edit::Resume { .. } => {}
            }
        }
        self.shift = now.shift;
    }

    fn press(&mut self, press: Press) {
        self.time += 1000;
        let now = self.typing.press(press, Some(&self.before()), self.time);
        self.take(now);
    }

    fn letter(&mut self, letter: char, touch: Option<Point>) {
        if letter.is_uppercase() && self.shift == Shift::Off {
            self.press(Press::Shift);
        }
        self.press(Press::Type(letter.to_lowercase().collect(), touch));
    }

    /// Where a finger lands that wants this letter, and the letter that is there.
    fn aim(&self, letter: char, random: &mut Random) -> (char, Option<Point>) {
        let small = letter.to_lowercase().next().unwrap_or(letter);
        let Some((x, y)) = self.places.of(small) else {
            return (letter, None);
        };
        let at = (
            x + random.around() * 0.27 * self.shaking,
            y + random.around() * 0.2 * self.shaking,
        );
        let away = |p: Point| (p.0 - at.0).powi(2) + (p.1 - at.1).powi(2);
        let hit = self
            .places
            .iter()
            .filter(|(c, _)| !self.plain || plain(*c) == *c)
            .min_by(|a, b| away(a.1).total_cmp(&away(b.1)));
        let hit = hit.map_or(small, |(c, _)| c);
        let hit = if letter.is_uppercase() {
            hit.to_uppercase().next().unwrap_or(hit)
        } else {
            hit
        };
        (hit, Some(at))
    }

    /// Typed with care, though not in the middle of the keys.
    fn just_so(&self, word: &str, random: &mut Random) -> Vec<(char, Option<Point>)> {
        let letters = word.chars().map(|letter| {
            let mut tries = (0..50).map(|_| self.aim(letter, random));
            let hit = tries.find(|(hit, _)| *hit == letter);
            hit.unwrap_or((letter, self.places.of(letter)))
        });
        letters.collect()
    }

    /// What the fingers make of a word. Whoever isn't lazy holds the keys for what
    /// their language has no keys for.
    fn fingers(
        &self,
        language: Language,
        word: &str,
        random: &mut Random,
    ) -> Vec<(char, Option<Point>)> {
        let mut letters: Vec<char> = Vec::new();
        let lazy = random.often(0.5);
        let holds = matches!(language, Language::French | Language::Spanish);
        let key = |letter: char| {
            let small = letter.to_lowercase().next().unwrap_or(letter);
            self.places.iter().any(|(c, _)| c == small)
        };
        let mut held = Vec::new();
        for letter in word.chars() {
            match letter {
                letter if holds && letter.is_alphabetic() && !key(letter) => {
                    let small = letter.to_lowercase().next().unwrap_or(letter);
                    if !lazy {
                        held.push(letter);
                        letters.push(letter);
                    } else if small == 'œ' {
                        letters.extend(['o', 'e']);
                    } else {
                        letters.push(plain(small));
                    }
                }
                '\'' if lazy => {}
                'ß' if lazy || self.plain => letters.extend(['s', 's']),
                letter if self.plain => {
                    let small = letter.to_lowercase().next().unwrap_or(letter);
                    let there = plain(small);
                    letters.push(if letter.is_uppercase() {
                        there.to_uppercase().next().unwrap_or(there)
                    } else {
                        there
                    });
                }
                letter => letters.push(letter),
            }
        }
        if letters.len() > 2 {
            for at in (1..letters.len()).rev() {
                match random.next() {
                    ..0.008 => {
                        letters.remove(at);
                    }
                    ..0.018 if at + 1 < letters.len() => letters.swap(at, at + 1),
                    ..0.023 => letters.insert(at, letters[at]),
                    _ => {}
                }
            }
        }
        let aimed = letters.into_iter().map(|letter| {
            let (hit, at) = self.aim(letter, random);
            // Whoever waits for the letters above a key is on the right one.
            if held.contains(&letter) {
                (letter, None)
            } else {
                (hit, at)
            }
        });
        aimed.collect()
    }

    /// Where a finger goes that glides from letter to letter. It shakes and cuts
    /// the corners.
    fn path(&self, word: &str, random: &mut Random) -> Vec<Point> {
        let letters = word.to_lowercase();
        let letters = letters.chars().filter(|c| c.is_alphabetic());
        let mut corners: Vec<Point> = Vec::new();
        for (x, y) in letters.filter_map(|c| self.places.of(c)) {
            corners.push((
                x + random.around() * 0.17 * self.shaking,
                y + random.around() * 0.12 * self.shaking,
            ));
        }
        let mut line = Vec::new();
        for pair in corners.windows(2) {
            let ((x, y), (to_x, to_y)) = (pair[0], pair[1]);
            line.extend((0..8).map(|step| {
                let part = step as f32 / 8.;
                (x + (to_x - x) * part, y + (to_y - y) * part)
            }));
        }
        line.extend(corners.last());
        let around = |at: usize| {
            let some = &line[at.saturating_sub(1)..(at + 2).min(line.len())];
            let count = some.len() as f32;
            let sum = some.iter().fold((0., 0.), |s, p| (s.0 + p.0, s.1 + p.1));
            (sum.0 / count, sum.1 / count)
        };
        (0..line.len()).map(around).collect()
    }

    /// The same sentence without lifting the finger in a word. What stands before
    /// an apostrophe is tapped. `slips` are all words, `fixed` those that came out
    /// right, and `next_known` those that were offered at least.
    fn glide(&mut self, sentence: &str, random: &mut Random) -> Count {
        let mut count = Count::default();
        for written in sentence.split_whitespace() {
            let word = written.trim_matches(['.', ',', '!', '?', '¿', '¡']);
            if !word.chars().all(|c| c.is_alphabetic() || c == '\'') {
                continue;
            }
            let (short, rest) = Language::French.shortened(word);
            if rest.chars().count() < 2 {
                continue;
            }
            if !short.is_empty() {
                self.press(Press::Space);
                short.chars().for_each(|c| self.letter(c, None));
            }
            let path = self.path(rest, random);
            let start = Instant::now();
            let now = self.typing.glide(&path, Some(&self.before()));
            let took = start.elapsed();
            self.take(now);
            let became = self.text[self.word.unwrap_or(self.text.len())..].to_lowercase();
            count.looked += 1;
            count.took += took;
            count.longest = count.longest.max(took);
            count.words += 1;
            count.slips += 1;
            count.next += 1;
            count.fixed += usize::from(became == rest.to_lowercase());
            let mut offered = self.typing.suggestions().words.into_iter();
            count.next_known +=
                usize::from(offered.any(|w| w.text.to_lowercase() == rest.to_lowercase()));
            if became != rest.to_lowercase() {
                // Whoever sees it picks another one.
                self.typing
                    .press(Press::Delete, Some(&self.before()), self.time);
                self.text
                    .truncate(self.word.take().unwrap_or(self.text.len()));
                self.typing.pick(rest, Some(&self.before()));
                self.text.push_str(rest);
                self.text.push(' ');
            }
        }
        self.press(Press::Space);
        count
    }

    fn write(
        &mut self,
        is: &Sentences,
        sentence: &str,
        other: &Sentences,
        random: &mut Random,
    ) -> Count {
        let sentence = sentence.replace(['\u{a0}', '\u{202f}'], " ");
        let mut count = Count::default();
        // To see what goes wrong, and not only how often.
        let show = std::env::var_os("SHOW").is_some();
        let fast = std::env::var_os("FAST").is_some();
        let careful = random.often(0.4);
        let borrows = random.often(0.12);
        let mut words: Vec<(String, From)> = Vec::new();
        for word in sentence.split(' ') {
            words.push((word.to_owned(), From::Sentence));
        }
        if borrows && words.len() > 3 {
            let word = other.borrows[random.under(other.borrows.len())];
            words.insert(
                2 + random.under(words.len() - 2),
                (word.to_owned(), From::Other),
            );
        } else if random.often(0.12) && words.len() > 2 {
            let word = OWN[random.under(OWN.len())];
            let at = 1 + random.under(words.len() - 1);
            words.insert(at, (word.to_owned(), From::Own));
        }
        let start = self.text.len();
        let mut done: Vec<(String, String, From)> = Vec::new();
        for (number, (written, from)) in words.iter().enumerate() {
            let bare = written.trim_start_matches(OPENING);
            let before = &written[..written.len() - bare.len()];
            let word = bare.trim_end_matches(['.', ',', '!', '?']);
            let after = &bare[word.len()..];
            if word.is_empty() && !after.is_empty() && *from == From::Sentence {
                // French has a space before them.
                self.press(Press::Type(after.chars().take(1).collect(), None));
                self.press(Press::Space);
            }
            if word.is_empty() || !word.chars().all(|c| c.is_alphabetic() || c == '\'') {
                continue;
            }
            // Many leave it out between friends.
            if !before.is_empty() && random.often(0.5) {
                self.press(Press::Type(before.chars().take(1).collect(), None));
            }
            if number > 0 && *from == From::Sentence && !fast {
                count.next += 1;
                let next = self.typing.suggestions().words;
                let known = next.iter().any(|w| w.text.eq_ignore_ascii_case(word));
                count.next_known += usize::from(known);
                count.foreigners(&next, &is.foreign);
            }
            let wanted = if careful || *from != From::Sentence {
                word.to_owned()
            } else {
                word.to_lowercase()
            };
            let fingers = if *from == From::Own {
                self.just_so(&wanted, random)
            } else {
                self.fingers(is.language, &wanted, random)
            };
            let typed: String = fingers.iter().map(|f| f.0).collect();
            let length = word.chars().count();
            let mut needed = length;
            for (at, (letter, touch)) in fingers.into_iter().enumerate() {
                self.letter(letter, touch);
                if fast {
                    continue;
                }
                let start = Instant::now();
                let found = self.typing.suggestions().words;
                let took = start.elapsed();
                count.looked += 1;
                count.took += took;
                count.longest = count.longest.max(took);
                count.foreigners(&found, &is.foreign);
                // Behind an l' there is only the rest of the word.
                let rest = word.split_once('\'').map(|(_, rest)| rest.to_lowercase());
                let there = |w: &str| {
                    let small = w.to_lowercase();
                    small == word.to_lowercase() || Some(small) == rest
                };
                if needed == length && found.iter().any(|w| there(&w.text)) {
                    needed = (at + 1).min(length);
                }
            }
            match after.chars().next() {
                Some(stop) => {
                    self.press(Press::Type(stop.to_string(), None));
                    self.press(Press::Space);
                }
                None => self.press(Press::Space),
            }
            done.push((typed, word.to_owned(), *from));
            if *from == From::Sentence {
                count.letters += length;
                count.needed += needed;
            }
        }
        // The keyboard may change a word until the next one is over.
        let text = self.text[start..].to_owned();
        let all = text.split_whitespace();
        let all: Vec<&str> = all.filter(|w| w.contains(char::is_alphanumeric)).collect();
        assert_eq!(all.len(), done.len(), "{text}");
        for (number, ((typed, word, from), became)) in done.into_iter().zip(all).enumerate() {
            let became = became.trim_start_matches(OPENING);
            let became = became.trim_end_matches(['.', ',', '!', '?']);
            let right = became.to_lowercase() == word.to_lowercase();
            if show && !right {
                let kind = match from {
                    From::Sentence => "",
                    From::Other => "other",
                    From::Own => "own",
                };
                println!("{typed}\t{became}\t{word}\t{kind}\t{number}\t{text}");
            }
            if from == From::Own {
                count.own += 1;
                count.own_lost += usize::from(!right);
                continue;
            }
            if from == From::Other {
                count.borrowed += 1;
                let lost = became.to_lowercase() != typed.to_lowercase() && !right;
                count.lost += usize::from(lost);
                continue;
            }
            count.words += 1;
            if typed.to_lowercase() == word.to_lowercase() {
                count.spoiled += usize::from(!right);
            } else {
                count.slips += 1;
                count.fixed += usize::from(right);
            }
            // At the beginning it comes by itself.
            let capital = |w: &str| w.starts_with(char::is_uppercase);
            count.capitals += usize::from(right && number > 0 && capital(became) != capital(&word));
        }
        count
    }
}

impl Count {
    fn foreigners(&mut self, found: &[yappr_phone::typing::Suggestion], other: &HashSet<String>) {
        for word in found {
            if matches!(word.kind, Kind::Word | Kind::Correction) {
                self.offered += 1;
                self.foreign += usize::from(other.contains(&word.text.to_lowercase()));
            }
        }
    }
}

fn read(folder: &Path, part: &str, language: Language) -> Sentences {
    let file = |name: &str| {
        let file = folder.join(format!("{name}.{}.txt", language.code()));
        std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()))
    };
    let words = file("words");
    let chances = words.lines().filter_map(|line| {
        let (word, chance) = line.split_once('\t')?;
        Some((word.to_owned(), chance.parse().ok()?))
    });
    Sentences {
        language,
        all: file(part).lines().map(str::to_owned).collect(),
        chances: chances.collect(),
        foreign: HashSet::new(),
        borrows: match language {
            Language::English => &[
                "meeting",
                "deadline",
                "feature",
                "call",
                "weekend",
                "nice",
                "random",
                "awkward",
                "anyway",
                "basically",
                "whatever",
                "literally",
                "workout",
                "feedback",
                "mindset",
            ],
            Language::German => &[
                "doch",
                "genau",
                "Feierabend",
                "Brötchen",
                "gemütlich",
                "Oma",
                "Opa",
                "Quatsch",
                "Zeitgeist",
                "Kindergarten",
                "Autobahn",
                "schnell",
                "Glühwein",
            ],
            Language::French => &[
                "bonjour",
                "merci",
                "voilà",
                "rendez",
                "croissant",
                "déjà",
                "apéro",
                "quand",
                "même",
                "chouette",
            ],
            Language::Spanish => &[
                "hola", "gracias", "mañana", "fiesta", "siesta", "amigo", "vamos", "bueno",
                "abuela", "cerveza",
            ],
        },
    }
}

/// Which words belong to each one's others alone.
fn tell_apart(all: &mut [Sentences]) {
    let foreign = |is: &Sentences| {
        let others = all.iter().filter(|o| o.language != is.language);
        let words = others.flat_map(|o| &o.chances);
        let only = words.filter(|(word, chance)| {
            let here = is.chances.get(*word).copied().unwrap_or(0.);
            **chance > 3e-7 && **chance > 30. * (here + 3e-8)
        });
        only.map(|(word, _)| word.clone()).collect()
    };
    let foreign: Vec<HashSet<String>> = all.iter().map(foreign).collect();
    for (one, foreign) in all.iter_mut().zip(foreign) {
        one.foreign = foreign;
    }
}

fn typing(all: &[Sentences], keys: Language) -> (Typing, KeyboardSettings) {
    let typing = Typing::open(&std::env::temp_dir().join("yappr-how-well-nothing"));
    let codes = all.iter().map(|s| s.language.code().to_owned());
    let settings = KeyboardSettings {
        languages: codes.collect(),
        language: Some(keys.code().to_owned()),
        learn: false,
        emoji: false,
        ..Default::default()
    };
    typing.begin(Field::from_android(CHAT, 0), &settings, "");
    let folder = std::env::var("WORDS");
    let folder = folder.unwrap_or(concat!(env!("CARGO_MANIFEST_DIR"), "/words").to_owned());
    while let Some(list) = typing.needs() {
        let file = format!("{folder}/{}", list.file());
        assert_eq!(List::from_file(&list.file()), Some(list));
        typing.read(list, &std::fs::read_to_string(file).unwrap());
    }
    (typing, settings)
}

/// Chats of a few messages each, in one language after the other. What comes back
/// is first by the kind of message, then by language.
fn chats(thread: usize, all: &[Sentences], chats: usize, shaking: f32) -> Vec<Count> {
    let mut counts = vec![Count::default(); KINDS.len() + all.len()];
    let mut random = Random(0x9e37_79b9_7f4a_7c15 ^ ((thread as u64 + 1) * 7919));
    let keys: Vec<_> = all.iter().map(|s| typing(all, s.language)).collect();
    for chat in 0..chats {
        let which = chat % all.len();
        let next = match all.len() {
            1 | 2 => 1,
            more => 1 + random.under(more - 1),
        };
        let another = (which + next) % all.len();
        // Every fourth has the other one's keys.
        let foreign_keys = random.often(0.25);
        let on = if foreign_keys { another } else { which };
        let (typing, settings) = &keys[on];
        let on = all[on].language;
        typing.goes_into(all[which].language.code());
        for message in 0..4 {
            let now = typing.begin(Field::from_android(CHAT, 0), settings, "");
            let mut screen = Screen {
                typing,
                places: Places::new(on),
                plain: on == Language::English,
                shaking,
                text: String::new(),
                word: None,
                shift: Shift::Off,
                time: 0,
            };
            screen.take(now);
            let mut say = |screen: &mut Screen, kind: usize, is: usize, other: usize| {
                let language = KINDS.len() + is;
                let (is, other) = (&all[is], &all[other]);
                let sentence = &is.all[random.under(is.all.len())];
                let count = if std::env::var_os("GLIDE").is_some() {
                    screen.glide(sentence, &mut random)
                } else {
                    screen.write(is, sentence, other, &mut random)
                };
                counts[language] += count.clone();
                counts[kind] += count;
            };
            // The third one has two in it.
            if message == 2 {
                say(&mut screen, 2, which, another);
                say(&mut screen, 2, another, which);
            } else {
                let first = message == 0;
                say(&mut screen, usize::from(!first), which, another);
            }
            if message == 3 {
                say(&mut screen, 3, which, another);
            }
            // It's sent, and the field is empty.
            typing.press(Press::Enter, Some(&screen.before()), screen.time + 1000);
            typing.moved("", "", "", true);
        }
    }
    counts
}

const KINDS: [&str; 4] = [
    "first messages",
    "later ones",
    "both languages",
    "longer ones",
];

fn main() {
    let mut args = std::env::args().skip(1);
    let folder = args.next().expect("which folder has the sentences?");
    let part = args.next().unwrap_or_else(|| "test".to_owned());
    let many = args.next().map_or(150, |c| c.parse().expect("a number"));
    let shaking = args.next().map_or(1., |s| s.parse().expect("a number"));
    let folder = Path::new(&folder);
    let codes = std::env::var("LANGUAGES").unwrap_or_else(|_| "de,en".to_owned());
    let known = |code| Language::from_code(code).unwrap_or_else(|| panic!("what is {code}?"));
    let languages = codes.split(',').map(known);
    let mut all: Vec<_> = languages.map(|l| read(folder, &part, l)).collect();
    tell_apart(&mut all);
    let mut counts = vec![Count::default(); KINDS.len() + all.len()];
    std::thread::scope(|scope| {
        let all = &all;
        let threads: Vec<_> = (0..THREADS)
            .map(|thread| scope.spawn(move || chats(thread, all, many, shaking)))
            .collect();
        for one in threads {
            for (count, one) in counts.iter_mut().zip(one.join().unwrap()) {
                *count += one;
            }
        }
    });
    let names = all.iter().map(|s| s.language.name());
    let mut sum = Count::default();
    for (at, (count, name)) in counts
        .into_iter()
        .zip(KINDS.into_iter().chain(names))
        .enumerate()
    {
        count.print(name);
        if at < KINDS.len() {
            sum += count;
        }
    }
    sum.print("all");
}
