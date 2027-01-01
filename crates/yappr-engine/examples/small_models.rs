//! How well and how fast small models understand real speech, to choose the
//! ones the phone offers. On a computer:
//!
//!     cargo run --workspace --example small_models -- <model.gguf> <speech> <languages>
//!
//! `speech` is a folder with `list.tsv`: a WAV file and what is said in it on
//! each line. `languages` are the ones someone speaks, like `de` or `de,en`.
//! `LONGEST=30` cuts what is longer than so many seconds, and `SHOW=1` prints
//! what it understood. It always runs on the processor, as on a phone.
//! mobile/README.md says where the speech came from.

use std::{path::Path, time::Instant};
use yappr_engine::{
    audio,
    catalog::catalog,
    engine::{CancelToken, LoadedModel, Processor, Vad, threads, transcribe},
};

/// Words without capitals and punctuation, as error rates are counted.
fn words(text: &str) -> Vec<String> {
    let plain = |c: char| {
        if c.is_alphanumeric() || c == '\'' {
            c
        } else {
            ' '
        }
    };
    let text: String = text.to_lowercase().chars().map(plain).collect();
    text.split_whitespace().map(str::to_owned).collect()
}

/// Words that have to be changed, added or taken away.
fn mistakes(said: &[String], heard: &[String]) -> usize {
    let mut row: Vec<usize> = (0..=heard.len()).collect();
    for (i, a) in said.iter().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, b) in heard.iter().enumerate() {
            let best = (corner + usize::from(a != b))
                .min(row[j] + 1)
                .min(row[j + 1] + 1);
            corner = row[j + 1];
            row[j + 1] = best;
        }
    }
    row[heard.len()]
}

/// The most memory this process has used, in MB.
fn most_memory() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find_map(|l| l.strip_prefix("VmHWM:"));
    let kb = line.and_then(|l| l.trim().trim_end_matches(" kB").parse::<u64>().ok());
    kb.unwrap_or(0) / 1000
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [file, speech, languages] = args.as_slice() else {
        panic!("small_models <model.gguf> <speech> <languages>");
    };
    let (file, speech) = (Path::new(file), Path::new(speech));
    let name = file.file_name().unwrap().to_string_lossy();
    let model = catalog()
        .models
        .iter()
        .find(|m| m.files.values().any(|f| f.filename == name))
        .expect("a model from the catalog");
    let spoken: Vec<String> = languages.split(',').map(str::to_owned).collect();
    let plan = model.plan(&spoken);

    let started = Instant::now();
    let mut loaded = LoadedModel::load_on(file, Processor::Cpu).expect("the model loads");
    let loading = started.elapsed().as_secs_f64();
    let mut vad = Vad::load(&std::env::temp_dir().join("yappr-small-models")).expect("a detector");

    let longest = std::env::var("LONGEST").ok().and_then(|l| l.parse().ok());
    let list = std::fs::read_to_string(speech.join("list.tsv")).expect("list.tsv");
    let (mut wrong, mut total, mut length, mut taken) = (0, 0, 0., 0.);
    for line in list.lines() {
        let (wav, said) = line.split_once('\t').expect("a file and its text");
        let pcm = audio::read_wav(&speech.join(wav)).expect("a WAV file");
        let started = Instant::now();
        let heard = transcribe(
            &mut loaded,
            &mut vad,
            None,
            &pcm,
            &plan,
            longest.or(model.max_audio_seconds),
            &CancelToken::new(),
        )
        .expect("it transcribes")
        .unwrap_or_default();
        taken += started.elapsed().as_secs_f64();
        length += audio::seconds(pcm.len());
        let said = words(said);
        wrong += mistakes(&said, &words(&heard));
        total += said.len();
        if std::env::var_os("SHOW").is_some() {
            println!("  {heard}");
        }
    }
    println!(
        "{name} {} ({languages}): {:.1} % wrong, {:.1} x real time on {} threads, {loading:.2} s to load, {} MB",
        speech.file_name().unwrap_or_default().to_string_lossy(),
        100. * wrong as f64 / total as f64,
        length / taken,
        threads(),
        most_memory(),
    );
}
