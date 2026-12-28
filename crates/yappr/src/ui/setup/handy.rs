//! The question for people who come from Handy.

use super::*;
use crate::ui::handy::{offer, report};
use yappr_core::handy::Stage;

impl Main {
    pub(super) fn handy_question(
        &mut self,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> (AnyElement, Vec<AnyElement>) {
        let handy = self.view.handy.clone();
        let column = || div().flex().flex_col().items_center();
        match &handy.stage {
            Stage::Idle => {
                let found = handy.found.unwrap_or_default();
                let with_settings = found.settings;
                let line = format!(
                    "Yappr can take over {}. Handy stays as it is.",
                    offer(&found)
                );
                let yes = if found.models.is_empty() {
                    "You can still change\neverything later"
                } else {
                    "Saves you a download"
                };
                let body = column()
                    .child(self.speaker(Face::Logo, "Oh, you know Handy!".into(), t, cx))
                    .child(self.title_and_line("Want to bring your things?", Some(line), t))
                    .child(
                        div()
                            .flex()
                            .gap(px(12.))
                            .mt(px(32.))
                            .child(self.choice(
                                "handy-yes",
                                Icon::Check,
                                true,
                                "Yes, bring them".into(),
                                yes.into(),
                                false,
                                t,
                                cx,
                                move |this, _| {
                                    this.core.act(Do::TakeOver {
                                        settings: with_settings,
                                    })
                                },
                            ))
                            .child(self.choice(
                                "handy-no",
                                Icon::Forward,
                                false,
                                "No, start fresh".into(),
                                "It’s in Settings if you\nchange your mind".into(),
                                false,
                                t,
                                cx,
                                |this, cx| this.go_on(|_| {}, cx),
                            )),
                    );
                (body.into_any_element(), Vec::new())
            }
            Stage::Running(percent) => {
                let body = column()
                    .child(self.speaker(Face::Calm, "Careful, heavy boxes!".into(), t, cx))
                    .child(self.title_and_line(
                        "Moving in",
                        Some("Big models take a moment.".into()),
                        t,
                    ))
                    .child(parts::progress(*percent, Some(500.), 28., t.field, t).mt(px(28.)))
                    .child(
                        text(format!("{percent}%"), 14.)
                            .mt(px(10.))
                            .text_color(t.ink_2),
                    );
                let stop = self
                    .next_button("Cancel", Look::Soft, t)
                    .on_click(cx.listener(|this, _, _, _| this.core.act(Do::StopTakingOver)));
                (body.into_any_element(), vec![stop.into_any_element()])
            }
            Stage::Done(done) => {
                let (which, words, title) = if done.taken().is_empty() {
                    (Face::Upset, "Hm, that’s all empty.", "Nothing came along")
                } else {
                    (Face::Logo, "Feels like home!", "Here’s what came along")
                };
                let body = column()
                    .child(self.speaker(which, words.into(), t, cx))
                    .child(self.title_and_line(title, None, t))
                    .child(report(done, t).mt(px(28.)).w(px(560.)));
                let next = self
                    .next_button("Continue", Look::Main, t)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let greeting = greeting(&this.view.settings.languages);
                        if let Some(setup) = &mut this.setup {
                            setup.greeting = greeting;
                        }
                        this.go_on(|_| {}, cx);
                    }));
                (body.into_any_element(), vec![next.into_any_element()])
            }
        }
    }
}
