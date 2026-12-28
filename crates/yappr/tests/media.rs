//! Music and videos are paused while someone speaks, and go on afterwards.

mod common;

use common::{Computer, until, wait};
use std::{fs, io::Write};

/// Longer than what a player says counts as an echo of what it was told.
const A_WHILE: f64 = 1.3;

const PAUSED: &str = "playing\nyappr: paused\n";
const BACK: &str = "playing\nyappr: paused\nyappr: playing\n";

/// A computer that pauses media, with these players.
fn computer(players: &[(&str, &str)]) -> Computer {
    let mut c = Computer::new("laptop").with_model();
    c.change_settings("[dictation]\npause_media = true\nmax_seconds = 5");
    with_players(&mut c, players);
    c
}

fn with_players(c: &mut Computer, players: &[(&str, &str)]) {
    let folder = c.root.join("players");
    fs::create_dir(&folder).unwrap();
    c.set("YAPPR_TEST_PLAYERS", folder.display().to_string());
    for (name, status) in players {
        fs::write(folder.join(name), format!("{status}\n")).unwrap();
    }
}

fn said(c: &Computer, player: &str) -> String {
    fs::read_to_string(c.root.join("players").join(player)).unwrap()
}

/// The user does something in the player itself.
fn user(c: &Computer, player: &str, status: &str) {
    let file = c.root.join("players").join(player);
    let mut file = fs::File::options().append(true).open(file).unwrap();
    writeln!(file, "{status}").unwrap();
}

#[track_caller]
fn until_said(c: &Computer, player: &str, what: &str) {
    let now = said(c, player);
    until(&format!("{what:?} from {player}, not {now:?}"), 10., || {
        (said(c, player) == what).then_some(())
    });
}

#[test]
fn the_music_is_back_before_the_text_is_there() {
    let mut c = computer(&[
        ("music", "playing"),
        ("video", "paused"),
        ("film", "stopped"),
    ]);
    c.set("YAPPR_TEST_ENGINE_SECONDS", "2");
    c.start().run(&["start"]);
    until_said(&c, "music", PAUSED);
    wait(0.5);
    assert_eq!(said(&c, "music"), PAUSED);
    c.run(&["stop"]);
    until_said(&c, "music", BACK);
    assert_eq!(c.typed(), "");
    c.until_typed("Words from laptop.");
    assert_eq!(said(&c, "music"), BACK);
    assert_eq!(said(&c, "video"), "paused\n");
    assert_eq!(said(&c, "film"), "stopped\n");
}

#[test]
fn nobody_is_paused_unless_it_is_turned_on() {
    let mut c = Computer::new("laptop").with_model();
    with_players(&mut c, &[("music", "playing")]);
    c.start().dictate(0.6);
    c.until_typed("Words from laptop.");
    assert_eq!(said(&c, "music"), "playing\n");
}

#[test]
fn the_music_comes_back_however_a_recording_ends() {
    // Cancelled.
    let mut c = computer(&[("music", "playing")]);
    c.start().run(&["start"]);
    until_said(&c, "music", PAUSED);
    c.run(&["cancel"]);
    until_said(&c, "music", BACK);
    assert_eq!(c.typed(), "");

    // Ended by itself, at the longest length there is.
    let mut c = computer(&[("music", "playing")]);
    c.start().run(&["start"]);
    until_said(&c, "music", PAUSED);
    c.until_typed("Words from laptop.");
    assert_eq!(said(&c, "music"), BACK);

    // The microphone was pulled out.
    let mut c = computer(&[("music", "playing")]);
    let clip = c.root.join("clip-unplugged.wav");
    let pcm = yappr_core::audio::read_wav(&common::speech("jfk.wav")).unwrap();
    yappr_core::audio::write_wav(&clip, &pcm[..16_000]).unwrap();
    c.set("YAPPR_TEST_MICROPHONE", clip.display().to_string());
    c.start().run(&["start"]);
    c.until_typed("Words from laptop.");
    until_said(&c, "music", BACK);

    // Nobody could transcribe it.
    let mut c = computer(&[("music", "playing")]);
    c.set("YAPPR_TEST_ENGINE", "fail");
    c.start().dictate(0.6);
    until("the failed dictation", 10., || c.history().pop());
    until_said(&c, "music", BACK);
}

#[test]
fn a_tap_or_a_missing_microphone_never_leaves_the_music_off() {
    let mut c = computer(&[("music", "playing")]);
    c.start();
    for _ in 0..8 {
        c.run(&["start"]);
        c.run(&["stop"]);
    }
    c.until_ready();
    wait(A_WHILE);
    let lines = said(&c, "music");
    assert!(lines.ends_with("playing\n"), "{lines}");
    let lines: Vec<_> = lines.lines().collect();
    assert!(lines.windows(2).all(|w| w[0] != w[1]), "{lines:?}");

    let mut c = computer(&[("music", "playing")]);
    c.set("YAPPR_TEST_MICROPHONE", "/there/is/none.wav");
    c.start().run(&["start"]);
    c.until_ready();
    wait(0.3);
    let lines = said(&c, "music");
    assert!(lines == "playing\n" || lines == BACK, "{lines}");
}

#[test]
fn what_the_user_does_meanwhile_counts() {
    let players = ["stopped", "started", "closed", "untouched"];
    let mut c = computer(&players.map(|name| (name, "playing")));
    c.start().run(&["start"]);
    players.iter().for_each(|name| until_said(&c, name, PAUSED));
    wait(A_WHILE);
    user(&c, "stopped", "stopped");
    user(&c, "started", "playing");
    fs::remove_file(c.root.join("players/closed")).unwrap();
    c.run(&["stop"]);
    until_said(&c, "untouched", BACK);
    c.until_typed("Words from laptop.");
    assert_eq!(said(&c, "stopped"), format!("{PAUSED}stopped\n"));
    assert_eq!(said(&c, "started"), format!("{PAUSED}playing\n"));
    assert!(!c.root.join("players/closed").exists());
}

#[test]
fn quitting_in_the_middle_of_a_recording_brings_the_music_back() {
    let mut c = computer(&[("music", "playing"), ("other", "stuck")]);
    c.start().run(&["start"]);
    until_said(&c, "music", PAUSED);
    c.run(&["quit"]);
    assert!(c.wait_for_exit());
    assert_eq!(said(&c, "music"), BACK);
}

#[test]
fn a_stuck_player_does_not_hold_up_the_text() {
    let mut c = computer(&[("music", "playing"), ("stuck", "stuck")]);
    c.start().dictate(0.6);
    c.until_typed("Words from laptop.");
    until_said(&c, "music", BACK);
}
