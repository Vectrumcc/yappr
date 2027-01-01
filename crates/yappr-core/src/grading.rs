//! How good a model is in a language, as a letter from A to F. The limits are
//! the ones of Handy's `@handy-computer/models` 0.5.0, so both apps give the
//! same grades.

use crate::{
    catalog::{Catalog, Model},
    languages,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Letter {
    A,
    B,
    C,
    D,
    F,
}

/// Where in its letter a grade is. D and F have only a middle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shade {
    Plus,
    Middle,
    Minus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grade {
    Measured(Letter, Shade),
    /// The model doesn't know the language.
    Unknown,
    /// It does, or may do, but nobody measured how well.
    Unmeasured,
}

/// A grade and what it's for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    /// `None`: all of the user's languages together.
    pub language: Option<String>,
    pub grade: Grade,
}

/// With more languages than this, there is one grade for all of them.
pub const MOST_COLUMNS: usize = 5;

impl Letter {
    pub const ALL: [Self; 5] = [Self::A, Self::B, Self::C, Self::D, Self::F];

    /// What to expect, in plain words.
    pub fn meaning(self) -> &'static str {
        match self {
            Self::A => "Very few mistakes. Your words usually come out as you said them",
            Self::B => "Some mistakes. Expect to fix a word here and there",
            Self::C => "Frequent mistakes. Some details may get lost",
            Self::D => "Many mistakes. Expect to check and correct what it types",
            Self::F => "Often unclear. Much of what you say may come out wrong",
        }
    }
}

impl Grade {
    /// The grade for this many wrong words in a hundred.
    pub fn for_error(percent: f64) -> Self {
        let (letter, limit) = match percent {
            p if p < 5. => (Letter::A, 5.),
            p if p < 10. => (Letter::B, 10.),
            p if p < 20. => (Letter::C, 20.),
            p if p < 30. => return Self::Measured(Letter::D, Shade::Middle),
            _ => return Self::Measured(Letter::F, Shade::Middle),
        };
        // Limits double from letter to letter, in three equal steps.
        let step = 2f64.cbrt();
        let shade = if percent < limit / (step * step) {
            Shade::Plus
        } else if percent < limit / step {
            Shade::Middle
        } else {
            Shade::Minus
        };
        Self::Measured(letter, shade)
    }

    /// "A+", "B", "C−", "—" or "?".
    pub fn label(self) -> &'static str {
        use {Letter::*, Shade::*};
        match self {
            Self::Measured(A, Plus) => "A+",
            Self::Measured(A, Middle) => "A",
            Self::Measured(A, Minus) => "A−",
            Self::Measured(B, Plus) => "B+",
            Self::Measured(B, Middle) => "B",
            Self::Measured(B, Minus) => "B−",
            Self::Measured(C, Plus) => "C+",
            Self::Measured(C, Middle) => "C",
            Self::Measured(C, Minus) => "C−",
            Self::Measured(D, _) => "D",
            Self::Measured(F, _) => "F",
            Self::Unknown => "—",
            Self::Unmeasured => "?",
        }
    }

    pub fn letter(self) -> Option<Letter> {
        match self {
            Self::Measured(letter, _) => Some(letter),
            Self::Unknown | Self::Unmeasured => None,
        }
    }

    /// For putting the best first. What nobody measured comes after that, and
    /// models that don't know the language are last.
    pub fn rank(self) -> usize {
        match self {
            Self::Measured(letter, shade) => letter as usize * 3 + shade as usize,
            Self::Unmeasured => 100,
            Self::Unknown => 101,
        }
    }

    /// Whether this is known to be more accurate than `other`.
    pub fn beats(self, other: Self) -> bool {
        self.letter().is_some() && other != Self::Unmeasured && self.rank() < other.rank()
    }

    /// What to expect, or why there is no letter.
    pub fn meaning(self) -> &'static str {
        match self {
            Self::Measured(letter, _) => letter.meaning(),
            Self::Unknown => "It doesn’t know this language",
            Self::Unmeasured => "Not measured yet",
        }
    }
}

fn error(catalog: &Catalog, model: &Model, language: &str) -> Option<f64> {
    let results = catalog.results.get(&model.id)?;
    let accuracy = results.accuracy.get(&languages::identity(language))?;
    Some(accuracy.error)
}

