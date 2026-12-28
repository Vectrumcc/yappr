//! Choosing any combination of keys: by pressing it, or by typing its name.
//!
//! Combinations the desktop already uses never reach this window, which is
//! why there are two ways.

use super::{
    main_window::Main,
    menu::{Close, Item, Next, Previous},
    parts::{self, Fit, Look, button, field, heading, text},
    theme::{Theme, theme},
};
use component::input::{Input, InputEvent, InputState};
use gpui_kit::{prelude::*, *};
use yappr_core::{
    combination::{Combination, Modifiers, Odd, Pressed},
    settings::Dictation,
    shortcuts::KEYS,
};

/// What the keys are for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Talk,
    Cancel,
}

pub struct Picker {
    purpose: Purpose,
    found: Option<Combination>,
    typed: bool,
    problem: Option<String>,
    /// The last key was an accent, which changes what the next one types.
    after_accent: bool,
    input: Entity<InputState>,
    /// The whole card, and the part that listens for keys.
    card: FocusHandle,
    keys: FocusHandle,
    before: Option<FocusHandle>,
    _listening: [Subscription; 2],
}

fn held(modifiers: gpui_kit::Modifiers) -> Modifiers {
    Modifiers {
        logo: modifiers.platform,
        ctrl: modifiers.control,
        alt: modifiers.alt,
        shift: modifiers.shift,
    }
}

/// These move around in the card, unless something is held with them.
fn is_for_the_card(key: &str, held: Modifiers) -> bool {
    let shift_only = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    match key {
        "escape" => held == Modifiers::default(),
        "tab" => held == Modifiers::default() || held == shift_only,
        _ => false,
    }
}

fn choose(dictation: &mut Dictation, purpose: Purpose, keys: &Combination) {
    match purpose {
        Purpose::Talk => {
            dictation.key = keys.to_string();
            // One combination can't do both. The usual one cancels then.
            dictation.cancel_key.take_if(|c| *c == dictation.key);
        }
        Purpose::Cancel => dictation.cancel_key = Some(keys.to_string()),
    }
}

fn friendly(key: &str) -> String {
    Combination::parse(key).map_or_else(|_| key.to_owned(), |k| k.friendly())
}

impl Main {
    /// The key to talk with, for people. GNOME may have given Yappr another one.
    pub fn key(&self) -> String {
        friendly(self.view.key())
    }

    pub fn cancel_key(&self) -> String {
        friendly(&self.view.cancel_key())
    }

    /// The usual keys, and a way to any other.
    pub fn open_keys(&mut self, spot: &str, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.view.settings.dictation.combination();
        let mut items: Vec<_> = KEYS
            .iter()
            .filter_map(|key| Combination::parse(key).ok())
            .map(|key| {
                let chosen = key == now;
                Item::new(key.friendly(), move |this, _, _| {
                    let key = key.clone();
                    this.change(move |s| choose(&mut s.dictation, Purpose::Talk, &key));
                })
                .chosen(chosen)
            })
            .collect();
        if !items.iter().any(|i| i.chosen) {
            items.push(Item::new(now.friendly(), |_, _, _| {}).chosen(true));
        }
        items.push(Item::new("Any other keys", |this, window, cx| {
            this.open_picker(Purpose::Talk, window, cx);
        }));
        let place = self.spots.below(spot);
        self.open_menu(place, 280., None, items, window, cx);
    }

    pub fn open_cancel_keys(&mut self, spot: &str, window: &mut Window, cx: &mut Context<Self>) {
        let dictation = &self.view.settings.dictation;
        let (now, usual) = (
            dictation.cancel_combination(),
            dictation.combination().default_cancel(),
        );
        let mut items = vec![
            Item::new(usual.friendly(), |this, _, _| {
                this.change(|s| s.dictation.cancel_key = None);
            })
            .chosen(now == usual),
        ];
        if now != usual {
            items.push(Item::new(now.friendly(), |_, _, _| {}).chosen(true));
        }
        items.push(Item::new("Any other keys", |this, window, cx| {
            this.open_picker(Purpose::Cancel, window, cx);
        }));
        let place = self.spots.below(spot);
        self.open_menu(place, 280., None, items, window, cx);
    }

