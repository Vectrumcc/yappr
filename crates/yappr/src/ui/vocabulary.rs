//! Names and jargon that Yappr should get right, and snippets.

use super::{
    main_window::Main,
    menu::act,
    parts::{self, Fit, Icon, Look, bold, button, field, icon, text},
    theme::Theme,
};
use component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::{prelude::*, *};
use yappr_core::{
    net::protocol::Kind,
    settings::{Refused, Replacement, Snippet, Vocabulary},
    snippets, vocab,
};

pub struct VocabularyPage {
    word: Entity<InputState>,
    word_problem: Option<&'static str>,
    /// What is heard, and what to write instead.
    from: Entity<InputState>,
    to: Entity<InputState>,
    replacement_problem: Option<&'static str>,
    new_snippet: SnippetForm,
    /// The snippet that is being changed, as it was. It has inputs of its own,
    /// so a new one that is only half written stays.
    changing: Option<(Snippet, SnippetForm)>,
}

/// Which of the two forms for snippets.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    New,
    Change,
}

struct SnippetForm {
    name: Entity<InputState>,
    text: Entity<TextareaState>,
    problem: Option<&'static str>,
}

impl SnippetForm {
    fn new(which: Form, window: &mut Window, cx: &mut Context<Main>) -> Self {
        let name =
            cx.new(|cx| InputState::new(window, cx).placeholder("What you say, like my address"));
        let text = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(3, 10)
                .placeholder("What you get, with as many lines as you like")
        });
        cx.subscribe_in(&name, window, move |this, _, event, window, cx| {
            this.snippet_input(which, event, window, cx);
        })
        .detach();
        cx.subscribe_in(
            &text,
            window,
            move |this, _, event, window, cx| match event {
                // Enter alone starts a new line.
                InputEvent::PressEnter { secondary, .. } if !secondary => {}
                event => this.snippet_input(which, event, window, cx),
            },
        )
        .detach();
        Self {
            name,
            text,
            problem: None,
        }
    }

    fn fill(&self, name: &str, text: &str, window: &mut Window, cx: &mut App) {
        let (name, text) = (name.to_owned(), text.to_owned());
        self.name.update(cx, |i, cx| i.set_value(name, window, cx));
        self.text.update(cx, |i, cx| i.set_value(text, window, cx));
    }
}

impl VocabularyPage {
    pub fn new(window: &mut Window, cx: &mut Context<Main>) -> Self {
        let mut input = |hint| cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let word = input("A name or a word, like Hyprland");
        let from = input("What Yappr hears, like k8");
        let to = input("What you want, like k8s");
        cx.subscribe_in(&word, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => this.add_word(window, cx),
            InputEvent::Change => {
                this.vocabulary.word_problem = None;
                cx.notify();
            }
            _ => {}
        })
        .detach();
        for input in [&from, &to] {
            cx.subscribe_in(input, window, |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.add_replacement(window, cx),
                InputEvent::Change => {
                    this.vocabulary.replacement_problem = None;
                    cx.notify();
                }
                _ => {}
            })
            .detach();
        }
        Self {
            word,
            word_problem: None,
            from,
            to,
            replacement_problem: None,
            new_snippet: SnippetForm::new(Form::New, window, cx),
            changing: None,
        }
    }
}

fn explain(refused: Refused) -> &'static str {
    match refused {
        Refused::Odd | Refused::Long => "That one can’t be added. Try something shorter",
        Refused::Known => "You already have this one",
        Refused::Full => "That’s as many words as Yappr can remember. Delete one first",
    }
}

fn explain_snippet(refused: Refused) -> &'static str {
    match refused {
        Refused::Odd => "Yappr can’t listen for that. Try a few short words",
        Refused::Known => "You already have a snippet with these words",
        Refused::Long | Refused::Full => "That text is too long. Make two snippets of it",
    }
}

/// Undoes a deletion, unless it's back already.
fn put_back<T: PartialEq>(list: &mut Vec<T>, at: usize, item: T) {
    if !list.contains(&item) {
        list.insert(at.min(list.len()), item);
    }
}

/// What is wrong with the input above.
fn text_below(problem: &'static str, t: &Theme) -> Div {
    text(problem, 13.).px(px(20.)).text_color(t.danger)
}

