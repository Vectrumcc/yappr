//! What's new, in a few words. A release has a page of text for people who read
//! GitHub, a phone has room for a few lines. `docs/releasing.md` says how to
//! write one so that the right lines end up here.

const LINES: usize = 4;
/// Letters in a line. Three lines on a narrow phone.
const LONG: usize = 120;

/// At most a few plain lines.
pub fn short(body: &str) -> Vec<String> {
    let mut lines = bold(body);
    if lines.is_empty() {
        lines = titles(body);
    }
    if lines.is_empty() {
        lines.extend(first_sentence(body));
    }
    let plain = lines.iter().map(|l| cut(&plain(l)));
    plain.filter(|l| !l.is_empty()).take(LINES).collect()
}

/// The sentences that paragraphs begin with in bold. What GitHub adds comes
/// after a heading of its own.
fn bold(body: &str) -> Vec<String> {
    body.lines()
        .map(str::trim)
        .take_while(|l| !is_generated(l))
        .filter_map(|l| l.strip_prefix("**")?.split_once("**"))
        .map(|(sentence, _)| sentence.to_owned())
        .collect()
}

fn is_generated(line: &str) -> bool {
    line.starts_with("## Pull requests")
        || line.starts_with("## What's Changed")
        || line.starts_with("**Full Changelog**")
}

/// "* Title by @someone in https://…", as GitHub writes them.
fn titles(body: &str) -> Vec<String> {
    let titles = body.lines().filter_map(|line| {
        let line = line.trim().strip_prefix("* ")?;
        let (title, _) = line.rsplit_once(" by @")?;
        Some(title.to_owned())
    });
    titles.collect()
}

fn first_sentence(body: &str) -> Option<String> {
    let line = body
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#') && !is_generated(l))?;
    let line = line.trim_start_matches(['-', '*']).trim_start();
    let end = line.find(". ").map_or(line.len(), |at| at + 1);
    Some(line[..end].to_owned())
}

/// Without the signs of Markdown. A link keeps its words.
fn plain(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(start) = rest.find('[') {
        let link = rest[start + 1..].split_once("](");
        let Some((words, after)) = link.filter(|(words, _)| !words.contains(['[', ']'])) else {
            break;
        };
        let Some((_, after)) = after.split_once(')') else {
            break;
        };
        out.push_str(&rest[..start]);
        out.push_str(words);
        rest = after;
    }
    out.push_str(rest);
    let out = out.replace("**", "").replace('`', "");
    let words = out.split_whitespace().collect::<Vec<_>>().join(" ");
    words.chars().filter(|c| !c.is_control()).collect()
}

fn cut(line: &str) -> String {
    if line.chars().count() <= LONG {
        return line.to_owned();
    }
    let start: String = line.chars().take(LONG).collect();
    let whole = start.rsplit_once(' ').map_or(start.as_str(), |(w, _)| w);
    format!("{}…", whole.trim_end_matches([',', ';', ':', '.']))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bold_sentences_are_the_news() {
        let body = "**The keyboard corrects much better.** In our tests, 2.3% were wrong.\n\n\
            - The next word can correct the one before it.\n\n\
            **Turn the bubble off in `Settings`.** Each has a switch now.\n\n\
            ## Pull requests\n* Correct words by @someone in https://github.com/x/y/pull/22\n\n\
            **Full Changelog**: https://github.com/x/y/compare/v1.3.0...v1.4.0\n";
        assert_eq!(
            short(body),
            [
                "The keyboard corrects much better.",
                "Turn the bubble off in Settings."
            ]
        );
    }

    #[test]
    fn without_them_it_is_what_was_merged() {
        let body = "## What's Changed\r\n* Add [Yappr](https://x.y) for Android by @a in https://b/1\r\n\
            * Stand by me, by @b by @c in https://b/2\r\n\r\n## New Contributors\r\n\
            * @a made their first contribution in https://b/1\r\n\r\n\
            **Full Changelog**: https://b/compare/v1.1.0...v1.2.0";
        assert_eq!(short(body), ["Add Yappr for Android", "Stand by me, by @b"]);
    }

    #[test]
    fn otherwise_it_is_the_first_sentence() {
        assert_eq!(
            short("## Small things\n\nFixes a crash. And more.\n"),
            ["Fixes a crash."]
        );
        assert_eq!(short(""), [] as [&str; 0]);
        assert_eq!(short("**Full Changelog**: https://b/c"), [] as [&str; 0]);
        assert_eq!(short("**never closed [half"), ["never closed [half"]);
    }

    #[test]
    fn nothing_gets_long() {
        let line = format!("**{}**\n", "ä wörd ".repeat(100));
        let news = short(&line.repeat(20));
        assert_eq!(news.len(), LINES);
        assert!(news.iter().all(|l| l.chars().count() <= LONG + 1));
        assert!(news[0].ends_with('…'));
    }
}
