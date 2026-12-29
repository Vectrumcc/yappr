# Yappr for Android

The phone app: speak on the phone, and a paired computer with Yappr turns it
into text. It started as a copy of the phone app from
[Handy-Mobile](https://github.com/johannSo/Handy-Mobile) 0.13.1.

It's a Tauri 2 app of its own, outside the desktop's Cargo workspace, so
building Yappr for Linux never needs Android.

**Still to do:** it speaks Handy's protocol, in `handy-link/`, and can't pair
with Yappr yet. That folder goes away once the app uses Yappr's own.

## Map

- `src/` are the screens, in React: pairing, setup and settings.
- `src-tauri/src/lib.rs` keeps the connection to the computer for the screens.
- `src-tauri/src/keyboard.rs` does the same for the keyboard and the bubble,
  each with a connection of its own. Android runs them as services, often
  without the app itself.
- `src-tauri/gen/android/` is the Android project. Despite its name it's edited
  by hand. In `app/src/main/java/io/github/johannso/yappr/`:
  - `YapprKeyboardService.kt` is the keyboard: a microphone instead of letters.
  - `YapprBubbleService.kt` is the bubble next to a text field, an accessibility
    service. `Blob.kt` draws it and moves it.
  - `Recorder.kt` is the microphone of both, `PhoneLink.kt` their way into Rust.
  - `MainActivity.kt` tells the setup which permissions are there and opens
    Android's settings.

## Rules that are easy to break

- **The app ID `io.github.johannso.yappr` never changes.** Android would take it
  for another app. The Kotlin package and the names of the functions in
  `keyboard.rs` contain it as well.
- **Nothing in `keyboard.rs` may panic.** That would end the whole app.
- The pairing is in `desktop.json`, in the app's private storage. The app, the
  keyboard and the bubble all read it, so its path is in Rust and in Kotlin.
- Release builds are minified. What is only found by name needs a rule in
  `proguard-rules.pro`, or only the release breaks.
- The screens' texts are in `src/locales/en.json`, those of the keyboard and the
  bubble in `res/values/strings.xml`.
- If the setup gains a step, raise `SETUP_VERSION` in `src/lib/setup.ts`.

## Building

You need Rust, [Bun](https://bun.sh), JDK 21 and the Android SDK with platform
37 and an NDK.

```bash
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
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
