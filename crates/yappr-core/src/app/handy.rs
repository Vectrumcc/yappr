//! Moving in from Handy, as far as the hub is concerned.

use super::{Event, Hub, spawn};
use crate::{
    catalog::catalog,
    download::Stop,
    handy::{self, NewSettings, Outcome, Stage},
    paths::write_private,
    recorder,
    settings::unused_name,
};
use anyhow::{Context, Result};
use std::fs;

impl Hub {
    pub(super) fn take_over(&mut self, with_settings: bool) {
        if self.moving_in.is_some() {
            return;
        }
        let stop = Stop::default();
        self.moving_in = Some(stop.clone());
        self.view.handy.stage = Stage::Running(0);
        let (events, places, store, real) = (
            self.events.clone(),
            self.handy.clone(),
            self.store.clone(),
            self.real,
        );
        spawn("handy", move || {
            let devices = || {
                if real {
                    recorder::devices()
                } else {
                    Vec::new()
                }
            };
            let outcome = handy::take_over(
                &places,
                catalog(),
                &store,
                with_settings,
                devices,
                &stop,
                &mut |percent| {
                    let _ = events.send(Event::MovingIn(percent));
                },
            );
            let _ = events.send(Event::MovedIn(outcome.map(Box::new)));
        });
    }

    pub(super) fn stop_taking_over(&mut self) {
        if let Some(stop) = &self.moving_in {
            stop.stop();
        }
    }

    pub(super) fn moving_in(&mut self, percent: u32) {
        if self.moving_in.is_some() {
            self.view.handy.stage = Stage::Running(percent);
        }
    }

    pub(super) fn moved_in(&mut self, outcome: Option<Box<Outcome>>) {
        let stopped = self.moving_in.take().is_none_or(|s| s.is_stopped());
        self.list_models();
        let installed = self.view.installed.clone();
        if let Some(found) = &mut self.view.handy.found {
            found.models.retain(|m| !installed.contains(m));
        }
        let Some(mut outcome) = outcome.filter(|_| !stopped) else {
            self.view.handy.stage = Stage::Idle;
            return;
        };
        for model in &outcome.report.models {
            self.worker.measure(model.clone());
        }
        if let Some(new) = outcome.settings {
            match self.take_settings(&new) {
                Ok(()) => outcome.report.settings = new.list(),
                Err(e) => {
                    log::error!("Handy's settings aren't taken over: {e:#}");
                    let words =
                        "Your settings stayed as they were, because they couldn’t be backed up.";
                    outcome.report.left.insert(0, words.into());
                }
            }
        }
        // Someone without a model gets to use one right away.
        if !self.view.works_alone()
            && let Some(model) = outcome.report.models.first()
        {
            self.use_model(model);
        }
        self.view.handy.stage = Stage::Done(outcome.report);
    }

    fn take_settings(&mut self, new: &NewSettings) -> Result<()> {
        // During the first questions there is nothing worth keeping yet.
        if self.view.settings.setup_done {
            let path = self.paths.settings();
            let now = fs::read(&path).context("the settings can't be read")?;
            write_private(&unused_name(&path, "before-handy"), &now)?;
        }
        let change = new.clone();
        self.change(Box::new(move |s| change.apply(s)));
        if let Some(model) = new.model() {
            self.use_model(model);
        }
        Ok(())
    }
}