/// What to say about words that are only right if they were heard right, and
/// have no replacement yet.
fn hint(vocabulary: &Vocabulary) -> Option<String> {
    let has_one = |t: &String| vocabulary.replacements.iter().any(|r| r.to == *t);
    let exact = |t: &&String| !vocab::is_found_loosely(vocabulary, t) && !has_one(t);
    let mut words: Vec<_> = vocabulary.terms.iter().rev().filter(exact).collect();
    let more = words.len().saturating_sub(3);
    words.truncate(3);
    let words: Vec<_> = words.into_iter().map(|w| format!("“{w}”")).collect();
    let words = match (words.as_slice(), more) {
        ([], _) => return None,
        ([one], _) => one.clone(),
        ([rest @ .., last], 0) => format!("{} and {last}", rest.join(", ")),
        (all, more) => format!("{} and {more} more", all.join(", ")),
    };
    Some(format!(
        "Yappr can’t tell when it misheard {words}. If that happens, add what it heard as a replacement."
    ))
}

impl Main {
    fn add_word(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.vocabulary.word.clone();
        let word = input.read(cx).value().trim().to_owned();
        input.update(cx, |input, cx| input.focus(window, cx));
        if word.is_empty() {
            return;
        }
        // The change itself happens a moment later, on the hub's thread.
        match self.view.settings.vocabulary.clone().teach(&word) {
            Ok(()) => {
                self.change(move |s| {
                    let _ = s.vocabulary.teach(&word);
                });
                input.update(cx, |input, cx| input.set_value("", window, cx));
                self.vocabulary.word_problem = None;
            }
            Err(refused) => self.vocabulary.word_problem = Some(explain(refused)),
        }
        cx.notify();
    }

    fn add_replacement(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (first, second) = (self.vocabulary.from.clone(), self.vocabulary.to.clone());
        let from = first.read(cx).value().trim().to_owned();
        let to = second.read(cx).value().trim().to_owned();
        // On to the one that is still missing, or to the next replacement.
        let next = if !from.is_empty() && to.is_empty() {
            &second
        } else {
            &first
        };
        next.update(cx, |input, cx| input.focus(window, cx));
        if from.is_empty() || to.is_empty() {
            return;
        }
        match self.view.settings.vocabulary.clone().replace(&from, &to) {
            Ok(()) => {
                self.change(move |s| {
                    let _ = s.vocabulary.replace(&from, &to);
                });
                for input in [first, second] {
                    input.update(cx, |input, cx| input.set_value("", window, cx));
                }
                self.vocabulary.replacement_problem = None;
            }
            Err(refused) => self.vocabulary.replacement_problem = Some(explain(refused)),
        }
        cx.notify();
    }

    fn delete_word(&mut self, word: &str, cx: &mut Context<Self>) {
        let terms = &self.view.settings.vocabulary.terms;
        let Some(at) = terms.iter().position(|t| t == word) else {
            return;
        };
        let word = word.to_owned();
        let gone = word.clone();
        self.change(move |s| s.vocabulary.unteach(&gone));
        let undo = act(move |this, _, _| {
            let word = word.clone();
            this.change(move |s| put_back(&mut s.vocabulary.terms, at, word));
        });
        self.toast("Word deleted", Some(("Undo", undo)), cx);
    }

    fn delete_replacement(&mut self, replacement: &Replacement, cx: &mut Context<Self>) {
        let all = &self.view.settings.vocabulary.replacements;
        let Some(at) = all.iter().position(|r| r == replacement) else {
            return;
        };
        let replacement = replacement.clone();
        let gone = replacement.clone();
        self.change(move |s| s.vocabulary.replacements.retain(|r| *r != gone));
        let undo = act(move |this, _, _| {
            let replacement = replacement.clone();
            this.change(move |s| put_back(&mut s.vocabulary.replacements, at, replacement));
        });
        self.toast("Replacement deleted", Some(("Undo", undo)), cx);
    }

    fn snippet_form(&mut self, which: Form) -> Option<&mut SnippetForm> {
        match which {
            Form::New => Some(&mut self.vocabulary.new_snippet),
            Form::Change => self.vocabulary.changing.as_mut().map(|(_, form)| form),
        }
    }

