//! Which model suits someone's languages and computer.

use crate::catalog::{Catalog, Model};
use crate::languages;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// What a computer can do. Paired computers tell each other.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Machine {
    /// Speed compared to the benchmark computer's processor.
    pub cpu: f64,
    /// Speed compared to the benchmark computer's graphics.
    pub gpu: Option<f64>,
    /// Bytes a model may use in main memory.
    pub memory: u64,
    /// And on the graphics card.
    pub gpu_memory: u64,
    pub disk: u64,
    /// Seconds of speech per second, for models measured here.
    pub measured: HashMap<String, f64>,
}

impl Default for Machine {
    fn default() -> Self {
        Self {
            cpu: 0.5,
            gpu: None,
            memory: 8 << 30,
            gpu_memory: 0,
            disk: 50 << 30,
            measured: HashMap::new(),
        }
    }
}

/// Working memory on top of the file itself.
fn memory_needed(model: &Model) -> u64 {
    model.file().size / 4 * 5 + (400 << 20)
}

impl Machine {
    /// Seconds until a 30 second dictation is text, and whether the graphics
    /// card makes it so.
    pub fn wait(&self, catalog: &Catalog, model: &Model) -> Option<(f64, bool)> {
        let speech = catalog.methodology.dictation_seconds;
        let known = catalog.results.get(&model.id)?.performance;
        let fits_gpu = memory_needed(model) <= self.gpu_memory;
        let gpu = self
            .gpu
            .filter(|_| fits_gpu)
            .zip(known.accelerated)
            .map(|(a, b)| a * b);
        let cpu = known.cpu.map(|c| c * self.cpu);
        let on_gpu = gpu.unwrap_or(0.) > cpu.unwrap_or(0.);
        let estimate = if on_gpu { gpu } else { cpu };
        let realtime = self.measured.get(&model.id).copied().or(estimate)?;
        (realtime > 0.).then_some((speech / realtime, on_gpu))
    }

    pub fn fits(&self, model: &Model) -> bool {
        let needed = memory_needed(model);
        (needed <= self.memory || (self.gpu.is_some() && needed <= self.gpu_memory))
            && model.file().size + (200 << 20) <= self.disk
    }
}

/// Why an alternative may be the better choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Better {
    FewerMistakes,
    Faster,
    Smaller,
}

#[derive(Debug, Clone)]
pub struct Alternative {
    pub model: &'static Model,
    pub better: Better,
    pub more_mistakes: bool,
    /// The language it struggles with most, if that is what's worse.
    pub weak_in: Option<String>,
    pub slower: bool,
}

#[derive(Debug, Clone)]
pub struct Recommendation {
    pub model: &'static Model,
    /// It takes a few seconds: nothing that knows every language is faster.
    pub slow: bool,
    /// Fast because of the graphics card.
    pub by_gpu: bool,
    pub alternatives: Vec<Alternative>,
}

struct Candidate {
    model: &'static Model,
    /// Handy's mix of the mean and the worst language, in percent.
    error: f64,
    worst: f64,
    errors: Vec<f64>,
    wait: f64,
    by_gpu: bool,
    score: f64,
}

fn score(catalog: &Catalog, error: f64, wait: f64) -> f64 {
    let m = &catalog.methodology;
    let speed_weight = (1. / (1. - m.speed_trade_error_share)).ln() / 3f64.ln();
    (error + m.error_offset_percent).ln() + speed_weight * wait.max(m.instant_wait_seconds).ln()
}

fn lowest(candidates: impl Iterator<Item = usize>, key: impl Fn(usize) -> f64) -> Option<usize> {
    candidates.min_by(|a, b| key(*a).total_cmp(&key(*b)))
}

