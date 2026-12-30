//! A list of words that can be searched letter by letter.

use super::{layout::Language, sounds::Sounds, tongue::Letters};
use std::{cmp::Ordering, sync::OnceLock};

/// Belongs to no word.
const NONE: u32 = u32::MAX;

/// A letter after those before it. The nodes are in the order of the alphabet,
/// each followed by what it leads to, so its first child is always the next.
#[derive(Debug, Clone, Copy)]
struct Node {
    /// The next one after the same letters, or 0.
    sibling: u32,
    /// The word that ends here, or [`NONE`].
    word: u32,
    letter: u16,
    /// The most common word from here on.
    best: u8,
    children: bool,
}

#[derive(Debug, Clone, Copy)]
struct Place {
    start: u32,
    length: u8,
    common: u8,
    never_suggested: bool,
}

/// Where a search is. [`Words::ROOT`] is before the first letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct At(u32);

/// A letter that can come next.
#[derive(Debug, Clone, Copy)]
pub struct Step {
    pub letter: char,
    pub at: At,
    pub best: u8,
    /// The most common spelling of the word that ends here.
    pub word: Option<Id>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id(u32);

impl Id {
    pub fn number(self) -> usize {
        self.0 as usize
    }
}

#[derive(Debug, Default)]
pub struct Words {
    nodes: Vec<Node>,
    text: String,
    places: Vec<Place>,
    sounds: OnceLock<Sounds>,
    letters: OnceLock<Letters>,
}

fn lower(letter: char) -> char {
    letter.to_lowercase().next().unwrap_or(letter)
}

fn compare(a: &str, b: &str) -> Ordering {
    a.chars().map(lower).cmp(b.chars().map(lower))
}

impl Words {
    pub const ROOT: At = At(0);

    /// Reads a list as `scripts/words.py` writes it. Lines that make no sense
    /// are left out.
    pub fn read(list: &str) -> Self {
        Self::new(list.lines().filter_map(|line| {
            let (word, common) = line.split_once('\t')?;
            let never = common.ends_with('!');
            Some((word, common.trim_end_matches('!').parse().ok()?, never))
        }))
    }