    fn snippet_input(
        &mut self,
        which: Form,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::PressEnter { .. } => self.save_snippet(which, window, cx),
            InputEvent::Change => {
                if let Some(form) = self.snippet_form(which) {
                    form.problem = None;
                }
                cx.notify();
            }
            _ => {}
        }
    }

    fn save_snippet(&mut self, which: Form, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.snippet_form(which) else {
            return;
        };
        let (first, second) = (form.name.clone(), form.text.clone());
        let name = first.read(cx).value().trim().to_owned();
        let text = second.read(cx).value().to_string();
        let no_text = text.trim().is_empty();
        // On to the one that is still missing, or to the next snippet.
        if !name.is_empty() && no_text {
            second.update(cx, |input, cx| input.focus(window, cx));
        } else {
            first.update(cx, |input, cx| input.focus(window, cx));
        }
        if name.is_empty() || no_text {
            return;
        }
        let old = match which {
            Form::New => None,
            Form::Change => self
                .vocabulary
                .changing
                .as_ref()
                .map(|(old, _)| old.clone()),
        };
        let mut vocabulary = self.view.settings.vocabulary.clone();
        match vocabulary.keep_snippet(old.as_ref(), &name, &text) {
            Ok(()) => {
                self.change(move |s| {
                    let _ = s.vocabulary.keep_snippet(old.as_ref(), &name, &text);
                });
                match which {
                    Form::New => self.vocabulary.new_snippet.fill("", "", window, cx),
                    Form::Change => self.stop_changing(window, cx),
                }
            }
            Err(refused) => {
                if let Some(form) = self.snippet_form(which) {
                    form.problem = Some(explain_snippet(refused));
                }
            }
        }
        cx.notify();
    }

    fn change_snippet(&mut self, snippet: &Snippet, window: &mut Window, cx: &mut Context<Self>) {
        // One at a time, and never throw away what someone just wrote.
        if let Some((old, form)) = &self.vocabulary.changing {
            let there = self.view.settings.vocabulary.snippets.contains(old);
            let same = *form.name.read(cx).value() == *old.name
                && *form.text.read(cx).value() == *old.text;
            if there && !same {
                let name = form.name.clone();
                name.update(cx, |input, cx| input.focus(window, cx));
                self.toast("Save or cancel the other one first", None, cx);
                return;
            }
        }
        let form = SnippetForm::new(Form::Change, window, cx);
        form.fill(&snippet.name, &snippet.text, window, cx);
        form.name.update(cx, |input, cx| input.focus(window, cx));
        self.vocabulary.changing = Some((snippet.clone(), form));
        cx.notify();
    }

    fn stop_changing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.vocabulary.changing = None;
        // Its input is gone, and keys would go nowhere.
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn delete_snippet(&mut self, snippet: &Snippet, cx: &mut Context<Self>) {
        let all = &self.view.settings.vocabulary.snippets;
        let Some(at) = all.iter().position(|s| s == snippet) else {
            return;
        };
        let snippet = snippet.clone();
        let gone = snippet.clone();
        self.change(move |s| s.vocabulary.snippets.retain(|s| *s != gone));
        let undo = act(move |this, _, _| {
            let snippet = snippet.clone();
            this.change(move |s| {
                let all = &mut s.vocabulary.snippets;
                // Someone may have written a new one with this name.
                if snippets::find(all, &snippet.name).is_none() {
                    put_back(all, at, snippet);
                }
            });
        });
        self.toast("Snippet deleted", Some(("Undo", undo)), cx);
    }

    pub fn render_vocabulary(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let v = self.view.clone();
        let vocabulary = &v.settings.vocabulary;
        let on = vocabulary.enabled;
        let page = &self.vocabulary;
        let input = |state: &Entity<InputState>, name: &'static str, wrong: bool| {
            field(t)
                .flex_1()
                .min_w_0()
                .when(wrong, |s| s.border_color(t.danger))
                .child(Input::new(state).aria_label(name).appearance(false))
        };
        let problem = |words: Option<&'static str>| words.map(|p| text_below(p, t).pt(px(8.)));
        let snippets: Vec<_> = vocabulary
            .snippets
            .iter()
            .enumerate()
            .rev()
            .map(|(n, snippet)| match &page.changing {
                Some((old, form)) if old == snippet => parts::row(t)
                    .px(px(12.))
                    .py(px(12.))
                    .child(self.render_snippet_form(Form::Change, form, t, cx))
                    .into_any_element(),
                _ => self
                    .snippet_row(n, snippet, t, cx)
                    .when(!on, |s| s.opacity(0.45))
                    .into_any_element(),
            })
            .collect();
        let has_phone = v.clients.iter().any(|c| c.about.kind == Kind::Phone);
        let about_words = if has_phone {
            "Found even if they sound a little different. Your phone gets them too"
        } else {
            "Found even if they sound a little different"
        };
        let add_word = div()
            .flex()
            .gap(px(8.))
            .child(input(&page.word, "New word", page.word_problem.is_some()))
            .child(
                button("add-word", Look::Soft, Fit::Large, t)
                    .child(parts::label("Add"))
                    .on_click(cx.listener(|this, _, window, cx| this.add_word(window, cx))),
            );
        let wrong = page.replacement_problem.is_some();
        let add_replacement = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(input(&page.from, "What Yappr hears", wrong))
            .child(icon(Icon::Becomes, 20.).text_color(t.ink_3))
            .child(input(&page.to, "What you want", wrong))
            .child(
                button("add-replacement", Look::Soft, Fit::Large, t)
                    .child(parts::label("Add"))
                    .on_click(cx.listener(|this, _, window, cx| this.add_replacement(window, cx))),
            );
        // The newest is first, next to where it was typed.
        let words: Vec<_> = vocabulary
            .terms
            .iter()
            .rev()
            .map(|word| self.word_pill(word, t, cx))
            .collect();
        let replacements: Vec<_> = vocabulary
            .replacements
            .iter()
            .enumerate()
            .rev()
            .map(|(n, r)| self.replacement_row(n, r, t, cx))
            .collect();
        let body = div()
            .flex()
            .flex_col()
            .child(self.switch_row(
                "vocabulary",
                "Correct what Yappr hears",
                "Names and jargon come out the way you write them, and snippets work",
                on,
                t,
                cx,
                |this, on, _, _| this.change(move |s| s.vocabulary.enabled = on),
            ))
            .child(parts::section("Words", Some(about_words.into()), t).mt(px(14.)))
            .child(add_word)
            .children(problem(page.word_problem))
            .when(!words.is_empty(), |body| {
                body.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.))
                        .pt(px(10.))
                        .when(!on, |s| s.opacity(0.45))
                        .children(words),
                )
            })
            .children(
                hint(vocabulary).map(|h| text(h, 13.).px(px(20.)).pt(px(8.)).text_color(t.ink_3)),
            )
            .child(
                parts::section(
                    "Replacements",
                    Some("For short words, and whatever comes out wrong the same way".into()),
                    t,
                )
                .mt(px(14.)),
            )
            .child(add_replacement)
            .children(problem(page.replacement_problem))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .pt(px(10.))
                    .when(!on, |s| s.opacity(0.45))
                    .children(replacements),
            )
            .child(
                parts::section(
                    "Snippets",
                    Some("Say only these words, and you get the whole text".into()),
                    t,
                )
                .mt(px(14.)),
            )
            .child(self.render_snippet_form(Form::New, &page.new_snippet, t, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .pt(px(10.))
                    .children(snippets),
            );
        self.scrolling(self.title("Vocabulary", t, cx), body)
    }

    fn render_snippet_form(
        &self,
        which: Form,
        form: &SnippetForm,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let wrong = form.problem.is_some();
        let back = match which {
            Form::New => t.field,
            Form::Change => t.field_in_row(),
        };
        let name = field(t)
            .bg(back)
            .when(wrong, |s| s.border_color(t.danger))
            .child(
                Input::new(&form.name)
                    .aria_label("What you say")
                    .appearance(false),
            );
        // Round like the others would cut off the corners of a text.
        let text = field(t)
            .bg(back)
            .flex_1()
            .min_w_0()
            .h_auto()
            .py(px(4.))
            .rounded(px(21.))
            .child(
                Textarea::new(&form.text)
                    .aria_label("What you get")
                    .appearance(false),
            );
        let (id, words, look) = match which {
            Form::New => ("add-snippet", "Add", Look::Soft),
            Form::Change => ("save-snippet", "Save", Look::Main),
        };
        let save = button(id, look, Fit::Large, t)
            .child(parts::label(words))
            .on_click(cx.listener(move |this, _, window, cx| this.save_snippet(which, window, cx)));
        let cancel = (which == Form::Change).then(|| {
            button("cancel-snippet", Look::Plain, Fit::Large, t)
                .child(parts::label("Cancel"))
                .on_click(cx.listener(|this, _, window, cx| this.stop_changing(window, cx)))
        });
        div()
            .key_context("Snippet")
            .flex()
            .flex_col()
            .w_full()
            .gap(px(8.))
            .child(name)
            .child(
                div().flex().items_end().gap(px(8.)).child(text).child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .gap(px(4.))
                        .children(cancel)
                        .child(save),
                ),
            )
            .children(form.problem.map(|p| text_below(p, t)))
    }

    fn snippet_row(&self, n: usize, snippet: &Snippet, t: &Theme, cx: &mut Context<Self>) -> Div {
        let (old, gone) = (snippet.clone(), snippet.clone());
        let mut lines: Vec<_> = snippet.text.lines().take(5).map(str::to_owned).collect();
        if lines.len() == 5 {
            lines.truncate(3);
            lines.push("…".into());
        }
        let lines = lines.into_iter().map(|line| {
            // An empty one is as high as the others.
            let line = if line.is_empty() { " ".into() } else { line };
            text(line, 13.)
                .line_height(px(18.))
                .truncate()
                .text_color(t.ink_2)
        });
        parts::row(t)
            .pr(px(12.))
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(bold(snippet.name.clone(), 15.).truncate())
                    .children(lines),
            )
            .child(
                button(("edit-snippet", n), Look::Plain, Fit::Small, t)
                    .aria_label(format!("Edit {}", snippet.name))
                    .child("Edit")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.change_snippet(&old, window, cx);
                    })),
            )
            .child(
                parts::icon_button(
                    ("delete-snippet", n),
                    Icon::Delete,
                    format!("Delete {}", snippet.name),
                    t,
                )
                .on_click(cx.listener(move |this, _, _, cx| this.delete_snippet(&gone, cx))),
            )
    }

    fn word_pill(&self, word: &str, t: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let gone = word.to_owned();
        div()
            .flex()
            .items_center()
            .gap(px(2.))
            .h(px(40.))
            .max_w_full()
            .pl(px(16.))
            .pr(px(3.))
            .rounded_full()
            .bg(t.raised)
            .child(bold(word.to_owned(), 15.).min_w_0().truncate())
            .child(
                parts::icon_button(
                    SharedString::from(format!("delete-word-{word}")),
                    Icon::Close,
                    format!("Delete {word}"),
                    t,
                )
                .on_click(cx.listener(move |this, _, _, cx| this.delete_word(&gone, cx))),
            )
    }

    fn replacement_row(
        &self,
        n: usize,
        replacement: &Replacement,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let gone = replacement.clone();
        let side = |words: &str| bold(words.to_owned(), 15.).flex_1().min_w_0();
        parts::row(t)
            .pr(px(12.))
            .child(side(&replacement.from).text_color(t.ink_2))
            .child(icon(Icon::Becomes, 20.).text_color(t.ink_3))
            .child(side(&replacement.to))
            .child(
                parts::icon_button(
                    ("delete-replacement", n),
                    Icon::Delete,
                    format!("Delete {}", replacement.from),
                    t,
                )
                .on_click(cx.listener(move |this, _, _, cx| this.delete_replacement(&gone, cx))),
            )
    }
}