/// How good `model` is in one language. A paired computer may have a model
/// that isn't in our list, which is `None`.
pub fn grade(catalog: &Catalog, model: Option<&Model>, language: &str) -> Grade {
    let Some(model) = model else {
        return Grade::Unmeasured;
    };
    if model.code_for(language).is_none() {
        return Grade::Unknown;
    }
    error(catalog, model, language).map_or(Grade::Unmeasured, Grade::for_error)
}

/// One grade for all of `spoken`, from the geometric mean of the mistakes.
pub fn overall(catalog: &Catalog, model: Option<&Model>, spoken: &[String]) -> Grade {
    let Some(model) = model.filter(|_| !spoken.is_empty()) else {
        return Grade::Unmeasured;
    };
    if !model.knows_all(spoken) {
        return Grade::Unknown;
    }
    let errors: Option<Vec<f64>> = spoken.iter().map(|l| error(catalog, model, l)).collect();
    errors.map_or(Grade::Unmeasured, |errors| {
        let mean = errors.iter().map(|e| e.ln()).sum::<f64>() / errors.len() as f64;
        Grade::for_error(mean.exp())
    })
}

/// `spoken` without other spellings of the same language.
pub fn distinct(spoken: &[String]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for language in spoken {
        let identity = languages::identity(language);
        if !found.contains(&identity) {
            found.push(identity);
        }
    }
    found
}

