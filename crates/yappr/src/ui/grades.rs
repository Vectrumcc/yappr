//! How good a model is in each of the user's languages, next to its name, and
//! what the letters mean. Never in percent: the letters are for comparing.

use super::{
    main_window::Main,
    menu::{Choice, act},
    parts::{Fit, Look, bold, button, grade_chip, text},
    theme::{Theme, theme},
};
use gpui_kit::{prelude::*, *};
use std::rc::Rc;
use yappr_core::{
    catalog::{Model, catalog},
    grading::{self, Column, Grade, Letter, Shade},
    languages,
};

/// More than this and the letters move closer together.
const ROOMY: usize = 3;
/// A hint doesn't get longer than this many languages.
const LISTED: usize = 12;

/// What appears when the pointer rests on a grade.
struct Hint {
    title: String,
    words: String,
    /// The single grades behind one for all languages.
    each: Vec<(String, &'static str)>,
    more: usize,
}

impl Render for Hint {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx);
        let line = |words: String| text(words, 13.).line_height(px(18.)).text_color(t.ink_2);
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            // With only a limit, a second line of words would need more height
            // than the hint gets.
            .w(px(280.))
            .px(px(16.))
            .py(px(12.))
            .rounded(px(18.))
            .bg(t.float)
            .child(bold(self.title.clone(), 14.).text_color(t.ink))
            .child(line(self.words.clone()))
            .children(self.each.iter().map(|(language, label)| {
                div()
                    .flex()
                    .justify_between()
                    .gap(px(16.))
                    .child(line(language.clone()))
                    .child(bold(*label, 13.).line_height(px(18.)).text_color(t.ink))
            }))
            .children((self.more > 0).then(|| line(format!("and {} more", self.more))))
    }
}

/// What a grade says in words.
pub fn explain(model: Option<&Model>, column: &Column, spoken: &[String]) -> String {
    if column.language.is_some() || column.grade != Grade::Unknown {
        return column.grade.meaning().into();
    }
    let missing: Vec<String> = spoken
        .iter()
        .filter(|l| model.is_some_and(|m| m.code_for(l).is_none()))
        .cloned()
        .collect();
    if missing.len() <= 3 {
        format!("It doesn’t know {}", languages::list(&missing))
    } else {
        format!("It doesn’t know {} of your languages", missing.len())
    }
}

fn hint(model: Option<&Model>, column: &Column, spoken: &[String]) -> Hint {
    let label = column.grade.label();
    let (title, all) = match &column.language {
        Some(language) => (
            format!("{}: {label}", languages::name(language)),
            &[] as &[String],
        ),
        None => (format!("All your languages: {label}"), spoken),
    };
    let each = all.iter().take(LISTED).map(|l| {
        let grade = grading::grade(catalog(), model, l);
        (languages::name(l), grade.label())
    });
    Hint {
        title,
        words: explain(model, column, spoken),
        each: each.collect(),
        more: all.len().saturating_sub(LISTED),
    }
}

/// The grades of a model, or nothing if no language is chosen. `row` tells
/// apart places that show the same model.
pub fn grades(
    row: &str,
    model: Option<&'static Model>,
    spoken: &[String],
    t: &Theme,
) -> Option<Div> {
    let columns = grading::columns(catalog(), model, spoken);
    if columns.is_empty() {
        return None;
    }
    let spoken = grading::distinct(spoken);
    let narrow = columns.len() > ROOMY;
    let columns = columns.into_iter().map(|column| {
        let code = column.language.as_deref().unwrap_or("all").to_uppercase();
        let shown = hint(model, &column, &spoken);
        let id = SharedString::from(format!("grade-{row}-{code}"));
        let spoken = spoken.clone();
        div()
            .id(id)
            .role(Role::Image)
            .aria_label(format!("{}. {}", shown.title, shown.words))
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .child(
                bold(code, 11.)
                    .line_height(px(12.))
                    .text_color(t.ink_3)
                    .whitespace_nowrap(),
            )
            .child(grade_chip(column.grade, narrow, t))
            .tooltip(move |_, cx| cx.new(|_| hint(model, &column, &spoken)).into())
    });
    Some(
        div()
            .flex()
            .flex_none()
            .gap(px(if narrow { 2. } else { 6. }))
            .children(columns.collect::<Vec<_>>()),
    )
}

