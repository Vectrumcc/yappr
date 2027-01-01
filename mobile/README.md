# Yappr for Android

Speak on the phone, and a paired computer with Yappr turns it into text, or a
small model on the phone if no computer can be reached. The text appears on the
phone or at the computer's cursor. It started as a copy of
the phone app from [Handy-Mobile](https://github.com/johannSo/Handy-Mobile)
0.13.1.

It's a Tauri 2 app of its own, outside the desktop's Cargo workspace, so building
Yappr for Linux never needs Android.

## Map

Everything is decided in `crates/yappr-phone`, which knows no Android: when to
connect, what is saved, where a text goes, which models the phone offers for
itself (`own.rs`). Start there for anything about behaviour. This folder only
records, types and draws.

- `src/` are the screens, in React. `phone.ts` is their way to Rust, `android.ts`
  the one to Kotlin. `pages/` has a file per tab, `setup/` the first questions.
- `src-tauri/src/lib.rs` has the commands of the screens, `android.rs` what Kotlin
  calls.
- `src-tauri/build.rs` puts the libraries of the speech engine into the app.
  `android.toolchain.cmake` and `.cargo/config.toml` say how they are built.
- `dots/` makes WebAssembly from `crates/yappr-dots` for the screens.
- `src-tauri/gen/android/` is the Android project. Despite its name it's edited by
  hand. In `app/src/main/java/io/github/johannso/yappr/`:
  - `Phone.kt` is the way into Rust and hands out what happens.
  - `Dictation.kt` is one dictation, from the button to the text. The app, the
    keyboard and the bubble each have one.
  - `YapprKeyboardService.kt` is the keyboard. `KeysView.kt` has the keys and the
    fingers on them, `BarView.kt` what is above them, `EmojiView.kt` and
    `EmojiSearch.kt` the emoji, `ClipsView.kt` what was copied. `Autofill.kt` makes
    room for password managers, and `Feel.kt` knows the height and vibration.
    `Typing.kt` is their way into Rust, which decides what a key does and which
    words fit (`crates/yappr-phone/src/typing`).
  - `YapprBubbleService.kt` is the bubble next to a text field, an accessibility
    service. `Blob.kt` draws it and moves it.
  - `MainActivity.kt` tells the screens which permissions are there and opens
    Android's settings.
  - `Theme.kt` is written by a test, as is `src/theme.css`. The colours are in
    `crates/yappr/src/ui/theme.rs`.

## Rules that are easy to break

- **The app ID `io.github.johannso.yappr` never changes.** Android would take it
  for another app. The Kotlin package and the names of the functions in
  `android.rs` contain it as well.
- **Nothing in `android.rs` may panic.** That would end the whole app.
- Release builds are shrunk. What is only found by name needs a rule in
  `proguard-rules.pro`, or only the release breaks.
- **Phones with 32 bits have no speech engine.** Whatever uses it has to build and
  behave without it.
- **A loaded model is the first thing to go.** Android ends the app that takes most
  memory, and that is also the keyboard someone is typing on.
- The screens have their words in place, the keyboard and the bubble in
  `res/values/strings.xml`.

## The keyboard's words

`crates/yappr-phone/words` has a list for each language, which word follows which,
the emoji and their names. This writes them again:

```bash
../scripts/words.py
```

To see whether a change makes the keyboard better, let it type sentences it doesn't
know and compare the numbers:

```bash
../scripts/words.py --sentences /tmp/sentences
cargo run --release -p yappr-phone --example how_well -- /tmp/sentences
```

`FAST=1` only looks at what space does and is much quicker. `SHOW=1` prints what
came out wrong.

For another language, add its list there, its keys to `typing/layout.rs` and its
sounds to `typing/sounds.rs`.

## The phone's own models

`OFFERED` in `crates/yappr-phone/src/own.rs` is what the phone offers, the best one
first, from the list in `assets/models/catalog.json`. docs/decisions.md says how
they were chosen. To compare models, give each the same speech, a folder with WAV
files and a `list.tsv` that has a file and what is said in it on each line:

```bash
cargo run --workspace --example small_models -- cohere-transcribe-2.0-nano-Q4_K_M.gguf speech/de de
```

It prints how many words were wrong, how fast it was and how much memory it took.
`LONGEST=20` splits recordings as the phone does. The numbers in docs/decisions.md
are from the first sentences of the test part of
[FLEURS](https://huggingface.co/datasets/google/fleurs), which is under CC BY 4.0.
Its files work as they are.

## Building

You need Rust, [Bun](https://bun.sh), CMake, JDK 21 and the Android SDK with
platform 37 and an NDK. The first build compiles the speech engine, which takes a
few minutes for each kind of processor.

```bash
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android wasm32-unknown-unknown
```

```bash
export ANDROID_HOME="$HOME/Android/Sdk" NDK_HOME="$HOME/Android/Sdk/ndk/<version>" JAVA_HOME=/usr/lib/jvm/java-21-openjdk
```

In this folder:

```bash
bun install
```

For the emulator:

```bash
bun run tauri android build --debug --target x86_64 --apk
```

For phones:

```bash
bun run tauri android build --target aarch64 --target armv7 --apk
```

The APK is in `src-tauri/gen/android/app/build/outputs/apk/`. A release build is
only signed if `src-tauri/gen/android/keystore.properties` names a key:

```properties
storeFile=/home/you/yappr-android.jks
password=…
keyAlias=yappr
```

Every update has to be signed with the same key, so keep it safe. It never
belongs in the repository.

## On the emulator

Turning on the keyboard and the bubble without going through the settings:

```bash
adb shell ime enable io.github.johannso.yappr/.YapprKeyboardService && adb shell ime set io.github.johannso.yappr/.YapprKeyboardService
```

```bash
adb shell settings put secure enabled_accessibility_services io.github.johannso.yappr/io.github.johannso.yappr.YapprBubbleService
```

A model for the phone itself works there too, but more slowly than on the computer
around it: emulators run without some of the instructions that make it fast.

An emulator hears nothing. A debug build takes speech from a file instead, 16 kHz
with 16 bits and one channel, without a header:

```bash
tail -c +45 ../assets/speech/jfk.wav > /tmp/speech.pcm && adb push /tmp/speech.pcm /data/local/tmp/ && adb shell "run-as io.github.johannso.yappr sh -c 'mkdir -p files; cat /data/local/tmp/speech.pcm > files/speech.pcm'"
```