/// What to show next to a model: a grade per language, or one for all if
/// there are too many.
pub fn columns(catalog: &Catalog, model: Option<&Model>, spoken: &[String]) -> Vec<Column> {
    let spoken = distinct(spoken);
    if spoken.len() > MOST_COLUMNS {
        return vec![Column {
            language: None,
            grade: overall(catalog, model, &spoken),
        }];
    }
    spoken
        .into_iter()
        .map(|language| Column {
            grade: grade(catalog, model, &language),
            language: Some(language),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::catalog;

    fn langs(codes: &[&str]) -> Vec<String> {
        codes.iter().map(|c| c.to_string()).collect()
    }

    fn label(model: &str, language: &str) -> &'static str {
        let model = catalog().get(model).unwrap();
        grade(catalog(), Some(model), language).label()
    }

    #[test]
    fn a_letter_ends_right_before_its_limit() {
        for (percent, expected) in [
            (0., "A+"),
            (4.99, "A−"),
            (5., "B+"),
            (9.99, "B−"),
            (10., "C+"),
            (19.99, "C−"),
            (20., "D"),
            (29.99, "D"),
            (30., "F"),
            (116.68, "F"),
        ] {
            assert_eq!(Grade::for_error(percent).label(), expected, "{percent}");
        }
    }

    #[test]
    fn grades_are_only_compared_if_both_are_known() {
        let measured = [0., 3.5, 4.5, 6., 7., 9., 11., 14., 18., 25., 40.];
        let grades: Vec<Grade> = measured.into_iter().map(Grade::for_error).collect();
        for pair in grades.windows(2) {
            assert!(pair[0].beats(pair[1]) && !pair[1].beats(pair[0]));
            assert!(pair[0].rank() < pair[1].rank());
        }
        let worst = grades[grades.len() - 1];
        assert!(!grades[0].beats(grades[0]));
        assert!(worst.beats(Grade::Unknown));
        assert!(!grades[0].beats(Grade::Unmeasured) && !Grade::Unmeasured.beats(Grade::Unknown));
        assert!(worst.rank() < Grade::Unmeasured.rank());
        assert!(Grade::Unmeasured.rank() < Grade::Unknown.rank());
    }

    #[test]
    fn plus_and_minus_split_a_letter_like_handy_does() {
        for (percent, expected) in [
            // 5 / 2^(2/3) = 3.1498 and 5 / 2^(1/3) = 3.9685
            (3.149, "A+"),
            (3.151, "A"),
            (3.968, "A"),
            (3.969, "A−"),
            // 6.2996 and 7.9370
            (6.299, "B+"),
            (6.301, "B"),
            (7.936, "B"),
            (7.938, "B−"),
            // 12.5992 and 15.8740
            (12.599, "C+"),
            (12.6, "C"),
            (15.873, "C"),
            (15.875, "C−"),
        ] {
            assert_eq!(Grade::for_error(percent).label(), expected, "{percent}");
        }
    }

    #[test]
    fn real_models_get_the_grades_handy_shows() {
        for (model, language, expected) in [
            ("whisper-large-v3-turbo", "en", "A−"),
            ("whisper-large-v3-turbo", "pl", "B+"),
            ("whisper-large-v3-turbo", "nb", "B−"),
            ("whisper-large-v3-turbo", "fil", "C+"),
            ("whisper-large-v3-turbo", "he", "D"),
            ("whisper-large-v3-turbo", "cy", "F"),
            ("whisper-small", "pt", "B"),
            ("whisper-tiny", "en", "C"),
            ("canary-180m-flash", "de", "B"),
        ] {
            assert_eq!(label(model, language), expected, "{model} in {language}");
        }
    }

    #[test]
    fn a_language_the_model_does_not_know_gets_a_dash() {
        assert_eq!(label("canary-180m-flash", "pl"), "—");
        assert_eq!(label("canary-180m-flash", "klingon"), "—");
    }

    #[test]
    fn a_language_nobody_measured_gets_a_question_mark() {
        // Whisper knows Breton, but it isn't in the benchmark.
        assert_eq!(label("whisper-small", "br"), "?");
        assert_eq!(grade(catalog(), None, "en"), Grade::Unmeasured);
    }

    #[test]
    fn other_spellings_of_a_language_get_the_same_grade() {
        for (a, b) in [("pt-BR", "pt"), ("no", "nb"), ("iw", "he"), ("tl", "fil")] {
            let expected = label("whisper-large-v3-turbo", b);
            assert_eq!(label("whisper-large-v3-turbo", a), expected, "{a}");
            assert_ne!(expected, "?");
        }
        // This one lists only regional codes itself.
        for code in ["en", "en-GB", "EN-us", "en-AU"] {
            assert_eq!(
                label("nemotron-3.5-asr-streaming-0.6b", code),
                "B",
                "{code}"
            );
        }
    }

    #[test]
    fn the_overall_grade_is_the_geometric_mean() {
        let grade = |model: &str, spoken: &[&str]| {
            overall(catalog(), catalog().get(model), &langs(spoken)).label()
        };
        // The root of 6.51 and 25.53 is 12.89. Their average would be a C−.
        assert_eq!(grade("whisper-small", &["en", "nb"]), "C");
        assert_eq!(grade("whisper-small", &["en"]), "B");
        assert_eq!(grade("canary-180m-flash", &["en", "de", "pl"]), "—");
        assert_eq!(grade("whisper-small", &["en", "br"]), "?");
        assert_eq!(grade("whisper-small", &[]), "?");
    }

    #[test]
    fn many_languages_share_one_grade() {
        let model = catalog().get("whisper-small");
        let five = langs(&["en", "de", "fr", "es", "it"]);
        let shown = columns(catalog(), model, &five);
        let names: Vec<_> = shown.iter().filter_map(|c| c.language.clone()).collect();
        assert_eq!(names, five);

        let six = langs(&["en", "de", "fr", "es", "it", "pl"]);
        let shown = columns(catalog(), model, &six);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].language, None);
        assert_eq!(shown[0].grade, overall(catalog(), model, &six));

        assert!(columns(catalog(), model, &[]).is_empty());
    }

    #[test]
    fn two_spellings_of_a_language_are_one_column() {
        let model = catalog().get("whisper-small");
        let shown = columns(catalog(), model, &langs(&["pt-BR", "pt-PT", "en"]));
        let names: Vec<_> = shown.iter().filter_map(|c| c.language.as_deref()).collect();
        assert_eq!(names, ["pt", "en"]);
    }

    #[test]
    fn no_text_about_grades_has_a_number_in_it() {
        let grades = Letter::ALL.map(|l| Grade::Measured(l, Shade::Middle));
        for grade in grades
            .into_iter()
            .chain([Grade::Unknown, Grade::Unmeasured])
        {
            for words in [grade.label(), grade.meaning()] {
                assert!(!words.contains('%') && !words.contains(char::is_numeric));
            }
        }
    }
}
