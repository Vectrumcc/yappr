//! What looks different on GNOME: the key comes from GNOME itself, and Yappr
//! has to be allowed to write into other apps. Everything here only asks;
//! GNOME's settings are never changed.

use super::{
    main_window::{Main, Page},
    parts::{self, Face, Fit, Look, button, heading, icon, text},
    setup::steps,
    theme::Theme,
};
use gpui_kit::{prelude::*, *};
use yappr_core::{
    app::Do,
    gnome::{SHOW_FIELDS, Shortcut, State, Typing},
    settings::Press,
};

/// How to do it without GNOME's help. Letting go of the key can't be noticed
/// that way.
const BY_HAND: [&str; 3] = [
    "Open Keyboard in GNOME’s Settings",
    "Under Custom Shortcuts, add this command",
    "Press it once to start and once to stop",
];
const TOGGLE: &str = "yappr toggle";
const CANCEL: &str = "yappr cancel";

impl Main {
    /// Looks again while a page is open that shows what GNOME allows.
    pub fn watch_gnome(&self) {
        let shown = self.setup.is_some() || self.page == Page::Settings;
        if shown && self.view.gnome.is_some() {
            self.core.act(Do::LookAtGnome);
        }
    }

    fn ask_gnome(&self, label: &'static str, fit: Fit, look: Look, t: &Theme) -> Stateful<Div> {
        let core = self.core.clone();
        button("ask-gnome", look, fit, t)
            .child(parts::label(label))
            .on_click(move |_, _, _| core.act(Do::SetUpKey))
    }