    fn open_picker(&mut self, purpose: Purpose, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Super + Ctrl + Space"));
        let typing = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => this.use_picked(window, cx),
            InputEvent::Change => this.typed_keys(cx),
            _ => {}
        });
        let this = cx.weak_entity();
        // Before anything else gets them, or Tab and the like would do what
        // they always do.
        let pressing = cx.intercept_keystrokes(move |event, window, cx| {
            let taken = this.update(cx, |this, cx| {
                this.pressed_keys(&event.keystroke, window, cx)
            });
            if taken.unwrap_or(false) {
                cx.stop_propagation();
            }
        });
        let keys = cx.focus_handle();
        self.picker = Some(Picker {
            purpose,
            found: None,
            typed: false,
            problem: None,
            after_accent: false,
            input,
            card: cx.focus_handle(),
            keys: keys.clone(),
            before: window.focused(cx),
            _listening: [typing, pressing],
        });
        window.focus(&keys, cx);
        cx.notify();
    }

    fn close_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(picker) = self.picker.take() {
            if let Some(before) = picker.before {
                window.focus(&before, cx);
            }
            cx.notify();
        }
    }

    /// Whether the picker wanted that key.
    fn pressed_keys(
        &mut self,
        stroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // GPUI leaves Shift out of some keys, but not out of this.
        let modifiers = held(window.modifiers());
        let Some(picker) = &mut self.picker else {
            return false;
        };
        if !picker.keys.is_focused(window) || is_for_the_card(&stroke.key, modifiers) {
            return false;
        }
        if stroke.key == "enter" && modifiers == Modifiers::default() {
            self.use_picked(window, cx);
            return true;
        }
        let types = stroke.key_char.as_deref();
        let after_accent = std::mem::take(&mut picker.after_accent);
        let found = if after_accent && types.is_some_and(|t| !t.is_ascii()) {
            Err(Odd::Accent)
        } else {
            Combination::from_press(Pressed {
                modifiers,
                key: &stroke.key,
                types,
            })
        };
        picker.after_accent = found == Err(Odd::Accent) && !after_accent
            || found.as_ref().is_ok_and(|c| c.key().starts_with("dead_"));
        self.picked(found, false);
        // What was pressed is what was meant, unless there's something to say.
        let clear = self
            .picker
            .as_ref()
            .is_some_and(|p| p.found.is_some() && self.remarks(p).is_empty());
        if clear {
            self.use_picked(window, cx);
        }
        cx.notify();
        true
    }

    fn typed_keys(&mut self, cx: &mut Context<Self>) {
        let Some(picker) = &self.picker else { return };
        let words = picker.input.read(cx).value();
        self.picked(Combination::parse(&words), true);
        cx.notify();
    }

    fn picked(&mut self, found: Result<Combination, Odd>, typed: bool) {
        let talk = self.view.settings.dictation.combination();
        let Some(picker) = &mut self.picker else {
            return;
        };
        picker.typed = typed;
        (picker.found, picker.problem) = match found {
            Ok(keys) if picker.purpose == Purpose::Cancel && keys == talk => (
                None,
                Some("You already talk with that. Take another one".into()),
            ),
            Ok(keys) => (Some(keys), None),
            Err(Odd::Nothing) => (None, None),
            Err(odd) => (None, Some(odd.explain())),
        };
    }

    /// What to know before using the keys that were found.
    fn remarks(&self, picker: &Picker) -> Vec<String> {
        let Some(keys) = &picker.found else {
            return Vec::new();
        };
        let press = match picker.purpose {
            Purpose::Talk => self.view.settings.dictation.press,
            Purpose::Cancel => yappr_core::settings::Press::Once,
        };
        let mut remarks: Vec<_> = keys.warning(press).into_iter().collect();
        if let Some(what) = self.omarchy.uses(keys) {
            remarks.push(format!(
                "Omarchy uses this for “{what}”. The lines to copy turn that off."
            ));
        }
        let digit = keys.key().len() == 1 && keys.key().starts_with(|c: char| c.is_ascii_digit());
        if !picker.typed && digit {
            let key = keys.key();
            remarks.push(format!(
                "If that was on the number pad, type Num {key} instead."
            ));
        }
        if picker.typed && keys.is_often_renamed() {
            remarks.push(
                "Many keyboards call that key something else. If you can, press it here instead."
                    .into(),
            );
        }
        remarks
    }

    fn use_picked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = &self.picker else { return };
        let (Some(keys), purpose) = (picker.found.clone(), picker.purpose) else {
            return;
        };
        self.close_picker(window, cx);
        self.change(move |s| choose(&mut s.dictation, purpose, &keys));
        self.wait_for_new_key();
        // On GNOME there are none.
        if self.view.gnome.is_none() {
            self.toast("Now copy the new lines", None, cx);
        }
    }

    /// Tab stays inside the card.
    fn tab_in_picker(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.picker.as_ref().map(|p| p.card.clone()) else {
            return;
        };
        // At most once around everything there is.
        for _ in 0..200 {
            if forward {
                window.focus_next(cx);
            } else {
                window.focus_prev(cx);
            }
            if card.contains_focused(window, cx) && !card.is_focused(window) {
                break;
            }
        }
    }

    pub fn render_picker(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let picker = self.picker.as_ref()?;
        let t = theme(cx);
        let remarks = self.remarks(picker);
        let title = match picker.purpose {
            Purpose::Talk => "Press the keys you want",
            Purpose::Cancel => "Press the keys that cancel",
        };
        let buttons = div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .mt(px(24.))
            .child(
                button("keep-keys", Look::Plain, Fit::Large, &t)
                    .child("Cancel")
                    .on_click(cx.listener(|this, _, window, cx| this.close_picker(window, cx))),
            )
            .child(
                parts::faded(
                    button("use-keys", Look::Main, Fit::Large, &t),
                    picker.found.is_none(),
                )
                .child(if remarks.is_empty() {
                    "Use it"
                } else {
                    "Use it anyway"
                })
                .on_click(cx.listener(|this, _, window, cx| this.use_picked(window, cx))),
            );
        let problem = picker.problem.clone().map(|p| (p, t.danger));
        let notes = problem
            .into_iter()
            .chain(remarks.into_iter().map(|r| (r, t.ink)))
            .map(|(words, ink)| text(words, 14.).mt(px(12.)).text_color(ink));
        let card = div()
            .id("picker")
            .role(Role::Dialog)
            .aria_label(title)
            .track_focus(&picker.card)
            .tab_group()
            .on_action(cx.listener(|this, _: &Close, window, cx| this.close_picker(window, cx)))
            .on_action(cx.listener(|this, _: &Next, window, cx| {
                this.tab_in_picker(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Previous, window, cx| {
                this.tab_in_picker(false, window, cx);
            }))
            .on_modifiers_changed(cx.listener(|_, _, _, cx| cx.notify()))
            .on_mouse_down_out(cx.listener(|this, _, window, cx| this.close_picker(window, cx)))
            .flex()
            .flex_col()
            .w(px(500.))
            .p(px(30.))
            .rounded(px(32.))
            .bg(t.raised)
            .child(heading(title, 26.).text_color(t.ink))
            .child(picker.pressed_box(window, &t))
            .child(
                text(
                    "Nothing happens? Your desktop already uses them. Type them:",
                    14.,
                )
                .mt(px(16.))
                .text_color(t.ink_2),
            )
            .child(
                field(&t)
                    .mt(px(8.))
                    .bg(t.field_in_row())
                    .child(Input::new(&picker.input).appearance(false)),
            )
            .children(notes)
            .child(buttons);
        let scrim = div()
            .id("picker-scrim")
            .occlude()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(t.canvas.opacity(0.72))
            .child(card);
        Some(deferred(div().absolute().inset_0().child(scrim)).with_priority(2))
    }
}

impl Picker {
    /// Where the keys show up while they're held.
    fn pressed_box(&self, window: &Window, t: &Theme) -> impl IntoElement + use<> {
        let listening = self.keys.is_focused(window);
        let held = held(window.modifiers()).friendly();
        let (words, ink) = match &self.found {
            _ if listening && !held.is_empty() => (format!("{held} + …"), t.ink),
            Some(keys) => (keys.friendly(), t.ink),
            None if listening => ("Listening for keys".into(), t.ink_3),
            None => ("Click here to press them".into(), t.ink_3),
        };
        parts::with_ring(div().id("pressed-keys"), t)
            .track_focus(&self.keys)
            .when(listening, |s| s.border_color(t.accent_ink))
            .flex()
            .items_center()
            .justify_center()
            .mt(px(18.))
            .min_h(px(92.))
            .px(px(20.))
            .py(px(12.))
            .rounded(px(24.))
            .bg(t.field_in_row())
            .cursor_pointer()
            .child(heading(words, 24.).text_center().text_color(ink))
    }
}

#[cfg(test)]
mod tests {
    // Not everything: GPUI has a `test` of its own.
    use super::{Purpose, choose, is_for_the_card};
    use yappr_core::{
        combination::{Combination, Modifiers},
        settings::Dictation,
    };

    fn keys(text: &str) -> Combination {
        Combination::parse(text).unwrap()
    }

    #[test]
    fn talking_with_the_cancel_keys_gives_cancelling_its_usual_ones_back() {
        let mut d = Dictation::default();
        choose(&mut d, Purpose::Cancel, &keys("Super + Escape"));
        assert_eq!(d.cancel_key.as_deref(), Some("SUPER + Escape"));
        choose(&mut d, Purpose::Talk, &keys("super+ctrl+space"));
        assert_eq!(d.key, "SUPER + CTRL + space");
        assert_eq!(d.cancel_key.as_deref(), Some("SUPER + Escape"));
        choose(&mut d, Purpose::Talk, &keys("Super + Escape"));
        assert_eq!(d.cancel_key, None);
    }

    #[test]
    fn the_keyboard_can_leave_the_card() {
        let none = Modifiers::default();
        let ctrl = Modifiers { ctrl: true, ..none };
        let shift = Modifiers {
            shift: true,
            ..none
        };
        for key in ["escape", "tab"] {
            assert!(is_for_the_card(key, none));
            assert!(!is_for_the_card(key, ctrl), "Ctrl and {key} can be chosen");
        }
        assert!(is_for_the_card("tab", shift));
        assert!(!is_for_the_card("space", none));
    }
}
