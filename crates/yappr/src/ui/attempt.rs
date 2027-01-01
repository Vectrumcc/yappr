//! Trying one entry of the history again with a model picked for it, and
//! choosing between its two texts.

use super::{
    grades::{explain, grades},
    main_window::{Main, Page},
    menu::{Choice, act},
    models::{facts, name_line},
    parts::{self, Fit, Icon, Look, bold, button, heading, icon_button},
    theme::{TEXT, Theme},
};
use gpui_kit::{prelude::*, *};
use std::{ops::Range, rc::Rc};
use yappr_core::{
    app::Do,
    catalog::catalog,
    grading::{self, Column, Grade},
    history::{Entry, Second},
    view::{Attempt, View, model_name},
};

/// One of the installed models, in the list to pick from.
#[derive(Debug, PartialEq, Eq)]
struct Offer {
    model: String,
    grade: Grade,
    /// The entry's text is from this one.
    wrote: bool,
    used: bool,
    /// More accurate than the one that wrote the text, or than the usual one.
    better: bool,
}

/// One of an entry's two texts.
struct Version<'a> {
    new: bool,
    title: String,
    words: &'a str,
    /// What the other one doesn't have.
    marked: Vec<Range<usize>>,
}

/// The most accurate one for `spoken` comes first.
fn offers(
    installed: &[String],
    spoken: &[String],
    writer: Option<&str>,
    usual: Option<&str>,
) -> Vec<Offer> {
    let spoken = grading::distinct(spoken);
    let grade = |id: &str| grading::overall(catalog(), catalog().get(id), &spoken);
    let each = |id: &str| -> Vec<Grade> {
        let grade = |l: &String| grading::grade(catalog(), catalog().get(id), l);
        spoken.iter().map(grade).collect()
    };
    let compared = writer.or(usual).map(|id| (grade(id), each(id)));
    let mut offers: Vec<Offer> = installed
        .iter()
        .map(|model| {
            let grade = grade(model);
            Offer {
                grade,
                wrote: writer == Some(model),
                used: usual == Some(model),
                better: compared.as_ref().is_some_and(|(all, single)| {
                    grade.beats(*all)
                        || (grade, *all) == (Grade::Unknown, Grade::Unknown)
                            && beats_in_some(&each(model), single)
                }),
                model: model.clone(),
            }
        })
        .collect();
    offers.sort_by_cached_key(|o| {
        let single: usize = each(&o.model).into_iter().map(Grade::rank).sum();
        (o.grade.rank(), single, model_name(&o.model))
    });
    offers
}

/// For models that don't know all of the languages: better in one of them and
/// not worse in any.
fn beats_in_some(these: &[Grade], those: &[Grade]) -> bool {
    let pairs = || these.iter().zip(those);
    pairs().any(|(a, b)| a.beats(*b))
        && pairs().all(|(a, b)| a.beats(*b) || a == b && *a != Grade::Unmeasured)
}

/// What to know before picking one.
fn introduction(v: &View, entry: &Entry) -> String {
    let here = format!("this {}", v.noun());
    match v.installed.as_slice() {
        [] => format!("There is no model on {here} yet. Get one on the Models page first."),
        [one] => {
            let name = model_name(one);
            let and = if entry.model.as_ref() == Some(one) {
                ", and it wrote this text"
            } else {
                ""
            };
            format!(
                "{name} is the only model on {here}{and}. Get another one on the Models page to compare them. The grades there say which are more accurate for your languages."
            )
        }
        _ => {
            let usual = v.chosen().map(|r| r.about.name.clone());
            let usual = usual.or_else(|| v.settings.model.as_deref().map(model_name));
            let mut words = String::from("Only for this recording.");
            if let Some(usual) = usual {
                words += &format!(" Dictations still use {usual}.");
            }
            if entry.text.is_some() {
                words += " You can compare both texts before you keep one.";
            }
            if v.chosen().is_some() {
                words += &format!(" These are the models on {here}.");
            }
            words
        }
    }
}

/// Up to this many pairs of words are compared one by one.
const PAIRS: usize = 250_000;

