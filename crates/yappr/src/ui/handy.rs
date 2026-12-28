//! Moving in from Handy, in Settings.

use super::{
    main_window::Main,
    menu::{Choice, act},
    parts::{self, Fit, Icon, Look, button, icon, text},
    theme::Theme,
};
use gpui_kit::{prelude::*, *};
use yappr_core::{
    app::Do,
    handy::{Found, Report, Stage},
};

/// "your settings and 2 models"
pub fn offer(found: &Found) -> String {
    let models = match found.models.len() {
        0 => None,
        1 => Some("a model".to_owned()),
        n => Some(format!("{n} models")),
    };
    match (found.settings, models) {
        (true, Some(models)) => format!("your settings and {models}"),
        (false, Some(models)) => models,
        (_, None) => "your settings".into(),
    }
}

/// What came along and what didn't.
pub fn report(report: &Report, t: &Theme) -> Div {
    let line = |symbol: Icon, ink: Hsla, soft: Hsla, words: String| {
        div()
            .flex()
            .gap(px(11.))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(22.))
                    .rounded_full()
                    .bg(soft)
                    .text_color(ink)
                    .child(icon(symbol, 16.)),
            )
            .child(
                text(words, 14.)
                    .flex_1()
                    .min_w_0()
                    .line_height(px(22.))
                    .text_color(t.ink),
            )
    };
    let taken = report.taken();
    let nothing = taken.is_empty() && report.left.is_empty();
    div()
        .flex()
        .flex_col()
        .gap(px(9.))
        .p(px(20.))
        .rounded(px(24.))
        .bg(t.raised)
        .children(
            taken
                .into_iter()
                .map(|words| line(Icon::Check, t.live, t.live_soft, words)),
        )
        .children(
            report
                .left
                .iter()
                .map(|words| line(Icon::Forward, t.ring, t.ring_soft, words.clone())),
        )
        .when(nothing, |s| {
            s.child(text("There was nothing to bring over.", 14.).text_color(t.ink_2))
        })
}

impl Main {
    /// Whether Handy has something that Yappr can use.
    pub fn handy_has_something(&self) -> bool {
        let found = self.view.handy.found.as_ref();
        found.is_some_and(|f| f.settings || !f.models.is_empty())
    }

    /// Only for people who have Handy.
    pub fn handy_rows(&self, t: &Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let handy = &self.view.handy;
        if !self.handy_has_something() && handy.stage == Stage::Idle {
            return Vec::new();
        }
        let below = match &handy.stage {
            Stage::Idle => {
                let found = handy.found.clone().unwrap_or_default();
                format!("Takes over {}. Handy stays as it is", offer(&found))
            }
            Stage::Running(_) => "Big models take a moment".into(),
            Stage::Done(_) => "Done. Handy is just as it was".into(),
        };
        let row = parts::row(t)
            .pr(px(14.))
            .child(parts::two_lines("Move in from Handy", below, t));
        let row = match &handy.stage {
            Stage::Running(percent) => row
                .child(parts::progress(
                    *percent,
                    Some(180.),
                    12.,
                    t.field_in_row(),
                    t,
                ))
                .child(
                    text(format!("{percent}%"), 13.)
                        .w(px(36.))
                        .text_right()
                        .text_color(t.ink_2),
                )
                .child(
                    button("stop-handy", Look::Soft, Fit::Small, t)
                        .child("Cancel")
                        .on_click(cx.listener(|this, _, _, _| this.core.act(Do::StopTakingOver))),
                ),
            stage if self.handy_has_something() => row.child(
                button("handy", Look::Soft, Fit::Small, t)
                    .child(if *stage == Stage::Idle {
                        "Take over"
                    } else {
                        "Do it again"
                    })
                    .on_click(cx.listener(|this, _, window, cx| this.ask_about_handy(window, cx))),
            ),
            _ => row,
        };
        let mut rows = vec![row.into_any_element()];
        if let Stage::Done(done) = &handy.stage {
            rows.push(report(done, t).into_any_element());
        }
        rows
    }

    fn ask_about_handy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let found = self.view.handy.found.clone().unwrap_or_default();
        if !found.settings {
            // Models don't replace anything.
            self.core.act(Do::TakeOver { settings: false });
            return;
        }
        let take = |label: &'static str, look: Look, settings: bool| Choice {
            label,
            look,
            act: act(move |this, _, _| this.core.act(Do::TakeOver { settings })),
        };
        let mut choices = vec![Choice {
            label: "Cancel",
            look: Look::Plain,
            act: act(|_, _, _| {}),
        }];
        if !found.models.is_empty() {
            choices.push(take("Only the models", Look::Soft, false));
        }
        choices.push(take("Take over", Look::Main, true));
        self.ask(
            "Move in from Handy?",
            "What you set in Handy replaces what is set here. Your own words are added. \
             Yappr keeps a copy of the settings you have now, and Handy stays as it is.",
            480.,
            choices,
            window,
            cx,
        );
    }
}
