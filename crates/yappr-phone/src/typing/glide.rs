//! Words written by gliding from letter to letter. A word fits if the finger
//! came by all its letters in their order, and the better, the closer it stayed
//! to the straight lines between them.

use super::{
    guess::Found,
    layout::{Places, Point, distance},
    words::{At, Words},
};

/// How far from a letter the finger may pass it.
const NEAR: f32 = 1.05;
/// The first letter is aimed at, the rest is hurried.
const START: f32 = 1.2;
const END: f32 = 1.25;
/// The distance between the places that are looked at.
const PITCH: f32 = 0.2;
/// How many places of both lines are compared.
const SAMPLES: usize = 40;
/// What a key's width of distance costs, in steps of how common a word is.
const FAR: f32 = 300.;
/// The same for missing a letter, by the square of the distance.
const MISSED: f32 = 40.;
const MOST_STEPS: usize = 60_000;

/// `count` places on the line, all as far apart.
fn sampled(line: &[Point], count: usize) -> Vec<Point> {
    let length: f32 = line.windows(2).map(|w| distance(w[0], w[1])).sum();
    let pitch = length / (count.max(2) - 1) as f32;
    let mut samples = Vec::with_capacity(count);
    let mut gone = 0.;
    for pair in line.windows(2) {
        let part = distance(pair[0], pair[1]);
        while samples.len() < count && samples.len() as f32 * pitch <= gone + part {
            let t = if part > 0. {
                (samples.len() as f32 * pitch - gone) / part
            } else {
                0.
            };
            samples.push((
                pair[0].0 + (pair[1].0 - pair[0].0) * t,
                pair[0].1 + (pair[1].1 - pair[0].1) * t,
            ));
        }
        gone += part;
    }
    let last = line.last().copied().unwrap_or_default();
    samples.resize(count, last);
    samples
}

struct Search<'a> {
    words: &'a Words,
    places: &'a Places,
    /// Where the finger was, evenly spaced.
    path: Vec<Point>,
    /// The same with fewer places, to compare.
    line: Vec<Point>,
    /// The letters so far, without those that come twice in a row.
    corners: Vec<Point>,
    steps: usize,
    found: Vec<Found>,
}

impl Search<'_> {
    /// `reached` is how much of the path the letters so far took, `missed` by
    /// how much the finger missed them.
    fn go(&mut self, at: At, reached: usize, missed: f32) {
        for step in self.words.after(at) {
            self.steps += 1;
            if self.steps > MOST_STEPS {
                return;
            }
            if matches!(step.letter, '\'' | '-') {
                self.go(step.at, reached, missed);
                continue;
            }
            let Some(place) = self.places.of(step.letter) else {
                continue;
            };
            let again = self.corners.last() == Some(&place);
            let Some((now, away)) = (if again {
                Some((reached, 0.))
            } else {
                self.pass(place, reached)
            }) else {
                continue;
            };
            if !again {
                self.corners.push(place);
            }
            let missed = missed + away * away;
            if let Some(id) = step.word {
                let end = self.path[self.path.len() - 1];
                if self.corners.len() > 1 && distance(place, end) < END {
                    let ideal = sampled(&self.corners, SAMPLES);
                    let pairs = ideal.iter().zip(&self.line);
                    let away = pairs.map(|(a, b)| distance(*a, *b)).sum::<f32>() / SAMPLES as f32;
                    for id in self.words.alike(id) {
                        if !self.words.may_suggest(id) {
                            continue;
                        }
                        let common = self.words.common(id);
                        self.found.push(Found {
                            word: self.words.text(id).to_owned(),
                            score: f32::from(common) - FAR * away - MISSED * missed,
                            cost: away,
                            longer: false,
                            common,
                        });
                    }
                }
            }
            self.go(step.at, now, missed);
            if !again {
                self.corners.pop();
            }
        }
    }

    /// Where the finger comes closest to the next letter.
    fn pass(&self, place: Point, reached: usize) -> Option<(usize, f32)> {
        if self.corners.is_empty() {
            let away = distance(place, self.path[0]);
            return (away < START).then_some((0, away));
        }
        let mut best: Option<(usize, f32)> = None;
        for (number, &point) in self.path.iter().enumerate().skip(reached) {
            let away = distance(place, point);
            match best {
                Some((_, closest)) if away > closest + 0.35 => break,
                Some((_, closest)) if away >= closest => {}
                _ if away < NEAR => best = Some((number, away)),
                _ => {}
            }
        }
        best
    }
}