/// Picks a model for `spoken`, or `None` if nothing knows all of them.
pub fn recommend(
    catalog: &'static Catalog,
    machine: &Machine,
    spoken: &[String],
) -> Option<Recommendation> {
    if spoken.is_empty() {
        return None;
    }
    let method = &catalog.methodology;
    let mut candidates: Vec<Candidate> = catalog
        .speech_models()
        .filter(|m| m.curated && !m.non_commercial() && m.knows_all(spoken) && machine.fits(m))
        .filter_map(|model| {
            let accuracy = &catalog.results.get(&model.id)?.accuracy;
            let errors: Vec<f64> = spoken
                .iter()
                .map(|l| accuracy.get(&languages::identity(l)).map(|a| a.error))
                .collect::<Option<_>>()?;
            let mean =
                (errors.iter().map(|e| e.max(0.01).ln()).sum::<f64>() / errors.len() as f64).exp();
            let worst = errors.iter().copied().fold(0., f64::max);
            let weight = method.worst_language_weight;
            let error = (1. - weight) * mean + weight * worst;
            let (wait, by_gpu) = machine.wait(catalog, model)?;
            Some(Candidate {
                model,
                error,
                worst,
                errors,
                wait,
                by_gpu,
                score: score(catalog, error, wait),
            })
        })
        .collect();
    if candidates.is_empty() {
        return unmeasured(catalog, machine, spoken);
    }
    // Each rule only counts while something passes it.
    let keep = |list: &mut Vec<Candidate>, rule: &dyn Fn(&Candidate) -> bool| {
        if list.iter().any(rule) {
            list.retain(rule);
        }
    };
    keep(&mut candidates, &|c| {
        c.worst <= method.max_language_error_percent
    });
    keep(&mut candidates, &|c| c.model.can_switch_between(spoken));

    let c = &candidates;
    let quick = |i: &usize| c[*i].wait <= method.overall_max_wait_seconds;
    let by_score = |i: usize| c[i].score;
    let best =
        lowest((0..c.len()).filter(quick), by_score).or_else(|| lowest(0..c.len(), by_score))?;
    let pick = &c[best];

    let describe = |i: usize, better| {
        let other = &c[i];
        let more_mistakes = other.error > pick.error * 1.1;
        let weak_in = (more_mistakes && spoken.len() > 1)
            .then(|| {
                // Name a language only if the rest is about as good.
                let ratio = |n: usize| other.errors[n] / pick.errors[n].max(0.01);
                let worst = lowest(0..spoken.len(), |n| -ratio(n))?;
                (0..spoken.len())
                    .all(|n| n == worst || ratio(n) <= 1.1)
                    .then(|| spoken[worst].clone())
            })
            .flatten();
        Alternative {
            model: other.model,
            better,
            more_mistakes,
            weak_in,
            slower: other.wait > pick.wait * 1.3 && other.wait > method.instant_wait_seconds,
        }
    };
    let others = || (0..c.len()).filter(|i| *i != best);
    let size = |i: usize| c[i].model.file().size as f64;
    // Beyond this nobody waits for a dictation.
    let bearable = |i: &usize| c[*i].wait <= (pick.wait * 3.).max(15.);
    let mut alternatives: Vec<Alternative> = Vec::new();
    let mut offer = |found: Option<usize>, better| {
        if let Some(i) = found
            && !alternatives.iter().any(|a| a.model.id == c[i].model.id)
        {
            alternatives.push(describe(i, better));
        }
    };
    let faster = lowest(
        others().filter(|i| {
            c[*i].wait <= pick.wait / 1.5 && pick.wait > 2. * method.instant_wait_seconds
        }),
        by_score,
    );
    let slow = pick.wait > method.overall_max_wait_seconds;
    if slow {
        offer(faster, Better::Faster);
    }
    offer(
        lowest(
            others()
                .filter(bearable)
                .filter(|i| c[*i].error <= pick.error * 0.8),
            by_score,
        ),
        Better::FewerMistakes,
    );
    offer(faster, Better::Faster);
    offer(
        lowest(
            others().filter(|i| size(*i) <= size(best) * 0.5 && c[*i].wait <= pick.wait * 1.5),
            by_score,
        ),
        Better::Smaller,
    );
    alternatives.truncate(2);
    Some(Recommendation {
        model: pick.model,
        slow,
        by_gpu: pick.by_gpu,
        alternatives,
    })
}

