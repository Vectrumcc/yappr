# Yappr for Android

Speak on the phone, and a paired computer with Yappr turns it into text. The
text appears on the phone or at the computer's cursor. It started as a copy of
the phone app from [Handy-Mobile](https://github.com/johannSo/Handy-Mobile)
0.13.1.

It's a Tauri 2 app of its own, outside the desktop's Cargo workspace, so building
Yappr for Linux never needs Android.

## Map

Everything is decided in `crates/yappr-phone`, which knows no Android: when to
connect, what is saved, where a text goes. Start there for anything about
behaviour. This folder only records, types and draws.

- `src/` are the screens, in React. `phone.ts` is their way to Rust, `android.ts`
  the one to Kotlin. `pages/` has a file per tab, `setup/` the first questions.
- `src-tauri/src/lib.rs` has the commands of the screens, `android.rs` what Kotlin
  calls.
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
  - `Updates.kt` hands a new version of the app to Android. It's in `src/updates`,
    and `src/withoutUpdates` has the one that does nothing, see below. What may be
    installed and when is in `crates/yappr-phone/src/update`.
  - `MainActivity.kt` tells the screens which permissions are there and opens
    Android's settings.
  - `Theme.kt` is written by a test, as is `src/theme.css`. The colours are in
    `crates/yappr/src/ui/theme.rs`.

## Rules that are easy to break

- **The app ID `io.github.johannso.yappr` never changes.** Android would take it
  for another app. The Kotlin package and the names of the functions in
  `android.rs` contain it as well.
- **Nothing in `android.rs` may panic.** That would end the whole app.
- **Android gets no new version that wasn't checked.** The signature comes first, then
  package, version and key, and the bytes that Android gets are counted once more
  on their way. Only debug builds may get versions from somewhere else than GitHub.
- Release builds are shrunk. What is only found by name needs a rule in
  `proguard-rules.pro`, or only the release breaks.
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

## Building

You need Rust, [Bun](https://bun.sh), JDK 21 and the Android SDK with platform
37 and an NDK.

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

A store that updates its apps itself doesn't want them to do it too. With this, the
app has nothing of it, neither the permission to install apps nor GitHub's address:

```bash
YAPPR_WITHOUT_UPDATES=1 bun run tauri android build --target aarch64 --target armv7 --apk
```

## On the emulator

Turning on the keyboard and the bubble without going through the settings:

```bash
adb shell ime enable io.github.johannso.yappr/.YapprKeyboardService && adb shell ime set io.github.johannso.yappr/.YapprKeyboardService
```

```bash
adb shell settings put secure enabled_accessibility_services io.github.johannso.yappr/io.github.johannso.yappr.YapprBubbleService
```

An emulator hears nothing. A debug build takes speech from a file instead, 16 kHz
with 16 bits and one channel, without a header:

```bash
tail -c +45 ../assets/speech/jfk.wav > /tmp/speech.pcm && adb push /tmp/speech.pcm /data/local/tmp/ && adb shell "run-as io.github.johannso.yappr sh -c 'mkdir -p files; cat /data/local/tmp/speech.pcm > files/speech.pcm'"
```

## Trying an update

A debug build can get its versions from a pretended GitHub. A release build doesn't
have that code. You need two versions signed with the same key, which debug builds on
one computer are:

```bash
bun run tauri android build --debug --target x86_64 --apk --config '{"version":"9.9.9"}'
```

1. Put that APK into a folder as `download/v9.9.9/yappr-9.9.9-android.apk`, and sign
   it with a minisign key made for this, never the real one:

   ```bash
   minisign -G -E -W -p test.pub -s test.key && minisign -S -s test.key -m yappr-9.9.9-android.apk -t "yappr 9.9.9 android"
   ```

2. Next to `download`, make a file `releases` like the answer of GitHub, with the size
   of both files in bytes:

   ```json
   [{"tag_name": "v9.9.9", "body": "**Something new.**", "assets": [
     {"name": "yappr-9.9.9-android.apk", "size": 123},
     {"name": "yappr-9.9.9-android.apk.minisig", "size": 123}]}]
   ```

3. Serve that folder, and let the emulator get there:

   ```bash
   python3 -m http.server 5599 --bind 127.0.0.1 & adb reverse tcp:5599 tcp:5599
   ```

4. Tell the app, with the second line of `test.pub`, and start it again. Without
   `update.json` it looks right away:

   ```bash
   echo '{"address": "http://127.0.0.1:5599", "key": "RW…"}' | adb shell "run-as io.github.johannso.yappr sh -c 'cat > yappr/update-source.json; rm -f yappr/update.json'"
   ```
