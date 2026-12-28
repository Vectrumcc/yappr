//! Speech models sometimes get stuck and say the same thing over and over.
//! This cuts such a loop down to one round.

/// The longest phrase that counts as a loop, in words.
const LONGEST: usize = 12;

/// How often a phrase of `words` words has to repeat to be a loop. People do
/// say "no, no, no" and "very very very very", so short ones need more.
fn suspicious(words: usize) -> usize {
    match words {
        1 => 8,
        2 => 6,
        3 => 5,
        _ => 4,
    }
}

pub fn collapse(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let keys: Vec<String> = words
        .iter()
        .map(|w| {
            w.chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect()
        })
        .collect();
    let mut keep: Vec<&str> = Vec::new();
    let (mut at, mut changed) = (0, false);
    while at < words.len() {
        let found = (1..=LONGEST).find_map(|n| {
            let phrase = keys.get(at..at + n)?;
            let rounds = keys[at..]
                .chunks_exact(n)
                .take_while(|c| *c == phrase)
                .count();
            (rounds >= suspicious(n)).then_some((n, rounds))
        });
        match found {
            Some((n, rounds)) => {
                // The last round carries the final punctuation.
                keep.extend(&words[at + n * (rounds - 1)..at + n * rounds]);
                at += n * rounds;
                changed = true;
            }
            None => {
                keep.push(words[at]);
                at += 1;
            }
        }
    }
    if changed {
        keep.join(" ")
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loop_is_cut_down_to_one_round() {
        let looped = format!("So we met. {}", "Thank you for watching. ".repeat(9));
        assert_eq!(collapse(&looped), "So we met. Thank you for watching.");
        assert_eq!(collapse(&"you ".repeat(30)), "you");
    }

    #[test]
    fn people_repeating_themselves_are_left_alone() {
        for text in [
            "No, no, no, that's very very very good.",
            "Ha ha ha ha ha!",
            "Step by step by step by step.",
            "Two  spaces\nand a line break stay.",
            "",
        ] {
            assert_eq!(collapse(text), text);
        }
    }
}
