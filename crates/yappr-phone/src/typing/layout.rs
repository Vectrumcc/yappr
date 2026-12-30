//! Which key is where. Kotlin only multiplies this with the size of the screen.

use super::field::Kind;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    English,
    German,
}

impl Language {
    pub const ALL: [Self; 2] = [Self::English, Self::German];

    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::German => "de",
        }
    }

    /// Also from something longer, such as `de-AT`.
    pub fn from_code(code: &str) -> Option<Self> {
        let base = code.split(['-', '_']).next().unwrap_or_default();
        Self::ALL.into_iter().find(|l| l.code() == base)
    }

    /// What it calls itself.
    pub fn name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::German => "Deutsch",
        }
    }

    /// What people call its keys: their first letters.
    pub fn keys(self) -> &'static str {
        match self {
            Self::English => "QWERTY",
            Self::German => "QWERTZ",
        }
    }

    fn rows(self) -> [&'static str; 3] {
        match self {
            Self::English => ["qwertyuiop", "asdfghjkl", "zxcvbnm"],
            Self::German => ["qwertzuiopü", "asdfghjklöä", "yxcvbnm"],
        }
    }

    /// What holding a letter offers, the likeliest first.
    fn hold(self, letter: char) -> &'static str {
        match (self, letter) {
            (Self::German, 's') => "ßśš",
            (Self::German, 'a') => "äàáâæãå",
            (Self::German, 'o') => "öòóôœõø",
            (Self::German, 'u') => "üùúû",
            (_, 'a') => "àáâäæãå",
            (_, 'c') => "çćč",
            (_, 'e') => "éèêëę€",
            (_, 'i') => "íìîïį",
            (_, 'l') => "ł",
            (_, 'n') => "ñń",
            (_, 'o') => "óòôöœõø",
            (_, 's') => "ßśš",
            (_, 'u') => "úùûü",
            (_, 'y') => "ýÿ",
            (_, 'z') => "žźż",
            _ => "",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Letters,
    Symbols,
    MoreSymbols,
}