    /// From words, how common they are, and whether they are never suggested.
    pub fn new<'a>(words: impl Iterator<Item = (&'a str, u8, bool)>) -> Self {
        let mut words: Vec<_> = words
            .filter(|(w, ..)| (1..=60).contains(&w.len()) && w.chars().all(|c| c <= '\u{ffff}'))
            .collect();
        // Quick, because the files are in this order already.
        words.sort_by(|a, b| compare(a.0, b.0).then(b.1.cmp(&a.1)));

        let mut all = Self {
            nodes: Vec::with_capacity(words.len() * 3),
            text: String::with_capacity(words.iter().map(|w| w.0.len()).sum()),
            places: Vec::with_capacity(words.len()),
            sounds: OnceLock::new(),
            letters: OnceLock::new(),
        };
        all.nodes.push(Node {
            sibling: 0,
            word: NONE,
            letter: 0,
            best: 0,
            children: false,
        });
        // The nodes of the word before.
        let mut path: Vec<u32> = vec![0];
        for (word, common, never_suggested) in words {
            let id = all.places.len() as u32;
            all.places.push(Place {
                start: all.text.len() as u32,
                length: word.len() as u8,
                common,
                never_suggested,
            });
            all.text.push_str(word);
            let mut depth = 0;
            let mut same = true;
            for letter in word.chars().map(|c| lower(c) as u32 as u16) {
                depth += 1;
                if same && path.len() > depth && all.nodes[path[depth] as usize].letter == letter {
                    continue;
                }
                let new = all.nodes.len() as u32;
                if same && path.len() > depth {
                    all.nodes[path[depth] as usize].sibling = new;
                }
                same = false;
                path.truncate(depth);
                all.nodes[path[depth - 1] as usize].children = true;
                path.push(new);
                all.nodes.push(Node {
                    sibling: 0,
                    word: NONE,
                    letter,
                    best: 0,
                    children: false,
                });
            }
            path.truncate(depth + 1);
            let last = &mut all.nodes[path[depth] as usize];
            if last.word == NONE {
                last.word = id;
            }
            if !never_suggested {
                for &node in &path {
                    let best = &mut all.nodes[node as usize].best;
                    *best = common.max(*best);
                }
            }
        }
        all.nodes.shrink_to_fit();
        all
    }

    /// The letters that can come next.
    pub fn after(&self, at: At) -> impl Iterator<Item = Step> + '_ {
        let node = self.nodes.get(at.0 as usize);
        let mut next = node.filter(|n| n.children).map_or(0, |_| at.0 + 1);
        std::iter::from_fn(move || {
            let node = self.nodes.get(next as usize).filter(|_| next != 0)?;
            let step = Step {
                letter: char::from_u32(node.letter.into()).unwrap_or(' '),
                at: At(next),
                best: node.best,
                word: (node.word != NONE).then_some(Id(node.word)),
            };
            next = node.sibling;
            Some(step)
        })
    }

    /// The word that ends with the letter that led here.
    pub fn word_at(&self, at: At) -> Option<Id> {
        let word = self.nodes.get(at.0 as usize)?.word;
        (word != NONE).then_some(Id(word))
    }

    pub fn text(&self, id: Id) -> &str {
        let place = self.places[id.0 as usize];
        &self.text[place.start as usize..][..place.length as usize]
    }

    /// All of them, in the order of their numbers.
    pub fn ids(&self) -> impl Iterator<Item = Id> {
        (0..self.places.len() as u32).map(Id)
    }

    pub fn texts(&self) -> impl Iterator<Item = &str> {
        self.ids().map(|id| self.text(id))
    }

    pub fn common(&self, id: Id) -> u8 {
        self.places[id.0 as usize].common
    }

    pub fn may_suggest(&self, id: Id) -> bool {
        !self.places[id.0 as usize].never_suggested
    }

    /// How they all sound. The first time it takes a while, and the language of a
    /// list never changes.
    pub fn sounds(&self, language: Language) -> &Sounds {
        self.sounds.get_or_init(|| {
            let all = 0..self.places.len() as u32;
            Sounds::new(language, all.map(|id| (id, self.text(Id(id)))))
        })
    }

    /// Which letters follow which in them. The first time it takes a while.
    pub fn letters(&self) -> &Letters {
        self.letters.get_or_init(|| {
            let all = 0..self.places.len() as u32;
            Letters::new(all.map(|id| (self.text(Id(id)), self.places[id as usize].common)))
        })
    }

    /// The word with this number.
    pub fn numbered(&self, number: u32) -> Option<Id> {
        ((number as usize) < self.places.len()).then_some(Id(number))
    }

    /// Every spelling of these letters, the most common first.
    pub fn spellings(&self, word: &str) -> impl Iterator<Item = Id> + '_ {
        let mut at = Some((Self::ROOT, None));
        for letter in word.chars().map(lower) {
            at = at.and_then(|(at, _)| {
                let step = self.after(at).find(|s| s.letter == letter)?;
                Some((step.at, step.word))
            });
        }
        let first = at.and_then(|(_, word)| word);
        first.into_iter().flat_map(|first| self.alike(first))
    }

    /// This one, and those with the same letters in another spelling.
    pub fn alike(&self, first: Id) -> impl Iterator<Item = Id> + '_ {
        (first.0..self.places.len() as u32)
            .map(Id)
            .take_while(move |&id| id == first || compare(self.text(id), self.text(first)).is_eq())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words() -> Words {
        Words::read(
            "das\t200\nEssen\t90\nessen\t106\nEsse\t40\nü\t3\nHaus\t137\nbad\t100!\nnonsense",
        )
    }

    #[test]
    fn every_spelling_is_found_the_common_one_first() {
        let words = words();
        let find = |w| {
            words
                .spellings(w)
                .map(|i| words.text(i))
                .collect::<Vec<_>>()
        };
        assert_eq!(find("ESSEN"), ["essen", "Essen"]);
        assert_eq!(find("haus"), ["Haus"]);
        assert_eq!(find("Ü"), ["ü"]);
        assert!(find("ess").is_empty());
        assert!(find("essena").is_empty());
        assert!(find("").is_empty());
    }

    #[test]
    fn a_node_knows_the_most_common_word_that_follows() {
        let words = words();
        let step = |c| words.after(Words::ROOT).find(|s| s.letter == c).unwrap();
        assert_eq!(step('e').best, 106);
        assert_eq!(step('b').best, 0, "it's never suggested");
        assert_eq!(words.after(Words::ROOT).count(), 5);
    }

    #[test]
    fn an_empty_list_has_no_words() {
        for words in [Words::default(), Words::read("")] {
            assert_eq!(words.after(Words::ROOT).count(), 0);
            assert_eq!(words.spellings("a").count(), 0);
        }
    }
}
