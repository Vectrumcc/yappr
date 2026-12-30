//! Which words often follow which, as `scripts/words.py` counted them.

use super::words::{Id, Words};
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
    sync::{Arc, Mutex, PoisonError},
};

/// What was written before a word.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Context {
    /// The word before that, if there is one in the same sentence.
    pub first: Option<String>,
    /// The last word in small letters, a full stop or a comma.
    pub last: String,
}

/// The words that often follow. Each has how common it would have to be to come
/// up as often after any other word.
#[derive(Debug, Clone, Default)]
pub struct Near {
    pub words: Arc<Words>,
    values: Arc<Vec<f32>>,
    /// How much rarer than usual all others are here.
    pub rest: f32,
}

impl Near {
    pub fn value(&self, word: &str) -> Option<f32> {
        let mut ids = self.words.spellings(word);
        let id = ids.find(|&id| self.words.text(id) == word)?;
        self.values.get(id.number()).copied()
    }

    /// Those that come most often.
    pub fn likeliest(&self, most: usize) -> Vec<(String, f32)> {
        let mut all: Vec<(Id, f32)> = self.words.ids().zip(self.values.iter().copied()).collect();
        all.retain(|(id, _)| self.words.may_suggest(*id));
        all.sort_by(|a, b| b.1.total_cmp(&a.1));
        let all = all.into_iter().take(most);
        all.map(|(id, value)| (self.words.text(id).to_owned(), value))
            .collect()
    }
}

/// A word and how common it is there, in one number: there are many of them.
#[derive(Debug, Clone, Copy)]
struct Follows(u32);

impl Follows {
    fn new(id: Id, common: u8) -> Self {
        Self((id.number() as u32) << 8 | u32::from(common))
    }

    fn common(self) -> f32 {
        (self.0 & 0xff) as f32
    }
}

fn key(before: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    before.hash(&mut hasher);
    hasher.finish()
}

#[derive(Debug, Default)]
pub struct Pairs {
    /// By what was written before, one word or two. Only a number is kept of it.
    before: HashMap<u64, (u8, Range<u32>)>,
    after: Vec<Follows>,
    /// What was asked for lately. It's the same until the word is over.
    last: Mutex<Vec<(Context, Near)>>,
}

/// So many answers are kept.
const KEPT: usize = 12;

impl Pairs {
    /// Lines that make no sense are left out, and so are words that aren't in the
    /// list.
    pub fn read(text: &str, words: &Words) -> Self {
        let mut all = Self::default();
        for line in text.lines() {
            let mut parts = line.split('\t');
            let (Some(before), Some(rest), Some(follow)) =
                (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let Ok(rest) = rest.parse() else {
                continue;
            };
            let start = all.after.len() as u32;
            let mut follow = follow.split(' ');
            while let (Some(word), Some(common)) = (follow.next(), follow.next()) {
                let id = words.spellings(word).find(|&id| words.text(id) == word);
                if let (Some(id), Ok(common)) = (id, common.parse()) {
                    all.after.push(Follows::new(id, common));
                }
            }
            let range = start..all.after.len() as u32;
            all.before.insert(key(before), (rest, range));
        }
        all.after.shrink_to_fit();
        all.before.shrink_to_fit();
        all
    }

    fn find(&self, before: &str) -> (f32, &[Follows]) {
        match self.before.get(&key(before)) {
            Some((rest, range)) => (
                f32::from(*rest),
                &self.after[range.start as usize..range.end as usize],
            ),
            None => (0., &[]),
        }
    }

    /// What follows. `words` is the list they were read with.
    pub fn near(&self, context: &Context, words: &Words) -> Near {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, near)) = last.iter().find(|(c, _)| c == context) {
            return near.clone();
        }
        let (rest, after) = self.find(&context.last);
        let two = context.first.as_ref();
        let (more_rest, more) = two.map_or((0., &[][..]), |first| {
            self.find(&format!("{first} {}", context.last))
        });
        let mut values: HashMap<u32, f32> = HashMap::new();
        values.extend(after.iter().map(|f| (f.0 >> 8, f.common() + rest)));
        let more = more.iter();
        values.extend(more.map(|f| (f.0 >> 8, f.common() + rest + more_rest)));
        let all = values.iter().filter_map(|(&number, &value)| {
            let id = words.numbered(number)?;
            Some((words.text(id), value, !words.may_suggest(id)))
        });
        let all: Vec<_> = all.collect();
        let by_word: HashMap<&str, f32> = all.iter().map(|(w, value, _)| (*w, *value)).collect();
        let near = Words::new(
            all.iter()
                .map(|&(w, value, never)| (w, value.min(255.) as u8, never)),
        );
        let near = Near {
            values: Arc::new(near.texts().map(|w| by_word[w]).collect()),
            words: Arc::new(near),
            rest: rest + more_rest,
        };
        if last.len() == KEPT {
            last.remove(0);
        }
        last.push((context.clone(), near.clone()));
        near
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(first: Option<&str>, last: &str) -> Context {
        Context {
            first: first.map(str::to_owned),
            last: last.into(),
        }
    }

    #[test]
    fn what_follows_is_found_and_nonsense_left_out() {
        let words = Words::read("habe\t180\nbin\t170\nich\t190\n");
        let text = "ich\t49\thabe 237 bin 230 wprld 200\nbroken\nalso\tx\thabe 3\n";
        let pairs = Pairs::read(text, &words);
        let near = pairs.near(&after(None, "ich"), &words);
        assert_eq!(near.words.texts().collect::<Vec<_>>(), ["bin", "habe"]);
        assert_eq!(near.value("habe"), Some(237. + 49.));
        assert_eq!(near.value("Habe"), None);
        for unknown in ["also", "du"] {
            let near = pairs.near(&after(None, unknown), &words);
            assert_eq!((near.words.texts().count(), near.rest), (0, 0.));
        }
    }

    #[test]
    fn two_words_say_more_than_one() {
        let words = Words::read("jetzt\t150\ndich\t160\nan\t190\n");
        let text = "ruf\t20\tan 220 dich 200\nich ruf\t10\tdich 250\n";
        let pairs = Pairs::read(text, &words);
        let near = pairs.near(&after(Some("ich"), "ruf"), &words);
        assert_eq!(near.value("dich"), Some(280.));
        assert_eq!(near.value("an"), Some(240.), "as after the last one alone");
        let near = pairs.near(&after(Some("du"), "ruf"), &words);
        assert_eq!(near.value("dich"), Some(220.));
    }
}