#[cfg(test)]
mod tests {
    // Not everything: gpui has a `test` of its own.
    use super::{Vocabulary, hint, put_back};

    #[test]
    fn only_words_that_need_a_replacement_get_a_hint() {
        let hint = |terms: &[&str]| {
            hint(&Vocabulary {
                terms: terms.iter().map(|t| (*t).to_owned()).collect(),
                ..Vocabulary::default()
            })
        };
        let says = |terms: &[&str], words: &str| {
            let hint = hint(terms).unwrap();
            assert!(hint.contains(&format!("misheard {words}. ")), "{hint}");
        };
        assert_eq!(hint(&[]), None);
        assert_eq!(hint(&["Hyprland"]), None);
        says(&["Hyprland", "GUI"], "“GUI”");
        says(&["GUI", "VS Code"], "“VS Code” and “GUI”");
        says(&["a", "b", "c"], "“c”, “b” and “a”");
        says(&["a", "b", "c", "d", "e"], "“e”, “d”, “c” and 2 more");
    }

    #[test]
    fn a_word_with_a_replacement_gets_no_hint() {
        let mut vocabulary = Vocabulary::default();
        vocabulary.teach("GUI").unwrap();
        assert!(hint(&vocabulary).is_some());
        vocabulary.replace("squi", "GUI").unwrap();
        assert_eq!(hint(&vocabulary), None);
    }

    #[test]
    fn a_deleted_word_goes_back_to_its_place() {
        let mut words = vec!["a", "c"];
        put_back(&mut words, 1, "b");
        assert_eq!(words, ["a", "b", "c"]);
        // Meanwhile, others were deleted, or a phone added it again.
        put_back(&mut words, 9, "d");
        put_back(&mut words, 0, "d");
        assert_eq!(words, ["a", "b", "c", "d"]);
    }
}