    /// The question about the key, during setup.
    pub fn gnome_key_question(
        &mut self,
        gnome: &State,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> (AnyElement, Vec<AnyElement>) {
        let key = self.key();
        let by_hand = matches!(gnome.shortcut, Shortcut::Missing | Shortcut::Refused);
        let (title, line) = match &gnome.shortcut {
            Shortcut::On { .. } => (
                "Now press it",
                match self.view.press() {
                    Press::Hold => format!("Hold {key} for a moment, then let go."),
                    Press::Once => format!("Press {key} once."),
                },
            ),
            Shortcut::Missing => (
                "Add your key, then press it",
                "This GNOME can’t give Yappr a key by itself.".into(),
            ),
            Shortcut::Refused => (
                "Add your key, then press it",
                "GNOME didn’t give Yappr the key. You can ask again, or add it yourself.".into(),
            ),
            Shortcut::Asking => (
                "Say yes to GNOME",
                "Its question is on your screen. You can pick another key there.".into(),
            ),
            Shortcut::Looking | Shortcut::Off => (
                "Ask GNOME for your key",
                "GNOME wants to know if that’s okay. You can pick another key there.".into(),
            ),
        };
        let cap = div()
            .flex()
            .items_center()
            .justify_center()
            .h(px(112.))
            .min_w(px(112.))
            .px(px(24.))
            .rounded(px(32.))
            .bg(t.raised)
            .child(heading(key, 36.));
        let body = div()
            .flex()
            .flex_col()
            .items_center()
            .when(!by_hand, |s| s.child(cap))
            .when(by_hand, |s| s.child(parts::face(Face::Calm, 96.)))
            .child(self.title_and_line(title, Some(line), t))
            .when(by_hand, |s| {
                s.child(steps(BY_HAND, 500., t)).child(
                    self.code_line("key", TOGGLE, false, t, cx)
                        .mt(px(14.))
                        .w(px(500.)),
                )
            })
            .when(gnome.shortcut == Shortcut::Off, |s| {
                s.child(div().mt(px(32.)).child(self.ask_gnome(
                    "Ask GNOME",
                    Fit::Huge,
                    Look::Main,
                    t,
                )))
            });
        let mut buttons = Vec::new();
        if gnome.shortcut == Shortcut::Refused {
            let again = self.ask_gnome("Ask again", Fit::Large, Look::Plain, t);
            buttons.push(again.into_any_element());
        }
        if matches!(gnome.shortcut, Shortcut::Off | Shortcut::Refused) {
            let other = button("other-key", Look::Plain, Fit::Large, t)
                .relative()
                .child(self.spots.mark("other-key"))
                .child(parts::label("Other key"))
                .on_click(
                    cx.listener(|this, _, window, cx| this.open_keys("other-key", window, cx)),
                );
            buttons.push(other.into_any_element());
        }
        let later = self
            .next_button("Do it later", Look::Soft, t)
            .on_click(cx.listener(|this, _, _, cx| this.leave_key_for_later(cx)));
        buttons.push(later.into_any_element());
        (body.into_any_element(), buttons)
    }

    /// The page about the key.
    pub fn render_gnome_shortcuts(
        &mut self,
        gnome: &State,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let v = self.view.clone();
        let k = v.keys;
        let by_hand = matches!(gnome.shortcut, Shortcut::Missing | Shortcut::Refused);
        let works = |on: bool| {
            on.then(|| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(parts::dot(t.live))
                    .child(text("It works", 13.).text_color(t.ink))
            })
        };
        let below = match &gnome.shortcut {
            Shortcut::On {
                can_change: true, ..
            } => "GNOME watches it for Yappr",
            Shortcut::On { .. } => "To change it, look for Yappr under Apps in GNOME’s Settings",
            Shortcut::Asking => "GNOME’s question is on your screen",
            Shortcut::Refused => "GNOME didn’t give it to Yappr. Ask again, or add it yourself",
            Shortcut::Missing => "This GNOME can’t give Yappr a key by itself",
            Shortcut::Looking => "One moment",
            Shortcut::Off => "GNOME asks you if Yappr may have it",
        };
        let words = |words: String| text(words, 14.).text_color(t.ink);
        let right = div().flex().flex_none().items_center().gap(px(10.));
        let right = match &gnome.shortcut {
            Shortcut::On { can_change, .. } => {
                right.child(words(self.key())).when(*can_change, |s| {
                    s.child(self.ask_gnome("Change", Fit::Small, Look::Soft, t))
                })
            }
            Shortcut::Off | Shortcut::Refused => right
                .child(
                    parts::dropdown("key", self.key(), true, t)
                        .relative()
                        .w(px(280.))
                        .child(self.spots.mark("key"))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.open_keys("key", window, cx)),
                        ),
                )
                .child(self.ask_gnome("Ask GNOME", Fit::Small, Look::Soft, t)),
            Shortcut::Looking | Shortcut::Asking | Shortcut::Missing => right,
        };
        let key = parts::row(t)
            .pr(px(14.))
            .child(parts::two_lines("Key", below, t))
            .child(right);
        let main = cx.entity();
        let press = v.settings.dictation.press;
        let how = parts::row(t)
            .pr(px(14.))
            .child(parts::two_lines(
                "How to talk",
                match press {
                    Press::Hold => "You speak while you hold the key",
                    Press::Once => "Press to start, press to stop. Good for long texts",
                },
                t,
            ))
            .children(works(match press {
                Press::Hold => k.start > 0 && k.stop > 0,
                Press::Once => k.toggle > 0,
            }))
            .child(parts::segments(
                "press",
                ["Holding", "Pressing"],
                press as usize,
                true,
                t,
                move |n, _, cx| {
                    let to = [Press::Hold, Press::Once][n];
                    main.read(cx).change(move |s| s.dictation.press = to);
                },
            ));
        let cancel = parts::row(t)
            .pr(px(14.))
            .child(parts::two_lines(
                "Key to cancel",
                "Throws the recording away",
                t,
            ))
            .children(works(k.cancel > 0));
        // GNOME is asked for both at once, and from then on it owns them.
        let cancel = if gnome.shortcut == Shortcut::Off {
            cancel.child(
                parts::dropdown("cancel-key", self.cancel_key(), true, t)
                    .relative()
                    .w(px(280.))
                    .child(self.spots.mark("cancel-key"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_cancel_keys("cancel-key", window, cx);
                    })),
            )
        } else {
            cancel.child(words(self.cancel_key()))
        };
        let manual = |this: &Self, cx: &mut Context<Self>| {
            let part = |title: &'static str, note: &'static str, on: bool| {
                parts::section(title, Some(note.into()), t)
                    .mt(px(14.))
                    .child(div().flex_1())
                    .children(works(on))
            };
            div()
                .flex()
                .flex_col()
                .child(part(
                    "Adding it yourself",
                    "In GNOME’s Settings: Keyboard, then Custom Shortcuts",
                    k.toggle > 0,
                ))
                .child(this.code_line("once", TOGGLE, false, t, cx))
                .child(part("Cancel", "Throws the recording away", k.cancel > 0))
                .child(this.code_line("cancel", CANCEL, false, t, cx))
        };
        let body = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(key)
            .when(!by_hand, |s| s.child(how).child(cancel))
            .when(by_hand, |s| s.child(manual(self, cx)));
        self.scrolling(self.title("Shortcuts", t, cx), body)
    }

    /// Rows for Settings: what Yappr may do in other apps.
    pub fn gnome_rows(&self, t: &Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(gnome) = &self.view.gnome else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        if gnome.fields == Some(false) {
            let row = parts::row(t)
                .pr(px(14.))
                .child(parts::two_lines(
                    "Text fields are hidden",
                    "Run this line in a terminal and Yappr can write into them. Then reopen your apps",
                    t,
                ))
                .child(
                    button("copy-show-fields", Look::Soft, Fit::Small, t)
                        .child(icon(parts::Icon::Copy, 18.))
                        .child(parts::label("Copy the line"))
                        .on_click(cx.listener(|this, _, _, cx| this.copy(SHOW_FIELDS, cx))),
                );
            rows.push(row.into_any_element());
        }
        let below = match gnome.typing {
            Typing::Looking | Typing::Missing => return rows,
            Typing::Allowed => "For apps whose text fields Yappr can’t reach",
            Typing::Asking => "GNOME’s question is on your screen",
            Typing::NotAsked | Typing::Refused => {
                "For apps whose text fields Yappr can’t reach. GNOME asks you if that’s okay"
            }
        };
        let row = parts::row(t)
            .pr(px(14.))
            .child(parts::two_lines("Pasting with the keyboard", below, t))
            .children((gnome.typing == Typing::Allowed).then(|| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(parts::dot(t.live))
                    .child(text("Allowed", 13.).text_color(t.ink))
            }))
            .children(
                matches!(gnome.typing, Typing::NotAsked | Typing::Refused).then(|| {
                    button("allow-typing", Look::Soft, Fit::Small, t)
                        .child(parts::label("Allow"))
                        .on_click(cx.listener(|this, _, _, _| this.core.act(Do::AllowTyping)))
                }),
            );
        rows.push(row.into_any_element());
        rows
    }
}