/// Where two texts have different words, in both of them.
fn differences(old: &str, new: &str) -> [Vec<Range<usize>>; 2] {
    let words = |text: &str| -> Vec<Range<usize>> {
        text.split_whitespace()
            .map(|w| {
                let start = w.as_ptr() as usize - text.as_ptr() as usize;
                start..start + w.len()
            })
            .collect()
    };
    let (a, b) = (words(old), words(new));
    let same = |x: &Range<usize>, y: &Range<usize>| old[x.clone()] == new[y.clone()];
    let before = a.iter().zip(&b).take_while(|(x, y)| same(x, y)).count();
    let (a, b) = (&a[before..], &b[before..]);
    let after = a.iter().rev().zip(b.iter().rev());
    let after = after.take_while(|(x, y)| same(x, y)).count();
    let (a, b) = (&a[..a.len() - after], &b[..b.len() - after]);
    let (mut only_a, mut only_b) = (vec![true; a.len()], vec![true; b.len()]);
    if a.len() * b.len() <= PAIRS {
        // How many words the rest of both can have in common.
        let wide = b.len() + 1;
        let mut common = vec![0u32; (a.len() + 1) * wide];
        for i in (0..a.len()).rev() {
            for j in (0..b.len()).rev() {
                common[i * wide + j] = if same(&a[i], &b[j]) {
                    common[(i + 1) * wide + j + 1] + 1
                } else {
                    common[(i + 1) * wide + j].max(common[i * wide + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < a.len() && j < b.len() {
            if same(&a[i], &b[j]) {
                (only_a[i], only_b[j]) = (false, false);
                (i, j) = (i + 1, j + 1);
            } else if common[(i + 1) * wide + j] >= common[i * wide + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    // Neighbours are marked in one piece.
    let join = |words: &[Range<usize>], only: Vec<bool>| {
        let mut found: Vec<Range<usize>> = Vec::new();
        let mut last = false;
        for (word, only) in words.iter().zip(only) {
            match found.last_mut() {
                Some(range) if only && last => range.end = word.end,
                _ if only => found.push(word.clone()),
                _ => {}
            }
            last = only;
        }
        found
    };
    [join(a, only_a), join(b, only_b)]
}

impl Main {
    /// Whether to offer another model for an entry.
    pub fn may_try(&self, entry: &Entry) -> bool {
        entry.has_recording && entry.second.is_none() && !self.view.is_trying(entry.id)
    }

    /// Opens the list of models.
    pub fn pick_model(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.history.entry(id) else {
            return;
        };
        let words = introduction(&self.view, entry);
        let nothing = !self
            .view
            .installed
            .iter()
            .any(|m| entry.model.as_ref() != Some(m));
        let choices = vec![
            Choice {
                label: "Cancel",
                look: Look::Plain,
                act: act(|_, _, _| {}),
            },
            Choice {
                label: "Get more models",
                look: if nothing { Look::Main } else { Look::Soft },
                act: act(|this, _, cx| this.go(Page::Models, cx)),
            },
        ];
        self.ask("Try another model", words, 580., choices, window, cx);
        if let Some(dialog) = &mut self.dialog {
            dialog.more = Some(Rc::new(move |this, t, cx| this.offers(id, t, cx)));
        }
    }

    fn offers(&self, id: i64, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let v = &self.view;
        let writer = self.history.entry(id).and_then(|e| e.model.as_deref());
        let offers = offers(
            &v.installed,
            &v.settings.languages,
            writer,
            v.settings.model.as_deref(),
        );
        let rows: Vec<_> = offers
            .into_iter()
            .map(|offer| self.offer(id, offer, t, cx))
            .collect();
        div()
            .id("offers")
            .flex()
            .flex_col()
            .gap(px(6.))
            .mt(px(18.))
            .max_h(px(330.))
            .overflow_y_scroll()
            .children(rows)
            .into_any_element()
    }

    fn offer(
        &self,
        id: i64,
        offer: Offer,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let v = &self.view;
        let Offer {
            model,
            grade,
            wrote,
            used,
            better,
        } = offer;
        let known = catalog().get(&model);
        let spoken = grading::distinct(&v.settings.languages);
        let below = if spoken.is_empty() {
            known.map_or_else(String::new, facts)
        } else {
            let column = Column {
                language: None,
                grade,
            };
            let words = explain(known, &column, &spoken);
            // The rest is about more than fits here.
            words.split(". ").next().unwrap_or_default().to_owned()
        };
        let name = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .min_w_0()
            .child(name_line(model_name(&model)))
            .when(better, |s| {
                s.child(parts::tag("more accurate", t.live, t.live_soft))
            })
            .when(wrote, |s| {
                s.child(parts::tag("wrote this", t.ring, t.ring_soft))
            })
            // With another computer at work, this one is only the reserve.
            .when(used && v.chosen().is_none(), |s| {
                s.child(parts::tag("in use", t.ink_2, t.selected))
            });
        let hover = t.hover;
        let key = SharedString::from(format!("offer-{model}"));
        let label = format!("{}. {below}", model_name(&model));
        let row = parts::row(t)
            .id(key.clone())
            .bg(t.field)
            .child(parts::two_lines(name, below, t))
            .children(grades(&key, known, &v.settings.languages, t));
        if wrote {
            // As wide as the ring of the others.
            return row.border_2().border_color(transparent_black());
        }
        parts::with_ring(row, t)
            .role(Role::Button)
            .aria_label(label)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.close_dialog(window, cx);
                this.core.act(Do::Attempt {
                    entry: id,
                    model: model.clone(),
                });
                this.history.selected = Some(id);
                if this.page != Page::History {
                    this.go(Page::History, cx);
                }
            }))
    }

    /// What goes on with an entry, in the list.
    pub fn attempt_tag(&self, entry: &Entry, t: &Theme) -> Option<Div> {
        if self.view.is_trying(entry.id) {
            Some(parts::tag("writing", t.live, t.live_soft))
        } else {
            let two = entry.second.is_some();
            two.then(|| parts::tag("2 texts", t.ring, t.ring_soft))
        }
        .map(|tag| tag.ml(px(10.)))
    }

    /// How trying another model goes.
    pub fn attempt_card(
        &self,
        entry: i64,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let attempt = self.view.attempts.get(&entry)?;
        let working = matches!(attempt, Attempt::Working { .. });
        let below = if working {
            "This can take a while. Dictations go first"
        } else {
            "Nothing has changed"
        };
        let title = name_line(attempt.explain()).when(matches!(attempt, Attempt::Failed { .. }), {
            |s| s.text_color(t.danger)
        });
        Some(
            parts::row(t)
                .mt(px(22.))
                .gap(px(16.))
                .pr(px(14.))
                .bg(t.field)
                .when(working, |s| s.child(self.writing.clone()))
                .child(parts::two_lines(title, below, t))
                .child(
                    button("end-attempt", Look::Soft, Fit::Small, t)
                        .child(parts::label(if working { "Cancel" } else { "OK" }))
                        .on_click(cx.listener(move |this, _, _, _| {
                            this.core.act(Do::EndAttempt { entry });
                        })),
                ),
        )
    }

    /// The text of the entry and the one from the other model, to choose from.
    pub fn both_texts(
        &self,
        entry: i64,
        (writer, words): (Option<&str>, &str),
        second: &Second,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let [old, new] = differences(words, &second.text);
        let old = Version {
            new: false,
            title: writer.map_or_else(|| "The text so far".into(), model_name),
            words,
            marked: old,
        };
        let new = Version {
            new: true,
            title: model_name(&second.model),
            words: &second.text,
            marked: new,
        };
        let old = self.version(entry, old, t, cx);
        let new = self.version(entry, new, t, cx);
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(12.))
            .child(heading("Which text do you want to keep?", 24.).text_color(t.ink))
            .child(old)
            .child(new)
    }

    fn version(&self, entry: i64, version: Version, t: &Theme, cx: &mut Context<Self>) -> Div {
        let Version {
            new: take_new,
            title,
            words,
            marked,
        } = version;
        let style = HighlightStyle {
            background_color: Some(t.ring_soft),
            ..Default::default()
        };
        let marked = marked.into_iter().map(|range| (range, style));
        let copied = words.to_owned();
        let tag = if take_new { "new" } else { "before" };
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(20.))
            .rounded(px(24.))
            .bg(t.field)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(bold(title, 14.).min_w_0().text_color(t.ink_2))
                    .child(parts::tag(tag, t.ink_2, t.selected)),
            )
            .child(
                div()
                    .font_family(TEXT)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(17.))
                    .line_height(px(25.))
                    .text_color(t.ink)
                    .child(StyledText::new(words.to_owned()).with_highlights(marked)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        button(("keep", take_new as usize), Look::Main, Fit::Small, t)
                            .child(parts::label("Keep this one"))
                            .on_click(cx.listener(move |this, _, _, _| {
                                this.core.act(Do::Settle { entry, take_new });
                            })),
                    )
                    .child(
                        icon_button(("copy-one", take_new as usize), Icon::Copy, "Copy", t)
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.copy(copied.clone(), cx)),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    // Not everything: GPUI has a `test` of its own.
    use super::{differences, offers};
    use yappr_core::catalog::catalog;

    fn ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|c| c.to_string()).collect()
    }

    #[test]
    fn the_most_accurate_one_for_the_languages_comes_first() {
        // Every model there is, so whatever is measured is among them.
        let all: Vec<String> = catalog().speech_models().map(|m| m.id.clone()).collect();
        let writer = "canary-180m-flash";
        let list = offers(&all, &ids(&["de"]), Some(writer), Some("whisper-tiny"));
        assert_eq!(list.len(), all.len());
        assert!(
            list.windows(2)
                .all(|w| w[0].grade.rank() <= w[1].grade.rank())
        );
        let place = list.iter().position(|o| o.wrote).unwrap();
        assert_eq!(list[place].model, writer);
        assert!(list[0].better && !list[place].better);
        assert!(list[place + 1..].iter().all(|o| !o.better));
    }

    #[test]
    fn models_without_one_of_the_languages_are_compared_in_the_others() {
        let all = ids(&["whisper-tiny.en", "whisper-base.en", "canary-180m-flash"]);
        let list = |spoken: &[&str], writer| -> Vec<(String, bool)> {
            let list = offers(&all, &ids(spoken), Some(writer), None);
            list.into_iter().map(|o| (o.model, o.better)).collect()
        };
        let known = [
            ("canary-180m-flash".to_owned(), true),
            ("whisper-base.en".to_owned(), true),
            ("whisper-tiny.en".to_owned(), false),
        ];
        assert_eq!(list(&["en", "de"], "whisper-tiny.en"), known);
        // None of them knows Finnish.
        let list = list(&["fi"], "whisper-tiny.en");
        assert!(list.iter().all(|(_, better)| !better));
    }

    #[test]
    fn without_languages_none_is_called_better() {
        let all = ids(&["whisper-tiny", "canary-180m-flash"]);
        let list = offers(&all, &[], None, Some("whisper-tiny"));
        assert!(list.iter().all(|o| !o.better && !o.wrote));
        assert_eq!(list.iter().filter(|o| o.used).count(), 1);
    }

    fn marked<'a>(old: &'a str, new: &'a str) -> [Vec<&'a str>; 2] {
        let [a, b] = differences(old, new);
        [
            a.into_iter().map(|r| &old[r]).collect(),
            b.into_iter().map(|r| &new[r]).collect(),
        ]
    }

    #[test]
    fn different_words_are_found_in_both_texts() {
        let none: [Vec<&str>; 2] = Default::default();
        assert_eq!(marked("the same  words", "the same words"), none);
        assert_eq!(marked("", ""), none);
        assert_eq!(marked("", "all new"), [vec![], vec!["all new"]]);
        assert_eq!(
            marked(
                "Um wreck a nice Bäume, please",
                "recognise Bäume, please now"
            ),
            [vec!["Um wreck a nice"], vec!["recognise", "now"]]
        );
        assert_eq!(
            marked("one two three four", "one 2 three 4"),
            [vec!["two", "four"], vec!["2", "4"]]
        );
    }

    #[test]
    fn very_long_texts_are_marked_in_one_piece() {
        let long = |word: &str| format!("start {}end", format!("{word} ").repeat(2000));
        let [old, new] = differences(&long("a"), &long("b"));
        assert_eq!((old.len(), new.len()), (1, 1));
        assert_eq!(old[0], 6..6 + 3999);
    }
}