/// Some languages have never been measured. The smallest model that knows
/// them all and isn't slow is a fair guess, larger ones usually being better.
fn unmeasured(
    catalog: &'static Catalog,
    machine: &Machine,
    spoken: &[String],
) -> Option<Recommendation> {
    let limit = catalog.methodology.overall_max_wait_seconds;
    let known: Vec<(&Model, f64, bool)> = catalog
        .speech_models()
        .filter(|m| m.curated && !m.non_commercial() && m.knows_all(spoken) && machine.fits(m))
        .filter_map(|m| machine.wait(catalog, m).map(|(wait, gpu)| (m, wait, gpu)))
        .collect();
    let (model, wait, by_gpu) = known
        .iter()
        .filter(|m| m.1 <= limit)
        .max_by_key(|m| m.0.file().size)
        .or_else(|| known.iter().min_by(|a, b| a.1.total_cmp(&b.1)))
        .copied()?;
    Some(Recommendation {
        model,
        slow: wait > limit,
        by_gpu,
        alternatives: Vec::new(),
    })
}

/// Models for the "Most accurate" filter: few mistakes in the languages
/// spoken, best first.
pub fn most_accurate(catalog: &'static Catalog, spoken: &[String]) -> Vec<&'static Model> {
    let mut rated: Vec<(f64, &Model)> = catalog
        .speech_models()
        .filter_map(|m| {
            let accuracy = &catalog.results.get(&m.id)?.accuracy;
            let errors: Vec<f64> = spoken
                .iter()
                .map(|l| accuracy.get(&languages::identity(l)).map(|a| a.error))
                .collect::<Option<_>>()?;
            m.knows_all(spoken)
                .then(|| (errors.iter().sum::<f64>() / errors.len().max(1) as f64, m))
        })
        .collect();
    rated.sort_by(|a, b| a.0.total_cmp(&b.0));
    rated.truncate(12);
    rated.into_iter().map(|r| r.1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::catalog;

    fn langs(codes: &[&str]) -> Vec<String> {
        codes.iter().map(|c| c.to_string()).collect()
    }

    fn laptop() -> Machine {
        Machine {
            cpu: 0.5,
            gpu: Some(0.35),
            memory: 10 << 30,
            gpu_memory: 8 << 30,
            ..Default::default()
        }
    }

    fn desktop() -> Machine {
        Machine {
            cpu: 0.3,
            gpu: Some(5.),
            memory: 12 << 30,
            gpu_memory: 5 << 30,
            ..Default::default()
        }
    }

    fn pick(machine: &Machine, spoken: &[&str]) -> Recommendation {
        recommend(catalog(), machine, &langs(spoken)).unwrap()
    }

    fn error(model: &Model, language: &str) -> f64 {
        catalog().results[&model.id].accuracy[language].error
    }

    #[test]
    fn picks_follow_the_rules_for_every_language() {
        for machine in [laptop(), desktop(), Machine::default()] {
            for language in languages::ALL {
                for spoken in [vec![language.code], vec!["en", language.code]] {
                    let Some(r) = recommend(catalog(), &machine, &langs(&spoken)) else {
                        continue;
                    };
                    let all = [r.model]
                        .into_iter()
                        .chain(r.alternatives.iter().map(|a| a.model));
                    for m in all {
                        assert!(m.curated && !m.non_commercial() && machine.fits(m));
                        assert!(m.knows_all(&langs(&spoken)), "{} {spoken:?}", m.id);
                    }
                    assert!(r.alternatives.len() <= 2);
                    let wait = machine.wait(catalog(), r.model).unwrap().0;
                    assert_eq!(r.slow, wait > 5., "{spoken:?}");
                }
            }
        }
    }

    #[test]
    fn a_graphics_card_allows_a_better_model() {
        let (weak, strong) = (
            pick(&laptop(), &["en", "de"]),
            pick(&desktop(), &["en", "de"]),
        );
        assert!(error(strong.model, "de") <= error(weak.model, "de"));
        assert!(strong.by_gpu && !weak.slow && !strong.slow);
    }

    #[test]
    fn every_alternative_is_clearly_better_at_something() {
        for machine in [laptop(), desktop()] {
            for spoken in [
                &["en"][..],
                &["de"],
                &["en", "de"],
                &["en", "de", "tr"],
                &["ja"],
                &["ar"],
            ] {
                let r = pick(&machine, spoken);
                let wait = |m| machine.wait(catalog(), m).unwrap().0;
                for a in &r.alternatives {
                    match a.better {
                        Better::Faster => assert!(wait(a.model) < wait(r.model) / 1.4),
                        Better::Smaller => assert!(a.model.file().size * 2 <= r.model.file().size),
                        Better::FewerMistakes => assert!(!a.more_mistakes),
                    }
                }
            }
        }
    }

    #[test]
    fn when_nothing_is_fast_it_says_so_and_offers_a_faster_one() {
        // Whisper is the only family for these, and slow on this processor.
        let slow = Machine {
            cpu: 0.12,
            ..Default::default()
        };
        let r = pick(&slow, &["en", "de", "tr"]);
        assert!(r.slow);
        if let Some(a) = r.alternatives.first() {
            assert_eq!(a.better, Better::Faster);
        }
    }

    #[test]
    fn measured_speed_replaces_the_estimate() {
        let mut machine = desktop();
        let first = pick(&machine, &["en", "de"]).model;
        machine.measured.insert(first.id.clone(), 0.5);
        assert_ne!(pick(&machine, &["en", "de"]).model.id, first.id);
    }

    #[test]
    fn memory_and_disk_have_to_suffice() {
        let tiny = Machine {
            memory: 1 << 30,
            disk: 1 << 30,
            ..Default::default()
        };
        assert!(pick(&tiny, &["en"]).model.file().size < 600 << 20);
        let full = Machine {
            disk: 1 << 20,
            ..Default::default()
        };
        assert!(recommend(catalog(), &full, &langs(&["en"])).is_none());
    }

    #[test]
    fn the_ranking_is_handys() {
        let c = catalog();
        // ln(5 + 3) + ln(1/0.8)/ln(3) * ln(3)
        assert!((score(c, 5., 3.) - (8f64.ln() + 1.25f64.ln())).abs() < 1e-9);
        // Anything quicker than 1.5 seconds counts as instant.
        assert_eq!(score(c, 5., 0.2), score(c, 5., 1.5));
    }

    #[test]
    fn unknown_accuracy_still_gets_a_suggestion() {
        let spoken = langs(&["haw"]);
        assert!(
            recommend(catalog(), &laptop(), &spoken)
                .unwrap()
                .model
                .knows_all(&spoken)
        );
    }

    /// `cargo test -p yappr-core recommend -- --nocapture show`
    #[test]
    fn show() {
        for (name, machine) in [("laptop", laptop()), ("desktop", desktop())] {
            for spoken in [
                &["en"][..],
                &["en", "de"],
                &["en", "de", "tr"],
                &["ja"],
                &["ar", "en"],
            ] {
                let r = pick(&machine, spoken);
                let wait = |m| machine.wait(catalog(), m).unwrap().0;
                println!(
                    "{name} {spoken:?}: {} {:.1}s slow={} gpu={}",
                    r.model.name,
                    wait(r.model),
                    r.slow,
                    r.by_gpu
                );
                for a in r.alternatives {
                    println!(
                        "    {} {:.1}s {:?} mistakes={} weak={:?} slower={}",
                        a.model.name,
                        wait(a.model),
                        a.better,
                        a.more_mistakes,
                        a.weak_in,
                        a.slower
                    );
                }
            }
        }
    }
}
