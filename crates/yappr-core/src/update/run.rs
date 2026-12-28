//! One update of all my computers, from the click to the end. Decides only;
//! the app carries out the orders and reports back.

use super::Times;
use crate::{
    net::protocol::{Kind, Update, UpdateProblem},
    view::{Remote, Stage, Step, Updates, Updating},
};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

/// A computer still showing why the last attempt failed needs a moment to
/// notice the new one.
const OLD_NEWS: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Order {
    /// Ask this paired computer to update.
    Ask(String),
    /// Get the new version for this computer.
    Get,
    Restart,
}

/// What survives this computer's own restart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub version: Version,
    /// Others first, this one last.
    pub computers: Vec<Updating>,
}

#[derive(Debug, Clone)]
pub struct Run {
    pub plan: Plan,
    times: Times,
    /// Nobody clicked, so nobody needs a countdown.
    quiet: bool,
    asked: Option<Asked>,
    restart_at: Option<Instant>,
}

#[derive(Debug, Clone)]
struct Asked {
    at: Instant,
    /// When something last changed.
    news: Instant,
    before: Update,
    last: (bool, Update),
}

impl Run {
    pub fn new(plan: Plan, times: Times) -> Self {
        Self {
            plan,
            times,
            quiet: false,
            asked: None,
            restart_at: None,
        }
    }

    /// Only this computer, as soon as nobody needs it.
    pub fn quiet(version: Version, this: Updating, times: Times) -> Self {
        let plan = Plan {
            version,
            computers: vec![this],
        };
        Self {
            quiet: true,
            ..Self::new(plan, times)
        }
    }

    /// Tries again what didn't work.
    pub fn again(&self) -> Self {
        let mut plan = self.plan.clone();
        plan.computers.retain(|c| matches!(c.step, Step::Failed(_)));
        plan.computers.iter_mut().for_each(|c| c.step = Step::Next);
        Self::new(plan, self.times)
    }

    pub fn hurry(&mut self) {
        self.quiet = true;
    }

    pub fn this(&mut self) -> Option<&mut Updating> {
        self.plan.computers.iter_mut().find(|c| c.id.is_none())
    }

    pub fn is_over(&self) -> bool {
        self.current().is_none()
    }

    fn current(&self) -> Option<usize> {
        let open =
            |c: &Updating| matches!(c.step, Step::Next | Step::Working(_) | Step::Restarting);
        self.plan.computers.iter().position(open)
    }

    pub fn is_counting_down(&self) -> bool {
        self.restart_at.is_some()
    }

    /// Leaves this computer as it is for now.
    pub fn later(&mut self) {
        self.restart_at = None;
        self.plan.computers.retain(|c| c.id.is_some());
    }

    /// Moves on as far as possible. `here` says whether the new version is
    /// ready on this computer, and `busy` whether it can't restart now.
    pub fn go_on(
        &mut self,
        now: Instant,
        remotes: &[Remote],
        here: bool,
        busy: bool,
    ) -> Option<Order> {
        while let Some(index) = self.current() {
            let computer = &self.plan.computers[index];
            let Some(id) = computer.id.clone() else {
                return self.go_on_here(index, now, here, busy);
            };
            let Some(remote) = remotes.iter().find(|r| r.id == id) else {
                // Forgotten in the meantime.
                self.plan.computers.remove(index);
                self.asked = None;
                continue;
            };
            let before = computer.step;
            let step = self.look_at(remote, before, now);
            self.plan.computers[index].step = step;
            if matches!(step, Step::Next | Step::Working(_) | Step::Restarting) {
                return (before == Step::Next).then_some(Order::Ask(id));
            }
            self.asked = None;
        }
        None
    }

    fn look_at(&mut self, remote: &Remote, step: Step, now: Instant) -> Step {
        let connected = remote.is_connected();
        if connected && is_at_least(&remote.status.version, &self.plan.version) {
            return Step::Updated;
        }
        let update = &remote.status.update;
        let Some(asked) = &mut self.asked else {
            if !connected {
                return Step::Off;
            }
            self.asked = Some(Asked {
                at: now,
                news: now,
                before: update.clone(),
                last: (connected, update.clone()),
            });
            return Step::Working(0);
        };
        if asked.last != (connected, update.clone()) {
            asked.last = (connected, update.clone());
            asked.news = now;
        }
        let silent = now.duration_since(asked.news) > self.times.patience;
        if !connected {
            return match step {
                // It went to restart and never came back.
                Step::Restarting if silent => Step::Failed(UpdateProblem::DidntStart),
                _ if silent => Step::Failed(UpdateProblem::Connection),
                step => step,
            };
        }
        let target = self.plan.version.to_string();
        match update {
            Update::Failed { version, problem }
                if *version == target
                    && (*update != asked.before || now.duration_since(asked.at) > OLD_NEWS) =>
            {
                Step::Failed(*problem)
            }
            _ if silent => Step::Failed(UpdateProblem::Failed),
            Update::Downloading { percent, .. } => Step::Working(*percent),
            Update::Restarting { .. } => Step::Restarting,
            _ => step,
        }
    }