/// Every letter with its meaning.
fn legend(t: &Theme) -> AnyElement {
    let letters = Letter::ALL.map(|l| Grade::Measured(l, Shade::Middle));
    let lines = letters
        .into_iter()
        .chain([Grade::Unknown, Grade::Unmeasured])
        .map(|grade| {
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(grade_chip(grade, false, t))
                .child(
                    text(grade.meaning(), 14.)
                        .flex_1()
                        .min_w_0()
                        .text_color(t.ink),
                )
        });
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .mt(px(18.))
        .children(lines.collect::<Vec<_>>())
        .child(
            text("A plus is a little better, a minus a little worse.", 14.)
                .mt(px(6.))
                .text_color(t.ink_2),
        )
        .into_any_element()
}

impl Main {
    /// Opens the explanation of the letters.
    pub fn grades_button(&self, fit: Fit, t: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        button("grades", Look::Plain, fit, t)
            .child("What the grades mean")
            .on_click(cx.listener(|this, _, window, cx| {
                this.ask(
                    "What the grades mean",
                    "How well a model understood test recordings in each of your languages.",
                    560.,
                    vec![Choice {
                        label: "Got it",
                        look: Look::Main,
                        act: act(|_, _, _| {}),
                    }],
                    window,
                    cx,
                );
                if let Some(dialog) = &mut this.dialog {
                    dialog.more = Some(Rc::new(|_, t, _| legend(t)));
                }
            }))
    }
}

#[cfg(test)]
mod tests {
    // Not everything: GPUI has a `test` of its own.
    use super::{Hint, hint};
    use yappr_core::{catalog::catalog, grading, languages};

    fn langs(codes: &[&str]) -> Vec<String> {
        codes.iter().map(|c| c.to_string()).collect()
    }

    fn hints(model: &str, spoken: &[&str]) -> Vec<Hint> {
        let (model, spoken) = (catalog().get(model), langs(spoken));
        grading::columns(catalog(), model, &spoken)
            .iter()
            .map(|c| hint(model, c, &spoken))
            .collect()
    }

    #[test]
    fn a_hint_names_the_language_and_says_what_to_expect() {
        let hints = hints("canary-180m-flash", &["de", "pl"]);
        assert_eq!(hints[0].title, "German: B");
        assert!(hints[0].words.starts_with("Some mistakes."));
        assert_eq!(hints[1].title, "Polish: —");
        assert_eq!(hints[1].words, "It doesn’t know this language");
        assert!(hints.iter().all(|h| h.each.is_empty() && h.more == 0));
    }

    #[test]
    fn the_hint_for_all_languages_lists_them() {
        let six = ["en", "de", "fr", "es", "it", "pl"];
        let all = hints("canary-180m-flash", &six);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].title, "All your languages: —");
        assert_eq!(all[0].words, "It doesn’t know Italian and Polish");
        assert_eq!(all[0].each[1], ("German".to_owned(), "B"));
        assert_eq!(all[0].each[5], ("Polish".to_owned(), "—"));
    }

    #[test]
    fn a_hint_stays_short_with_very_many_languages() {
        let many: Vec<_> = languages::COMMON
            .into_iter()
            .chain(["cy", "he", "uk"])
            .collect();
        let all = hints("canary-180m-flash", &many);
        assert_eq!((all[0].each.len(), all[0].more), (12, 2));
        assert_eq!(all[0].words, "It doesn’t know 10 of your languages");
    }
}
