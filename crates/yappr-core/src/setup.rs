//! The first-run questions: which one comes next. Every answer changes what
//! follows, and nothing is asked that changes nothing.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Step {
    /// A tool has to be installed first.
    Tools,
    Welcome,
    /// Take over what Handy has?
    Handy,
    Languages,
    /// Just this computer, or several?
    Where,
    /// Which of several does the work?
    Which,
    Match,
    Code,
    Connected,
    /// The other computer's model doesn't know every language.
    MatchThere,
    WhenOff,
    Share,
    TalkHere,
    Listening,
    Microphone,
    Press,
    Key,
    Try,
    History,
    Done,
}

impl Step {
    /// Which of the five dots is lit.
    pub fn chapter(self) -> Option<usize> {
        match self {
            Self::Tools | Self::Welcome | Self::Handy | Self::Listening | Self::Done => None,
            Self::Languages => Some(0),
            Self::Where | Self::Which => Some(1),
            Self::Match
            | Self::Code
            | Self::Connected
            | Self::MatchThere
            | Self::WhenOff
            | Self::Share
            | Self::TalkHere => Some(2),
            Self::Microphone | Self::Press | Self::Key => Some(3),
            Self::Try | Self::History => Some(4),
        }
    }
}

/// The answers that nothing else remembers, and the way here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Progress {
    pub path: Vec<Step>,
    pub several: Option<bool>,
    pub this_one: Option<bool>,
    pub talk_here: Option<bool>,
    /// The key was left for later, so there is nothing to try out.
    pub no_key: bool,
}

/// What the answers can't tell.
#[derive(Debug, Clone, Copy, Default)]
pub struct Facts {
    pub tools_missing: bool,
    /// Handy is on this computer.
    pub handy: bool,
    /// Another computer already transcribes for this one.
    pub paired: bool,
    /// Its model doesn't know every language.
    pub lacks_language: bool,
}

impl Progress {
    pub fn step(&self) -> Step {
        self.path.last().copied().unwrap_or(Step::Welcome)
    }

    pub fn back(&mut self) {
        if self.path.len() > 1 {
            self.path.pop();
        } else {
            self.path = vec![Step::Welcome];
        }
    }

    pub fn advance(&mut self, facts: Facts) {
        let next = self.next(facts);
        // Nobody needs to go back to installing something.
        self.path.retain(|s| *s != Step::Tools);
        if self.path.is_empty() {
            self.path.push(Step::Welcome);
        }
        self.path.push(next);
    }

    fn next(&self, facts: Facts) -> Step {
        let several = self.several == Some(true);
        let this_one = self.this_one == Some(true);
        match self.step() {
            Step::Welcome if facts.tools_missing => Step::Tools,
            Step::Welcome | Step::Tools if facts.handy => Step::Handy,
            Step::Welcome | Step::Tools | Step::Handy => Step::Languages,
            Step::Languages => Step::Where,
            Step::Where if several => Step::Which,
            Step::Where => Step::Match,
            Step::Which if this_one => Step::Match,
            Step::Which if facts.paired => Step::Connected,
            Step::Which => Step::Code,
            Step::Match if several && this_one => Step::Share,
            Step::Match => Step::Microphone,
            Step::Code => Step::Connected,
            Step::Connected if facts.lacks_language => Step::MatchThere,
            Step::Connected | Step::MatchThere => Step::WhenOff,
            Step::WhenOff => Step::Microphone,
            Step::Share => Step::TalkHere,
            Step::TalkHere if self.talk_here == Some(false) => Step::Listening,
            Step::TalkHere => Step::Microphone,
            Step::Microphone => Step::Press,
            Step::Press => Step::Key,
            Step::Key if self.no_key => Step::History,
            Step::Key => Step::Try,
            Step::Try => Step::History,
            Step::History => Step::Done,
            Step::Listening => Step::Listening,
            Step::Done => Step::Done,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Step::*, *};

    fn walk(mut progress: Progress, facts: Facts) -> Vec<Step> {
        let mut path = vec![progress.step()];
        while !matches!(progress.step(), Done | Listening) {
            progress.advance(facts);
            path.push(progress.step());
        }
        path
    }

    const TALKING: [Step; 6] = [Microphone, Press, Key, Try, History, Done];

    #[test]
    fn one_computer_never_hears_about_others() {
        let path = walk(
            Progress {
                several: Some(false),
                ..Default::default()
            },
            Facts::default(),
        );
        assert_eq!(path[..4], [Welcome, Languages, Where, Match]);
        assert_eq!(path[4..], TALKING);
    }

    #[test]
    fn another_computer_does_the_work() {
        let answers = Progress {
            several: Some(true),
            this_one: Some(false),
            ..Default::default()
        };
        let path = walk(answers.clone(), Facts::default());
        assert_eq!(path[3..7], [Which, Code, Connected, WhenOff]);
        assert_eq!(path[7..], TALKING);
        let facts = Facts {
            lacks_language: true,
            paired: true,
            ..Default::default()
        };
        assert_eq!(
            walk(answers, facts)[3..7],
            [Which, Connected, MatchThere, WhenOff]
        );
    }

    #[test]
    fn this_computer_works_for_the_others() {
        let answers = Progress {
            several: Some(true),
            this_one: Some(true),
            talk_here: Some(false),
            ..Default::default()
        };
        let path = walk(answers.clone(), Facts::default());
        assert_eq!(path[3..], [Which, Match, Share, TalkHere, Listening]);
        let path = walk(
            Progress {
                talk_here: Some(true),
                ..answers
            },
            Facts::default(),
        );
        assert_eq!(path[6..], [&[TalkHere][..], &TALKING].concat());
    }

    #[test]
    fn missing_tools_come_first_and_only_once() {
        let mut progress = Progress::default();
        progress.advance(Facts {
            tools_missing: true,
            ..Default::default()
        });
        assert_eq!(progress.step(), Tools);
        progress.advance(Facts::default());
        assert_eq!(progress.path, [Welcome, Languages]);
        progress.back();
        assert_eq!(progress.step(), Welcome);
        progress.back();
        assert_eq!(progress.step(), Welcome);
    }

    #[test]
    fn only_someone_with_handy_is_asked_about_it() {
        let facts = Facts {
            handy: true,
            ..Default::default()
        };
        let path = walk(Progress::default(), facts);
        assert_eq!(path[..3], [Welcome, Handy, Languages]);
        let path = walk(Progress::default(), Facts::default());
        assert!(!path.contains(&Handy));
        let mut progress = Progress::default();
        progress.advance(Facts {
            tools_missing: true,
            ..facts
        });
        progress.advance(facts);
        assert_eq!(progress.path, [Welcome, Handy]);
    }

    #[test]
    fn without_a_key_there_is_nothing_to_try() {
        let progress = Progress {
            path: vec![Key],
            no_key: true,
            ..Default::default()
        };
        assert_eq!(walk(progress, Facts::default()), [Key, History, Done]);
    }

    #[test]
    fn progress_survives_a_restart() {
        let mut settings = crate::settings::Settings {
            setup: Some(Progress::default()),
            ..Default::default()
        };
        settings.setup.as_mut().unwrap().advance(Facts::default());
        let text = toml::to_string(&settings).unwrap();
        assert_eq!(
            toml::from_str::<crate::settings::Settings>(&text).unwrap(),
            settings
        );
    }
}