impl Page {
    pub fn from_number(number: i32) -> Self {
        match number {
            1 => Self::Symbols,
            2 => Self::MoreSymbols,
            _ => Self::Letters,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Does {
    Type,
    Shift,
    Delete,
    Letters,
    Symbols,
    MoreSymbols,
    Globe,
    Space,
    Enter,
}

/// `x` and `width` are in columns, of which a [`Layout`] says how many fit.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Key {
    pub does: Does,
    /// What it types, or what is written on it.
    pub text: String,
    /// With shift. The same as `text` for anything but letters.
    pub upper: String,
    pub hold: Vec<String>,
    pub hold_upper: Vec<String>,
    pub x: f32,
    pub width: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Layout {
    pub columns: f32,
    pub rows: Vec<Vec<Key>>,
    /// The row the letters begin in. Places on the keys count from there.
    pub letters: Option<usize>,
}

/// One letter in capitals. There is a capital ß, but Rust and Java make SS of it.
pub fn upper(text: &str) -> String {
    if text == "ß" {
        "ẞ".to_owned()
    } else {
        text.to_uppercase()
    }
}

fn key(does: Does, text: &str, hold: &[&str], width: f32) -> Key {
    Key {
        does,
        text: text.to_owned(),
        upper: upper(text),
        hold: hold.iter().map(|&h| h.to_owned()).collect(),
        hold_upper: hold.iter().map(|h| upper(h)).collect(),
        x: 0.,
        width,
    }
}

fn typed(text: &str, hold: &[&str]) -> Key {
    key(Does::Type, text, hold, 1.)
}

/// Every sign a key of its own.
fn signs(row: &str) -> Vec<Key> {
    row.chars()
        .map(|c| {
            let hold: &[&str] = match c {
                '1' => &["¹", "½", "¼"],
                '2' => &["²"],
                '3' => &["³"],
                '0' => &["°", "∅"],
                '-' => &["–", "—", "·"],
                '€' => &["$", "£", "¥"],
                '$' => &["€", "£", "¥"],
                '"' => &["„", "“", "”", "«", "»"],
                '\'' => &["‚", "‘", "’", "‹", "›"],
                '%' => &["‰"],
                '=' => &["≠", "≈"],
                '+' => &["±"],
                '?' => &["¿"],
                '!' => &["¡"],
                _ => &[],
            };
            typed(&c.to_string(), hold)
        })
        .collect()
}

/// Puts the keys next to each other. A row that isn't full is in the middle.
fn placed(mut row: Vec<Key>, columns: f32) -> Vec<Key> {
    let mut x = (columns - row.iter().map(|k| k.width).sum::<f32>()) / 2.;
    for key in &mut row {
        key.x = x;
        x += key.width;
    }
    row
}

fn pad(kind: Kind) -> Layout {
    let phone = kind == Kind::Phone;
    let mut rows = vec![
        signs(if phone { "123" } else { "123-" }),
        signs(if phone { "456" } else { "456," }),
        signs(if phone { "789" } else { "789." }),
        signs(if phone { "*0#" } else { ":0/" }),
    ];
    if phone {
        rows[0].push(typed("+", &[]));
        rows[1].push(typed("-", &["(", ")", "/"]));
        rows[2].push(key(Does::Space, "", &[], 1.));
        // Pauses while dialling.
        rows[3][0].hold = vec![",".into(), ";".into()];
        rows[3][0].hold_upper = rows[3][0].hold.clone();
    }
    // Deleting and going on are on the right, as everywhere.
    rows[0].push(key(Does::Delete, "", &[], 1.));
    rows[3].push(key(Does::Enter, "", &[], 2.));
    rows[1].push(typed(if phone { "(" } else { "+" }, &[]));
    rows[2].push(typed(if phone { ")" } else { "%" }, &[]));
    Layout {
        columns: 5.,
        rows: rows.into_iter().map(|r| placed(r, 5.)).collect(),
        letters: None,
    }
}

fn pin() -> Layout {
    let mut rows = vec![signs("123"), signs("456"), signs("789"), signs("0")];
    rows.iter_mut().flatten().for_each(|k| {
        k.hold.clear();
        k.hold_upper.clear();
    });
    rows[3].insert(0, key(Does::Delete, "", &[], 1.));
    rows[3].push(key(Does::Enter, "", &[], 1.));
    Layout {
        columns: 3.,
        rows: rows.into_iter().map(|r| placed(r, 3.)).collect(),
        letters: None,
    }
}

/// `several` languages have a globe to choose from them. The space bar names
/// those whose words count, the one on the keys first.
pub fn layout(
    languages: &[Language],
    kind: Kind,
    page: Page,
    number_row: bool,
    several: bool,
) -> Layout {
    let language = languages.first().copied().unwrap_or(Language::English);
    match kind {
        Kind::Number | Kind::Phone => return pad(kind),
        Kind::Pin => return pin(),
        _ => {}
    }
    let mut rows = Vec::new();
    let mut letters = None;
    let columns;
    match page {
        Page::Letters => {
            let lines = language.rows();
            columns = lines[0].chars().count() as f32;
            // Passwords need digits all the time.
            let digits = number_row || kind == Kind::Password;
            if digits {
                let mut row = signs("1234567890");
                let width = columns / 10.;
                row.iter_mut().for_each(|k| k.width = width);
                rows.push(row);
            }
            letters = Some(rows.len());
            for (number, line) in lines.iter().enumerate() {
                let mut row: Vec<Key> = line
                    .chars()
                    .enumerate()
                    .map(|(at, letter)| {
                        let mut hold: Vec<String> =
                            language.hold(letter).chars().map(String::from).collect();
                        if number == 0 && !digits && at < 10 {
                            hold.insert(0, ((at + 1) % 10).to_string());
                        }
                        let hold: Vec<&str> = hold.iter().map(String::as_str).collect();
                        typed(&letter.to_string(), &hold)
                    })
                    .collect();
                if number == 2 {
                    let side = (columns - row.len() as f32) / 2.;
                    row.insert(0, key(Does::Shift, "", &[], side));
                    row.push(key(Does::Delete, "", &[], side));
                }
                rows.push(row);
            }
        }
        Page::Symbols => {
            columns = 10.;
            rows.push(signs("1234567890"));
            rows.push(signs(match language {
                Language::English => "@#$_&-+()/",
                Language::German => "@#€_&-+()/",
            }));
            let mut row = vec![key(Does::MoreSymbols, "=\\<", &[], 1.5)];
            row.extend(signs("*\"':;!?"));
            row.push(key(Does::Delete, "", &[], 1.5));
            rows.push(row);
        }
        Page::MoreSymbols => {
            columns = 10.;
            rows.push(signs("~`|•√π÷×§∆"));
            rows.push(signs("£¥$€^°={}\\"));
            let mut row = vec![key(Does::Symbols, "?123", &[], 1.5)];
            row.extend(signs("%©®™✓[]"));
            row.push(key(Does::Delete, "", &[], 1.5));
            rows.push(row);
        }
    }

    let mut last = vec![if page == Page::Letters {
        key(Does::Symbols, "?123", &[], 1.5)
    } else {
        key(Does::Letters, "ABC", &[], 1.5)
    }];
    if several && page == Page::Letters {
        last.push(key(Does::Globe, "", &[], 1.));
    }
    last.push(match kind {
        Kind::Email => typed("@", &[",", "-", "_"]),
        Kind::Web => typed("/", &[",", "-", ":", "?"]),
        _ => typed(",", &["'", "\"", "-", ";", ":"]),
    });
    let rest = columns - last.iter().map(|k| k.width).sum::<f32>() - 2.5;
    let names: Vec<&str> = languages.iter().map(|l| l.name()).collect();
    let name = if several {
        names.join(" · ")
    } else {
        String::new()
    };
    let mut space = key(Does::Space, &name, &[], rest);
    space.upper = name;
    last.push(space);
    last.push(match (kind, language) {
        (Kind::Email | Kind::Web, Language::German) => typed(".", &[".de", ".com", ".org", ".net"]),
        (Kind::Email | Kind::Web, _) => typed(".", &[".com", ".org", ".net"]),
        _ => typed(".", &["?", "!", "…", ":", "-", "/"]),
    });
    // These aren't words.
    let dot = last.len() - 1;
    last[dot].hold_upper = last[dot].hold.clone();
    last.push(key(Does::Enter, "", &[], 1.5));
    rows.push(last);
    Layout {
        columns,
        rows: rows.into_iter().map(|r| placed(r, columns)).collect(),
        letters,
    }
}

/// A place on the letters: columns from the left, rows from the top one.
pub type Point = (f32, f32);

/// How far two places are apart, in widths of a key. Rows are further apart
/// than columns.
pub fn distance(a: Point, b: Point) -> f32 {
    (a.0 - b.0).hypot((a.1 - b.1) * 1.4)
}

/// The middle of every letter.
#[derive(Debug, Clone)]
pub struct Places(Vec<(char, Point)>);

impl Places {
    pub fn new(language: Language) -> Self {
        let layout = layout(&[language], Kind::Text, Page::Letters, false, false);
        let rows = layout.rows.iter().enumerate().take(3);
        Self(
            rows.flat_map(|(y, row)| row.iter().map(move |key| (y, key)))
                .filter(|(_, key)| key.does == Does::Type)
                .filter_map(|(y, key)| {
                    let middle = (key.x + key.width / 2., y as f32 + 0.5);
                    Some((key.text.chars().next()?, middle))
                })
                .collect(),
        )
    }

    /// Letters that have no key are where one holds for them.
    pub fn of(&self, letter: char) -> Option<Point> {
        let find = |c| self.0.iter().find(|(l, _)| *l == c).map(|(_, p)| *p);
        find(letter).or_else(|| find(plain(letter)))
    }

    pub fn iter(&self) -> impl Iterator<Item = (char, Point)> + '_ {
        self.0.iter().copied()
    }
}

/// The letter without what is above or below it.
pub fn plain(letter: char) -> char {
    match letter {
        'ä' | 'à' | 'á' | 'â' | 'ã' | 'å' | 'æ' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'è' | 'é' | 'ê' | 'ë' | 'ę' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ł' => 'l',
        'ñ' | 'ń' => 'n',
        'ö' | 'ò' | 'ó' | 'ô' | 'õ' | 'ø' | 'œ' => 'o',
        'ß' | 'ś' | 'š' => 's',
        'ü' | 'ù' | 'ú' | 'û' => 'u',
        'ý' | 'ÿ' => 'y',
        'ž' | 'ź' | 'ż' => 'z',
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_fits_and_no_keys_overlap() {
        for language in Language::ALL {
            for kind in [
                Kind::Text,
                Kind::Email,
                Kind::Web,
                Kind::Password,
                Kind::Number,
                Kind::Phone,
                Kind::Pin,
            ] {
                for page in 0..3 {
                    for more in [false, true] {
                        let l = layout(&[language], kind, Page::from_number(page), more, more);
                        for row in &l.rows {
                            assert!(row[0].x > -0.01, "{kind:?} {page}");
                            let mut end = row[0].x;
                            for key in row {
                                assert!((key.x - end).abs() < 0.01);
                                assert!(key.width >= 0.99, "{key:?}");
                                end = key.x + key.width;
                            }
                            assert!(end < l.columns + 0.01, "{kind:?} {page}");
                        }
                        let all: Vec<_> = l.rows.iter().flatten().map(|k| k.does).collect();
                        assert!(all.contains(&Does::Delete) && all.contains(&Does::Enter));
                    }
                }
            }
        }
    }

    #[test]
    fn digits_are_on_the_letters_unless_they_have_a_row() {
        let hold = |number_row| {
            let l = layout(
                &[Language::German],
                Kind::Text,
                Page::Letters,
                number_row,
                false,
            );
            l.rows[l.letters.unwrap()][9].hold.first().cloned()
        };
        assert_eq!(hold(false).as_deref(), Some("0"));
        assert_ne!(hold(true).as_deref(), Some("0"));
    }

    #[test]
    fn a_capital_eszett_is_one_letter() {
        assert_eq!(upper("ß"), "ẞ");
        assert_eq!(upper("ä"), "Ä");
    }
}