/// The likeliest words, the best first.
pub fn search(words: &Words, places: &Places, path: &[Point], most: usize) -> Vec<Found> {
    let length: f32 = path.windows(2).map(|w| distance(w[0], w[1])).sum();
    if !length.is_finite() || length < 0.5 {
        return Vec::new();
    }
    let count = ((length / PITCH) as usize).clamp(8, 400);
    let mut search = Search {
        words,
        places,
        path: sampled(path, count),
        line: sampled(path, SAMPLES),
        corners: Vec::new(),
        steps: 0,
        found: Vec::new(),
    };
    search.go(Words::ROOT, 0, 0.);
    let mut found = search.found;
    found.sort_by(|a, b| b.score.total_cmp(&a.score));
    found.truncate(most);
    found
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::typing::layout::Language;

    /// A finger that shakes, cuts corners and doesn't hit the middle. The same
    /// `seed` shakes the same way.
    pub fn finger(places: &Places, word: &str, seed: u32, shaking: f32) -> Vec<Point> {
        let mut state = seed.wrapping_mul(2_654_435_761).max(1);
        let mut random = move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (state as f32 / u32::MAX as f32 - 0.5) * 2. * shaking
        };
        let corners: Vec<Point> = word
            .to_lowercase()
            .chars()
            .filter_map(|c| places.of(c))
            .map(|(x, y)| (x + random(), y + random() / 1.4))
            .collect();
        let line = sampled(&corners, 60);
        // The average of neighbours makes corners round.
        (0..line.len())
            .map(|i| {
                let around = &line[i.saturating_sub(1)..(i + 2).min(line.len())];
                let count = around.len() as f32;
                (
                    around.iter().map(|p| p.0).sum::<f32>() / count,
                    around.iter().map(|p| p.1).sum::<f32>() / count,
                )
            })
            .collect()
    }

    const ENGLISH: &str = "the quick brown fox jumps over lazy dog hello how are you \
        today please send message tomorrow morning keyboard computer because would \
        should people think really working different something meeting thanks";
    const GERMAN: &str = "ich komme morgen nicht vielleicht können wir über das Haus \
        sprechen danke schön heute Abend Straße arbeiten natürlich Computer Nachricht \
        schreiben wieder kommen gestern machen etwas anderes";

    /// How many of 5 tries for each word come out right, and how many are at
    /// least offered.
    fn hits(language: Language, text: &str) -> (f32, f32) {
        let file = format!(
            "{}/words/{}.txt",
            env!("CARGO_MANIFEST_DIR"),
            language.code()
        );
        let words = Words::read(&std::fs::read_to_string(file).unwrap());
        let places = Places::new(language);
        let (mut first, mut offered, mut all) = (0., 0., 0.);
        for word in text.split_whitespace() {
            for seed in 1..=5 {
                let path = finger(&places, word, seed, 0.3);
                let found = search(&words, &places, &path, 3);
                let place = found.iter().position(|f| f.word == word);
                all += 1.;
                first += f32::from(place == Some(0));
                offered += f32::from(place.is_some());
                if place != Some(0) {
                    let found: Vec<_> = found.iter().map(|f| (&f.word, f.score)).collect();
                    println!("{word}: {found:?}");
                }
            }
        }
        (first / all, offered / all)
    }

    #[test]
    fn a_shaky_finger_still_writes_words() {
        for (language, text) in [(Language::English, ENGLISH), (Language::German, GERMAN)] {
            let (first, offered) = hits(language, text);
            println!("{language:?}: {first} right, {offered} offered");
            assert!(first > 0.8, "{language:?}: {first}");
            assert!(offered > 0.95, "{language:?}: {offered}");
        }
    }

    #[test]
    fn strange_paths_are_no_words() {
        let words = Words::read("the\t200\n");
        let places = Places::new(Language::English);
        for path in [
            vec![],
            vec![(1., 1.)],
            vec![(1., 1.); 9],
            vec![(f32::NAN, 1.), (3., 2.)],
            vec![(-50., 9.), (80., -3.)],
        ] {
            assert!(search(&words, &places, &path, 3).is_empty());
        }
    }

    #[test]
    #[ignore = "measures"]
    fn how_long_a_glide_takes() {
        for language in Language::ALL {
            let file = format!(
                "{}/words/{}.txt",
                env!("CARGO_MANIFEST_DIR"),
                language.code()
            );
            let words = Words::read(&std::fs::read_to_string(file).unwrap());
            let places = Places::new(language);
            for word in ["was", "international", "unterstützung", "tree"] {
                let path = finger(&places, word, 3, 0.2);
                let start = std::time::Instant::now();
                let found = search(&words, &places, &path, 3);
                let all: Vec<_> = found.iter().map(|f| &f.word).collect();
                println!("{word}: {:?} {all:?}", start.elapsed());
            }
        }
    }
}