    fn go_on_here(&mut self, index: usize, now: Instant, here: bool, busy: bool) -> Option<Order> {
        let step = &mut self.plan.computers[index].step;
        if !here {
            return match step {
                Step::Next => {
                    *step = Step::Working(0);
                    Some(Order::Get)
                }
                _ => None,
            };
        }
        *step = Step::Restarting;
        if busy {
            // The countdown starts again afterwards.
            self.restart_at = None;
            return None;
        }
        if self.quiet {
            return Some(Order::Restart);
        }
        let countdown = self.times.countdown;
        let at = *self.restart_at.get_or_insert(now + countdown);
        (at <= now).then_some(Order::Restart)
    }

    pub fn show(&self, now: Instant) -> Updates {
        let stage = match self.current() {
            Some(index) => {
                let computer = &self.plan.computers[index];
                match (computer.step, self.restart_at) {
                    (Step::Restarting, Some(at)) if computer.id.is_none() => Stage::Restarting {
                        seconds: at.saturating_duration_since(now).as_secs_f32().ceil() as u32,
                    },
                    (step, _) => Stage::Running {
                        name: computer.name.clone(),
                        percent: match step {
                            Step::Working(percent) => percent,
                            Step::Restarting => 100,
                            _ => 0,
                        },
                    },
                }
            }
            None => over(&self.plan.computers),
        };
        Updates {
            version: self.plan.version.to_string(),
            stage,
            computers: self.plan.computers.clone(),
        }
    }

    /// What this computer tells those it serves.
    pub fn tell(&self) -> Update {
        let version = self.plan.version.to_string();
        let this = self.plan.computers.iter().find(|c| c.id.is_none());
        match this.map(|c| c.step) {
            Some(Step::Working(percent)) => Update::Downloading { version, percent },
            Some(Step::Restarting) => Update::Restarting { version },
            Some(Step::Failed(problem)) => Update::Failed { version, problem },
            _ => Update::None,
        }
    }
}

fn over(computers: &[Updating]) -> Stage {
    let any = |f: fn(&Step) -> bool| computers.iter().any(|c| f(&c.step));
    if any(|s| matches!(s, Step::Failed(_))) {
        Stage::Failed
    } else if any(|s| *s == Step::Updated) {
        Stage::Finished
    } else {
        Stage::None
    }
}

pub fn is_at_least(version: &str, wanted: &Version) -> bool {
    version.parse::<Version>().is_ok_and(|v| v >= *wanted)
}

pub fn computer(id: Option<&str>, name: &str, kind: Kind, step: Step) -> Updating {
    Updating {
        id: id.map(str::to_owned),
        name: name.to_owned(),
        kind,
        step,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::{
        client::Link,
        protocol::{About, Status},
    };

    fn remote(id: &str, link: Link, version: &str, update: Update) -> Remote {
        Remote {
            id: id.into(),
            link,
            about: About {
                name: id.into(),
                kind: Kind::Computer,
            },
            status: Status {
                version: version.into(),
                update,
                ..Default::default()
            },
        }
    }

    fn start(others: &[&str]) -> (Run, Instant) {
        let mut computers: Vec<_> = others
            .iter()
            .map(|n| computer(Some(n), n, Kind::Computer, Step::Next))
            .collect();
        computers.push(computer(None, "laptop", Kind::Laptop, Step::Next));
        let version = Version::new(1, 1, 0);
        let run = Run::new(Plan { version, computers }, Times::default());
        (run, Instant::now())
    }

    fn steps(run: &Run) -> Vec<Step> {
        run.plan.computers.iter().map(|c| c.step).collect()
    }

    fn loading(percent: u32) -> Update {
        Update::Downloading {
            version: "1.1.0".into(),
            percent,
        }
    }

    fn failed(problem: UpdateProblem) -> Update {
        Update::Failed {
            version: "1.1.0".into(),
            problem,
        }
    }

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn the_other_computer_is_first_and_this_one_counts_down() {
        let (mut run, t) = start(&["desktop"]);
        let on = |update| [remote("desktop", Link::Connected, "1.0.0", update)];
        assert_eq!(
            run.go_on(t, &on(Update::None), true, false),
            Some(Order::Ask("desktop".into()))
        );
        assert_eq!(run.go_on(t, &on(Update::None), true, false), None);
        assert_eq!(run.go_on(t, &on(loading(40)), true, false), None);
        assert_eq!(
            run.show(t).stage,
            Stage::Running {
                name: "desktop".into(),
                percent: 40
            }
        );
        let restarting = Update::Restarting {
            version: "1.1.0".into(),
        };
        run.go_on(t, &on(restarting), true, false);
        let gone = [remote("desktop", Link::Off, "1.0.0", Update::None)];
        assert_eq!(run.go_on(t + SECOND, &gone, true, false), None);
        assert_eq!(steps(&run), [Step::Restarting, Step::Next]);

        let back = [remote("desktop", Link::Connected, "1.1.0", Update::None)];
        assert_eq!(run.go_on(t, &back, true, false), None);
        assert_eq!(steps(&run), [Step::Updated, Step::Restarting]);
        assert_eq!(run.show(t).stage, Stage::Restarting { seconds: 8 });
        assert_eq!(run.go_on(t + SECOND * 7, &back, true, false), None);
        assert_eq!(
            run.go_on(t + SECOND * 8, &back, true, false),
            Some(Order::Restart)
        );
    }

    #[test]
    fn a_dictation_stops_the_countdown() {
        let (mut run, t) = start(&[]);
        run.go_on(t, &[], true, false);
        assert_eq!(run.go_on(t + SECOND * 9, &[], true, true), None);
        assert!(!run.is_counting_down());
        assert_eq!(run.go_on(t + SECOND * 10, &[], true, false), None);
        assert_eq!(run.go_on(t + SECOND * 17, &[], true, false), None);
        assert_eq!(
            run.go_on(t + SECOND * 18, &[], true, false),
            Some(Order::Restart)
        );
    }

    #[test]
    fn a_computer_that_is_off_or_fails_stops_nobody() {
        let (mut run, t) = start(&["attic", "desktop"]);
        let mut remotes = [
            remote("attic", Link::Off, "", Update::None),
            remote("desktop", Link::Connected, "1.0.0", Update::None),
        ];
        assert_eq!(
            run.go_on(t, &remotes, true, false),
            Some(Order::Ask("desktop".into()))
        );
        remotes[1].status.update = failed(UpdateProblem::DiskFull);
        assert_eq!(run.go_on(t, &remotes, true, false), None);
        assert_eq!(
            steps(&run),
            [
                Step::Off,
                Step::Failed(UpdateProblem::DiskFull),
                Step::Restarting
            ]
        );
        run.this().unwrap().step = Step::Updated;
        assert_eq!(run.show(t).stage, Stage::Failed);

        // Only what failed is tried again.
        let mut again = run.again();
        assert_eq!(steps(&again), [Step::Next]);
        assert_eq!(
            again.go_on(t, &remotes, true, false),
            Some(Order::Ask("desktop".into()))
        );
        // It still shows the old failure for a moment.
        assert_eq!(again.go_on(t + SECOND, &remotes, true, false), None);
        assert_eq!(steps(&again), [Step::Working(0)]);
        // But failing in the same way again is noticed.
        again.go_on(t + SECOND * 6, &remotes, true, false);
        assert_eq!(steps(&again), [Step::Failed(UpdateProblem::DiskFull)]);
        assert!(again.is_over());
    }

    #[test]
    fn a_computer_that_never_comes_back_is_given_up() {
        let (mut run, t) = start(&["desktop"]);
        let restarting = Update::Restarting {
            version: "1.1.0".into(),
        };
        let on = [remote("desktop", Link::Connected, "1.0.0", Update::None)];
        run.go_on(t, &on, true, false);
        let on = [remote("desktop", Link::Connected, "1.0.0", restarting)];
        run.go_on(t, &on, true, false);
        let off = [remote("desktop", Link::Off, "1.0.0", Update::None)];
        run.go_on(t + SECOND, &off, true, false);
        run.go_on(t + SECOND * 200, &off, true, false);
        assert_eq!(steps(&run)[0], Step::Restarting);
        run.go_on(t + SECOND * 302, &off, true, false);
        assert_eq!(steps(&run)[0], Step::Failed(UpdateProblem::DidntStart));
    }

    #[test]
    fn a_forgotten_computer_is_skipped() {
        let (mut run, t) = start(&["desktop"]);
        run.go_on(t, &[], true, false);
        assert_eq!(steps(&run), [Step::Restarting]);
    }

    #[test]
    fn this_one_gets_the_version_first() {
        let (mut run, t) = start(&[]);
        assert_eq!(run.go_on(t, &[], false, false), Some(Order::Get));
        assert_eq!(run.go_on(t, &[], false, false), None);
        run.this().unwrap().step = Step::Working(30);
        assert_eq!(run.tell(), loading(30));
        run.go_on(t, &[], true, false);
        assert!(run.is_counting_down());
    }

    #[test]
    fn later_leaves_this_one_out() {
        let (mut run, t) = start(&[]);
        run.go_on(t, &[], true, false);
        run.later();
        assert!(run.is_over());
        assert_eq!(run.show(t).stage, Stage::None);
    }

    #[test]
    fn nobody_waits_for_a_quiet_update() {
        let this = computer(None, "desktop", Kind::Computer, Step::Next);
        let mut run = Run::quiet(Version::new(1, 1, 0), this, Times::default());
        let now = Instant::now();
        assert_eq!(run.go_on(now, &[], true, true), None);
        assert!(matches!(run.tell(), Update::Restarting { .. }));
        assert_eq!(run.go_on(now, &[], true, false), Some(Order::Restart));
    }
}
