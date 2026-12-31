# Yappr in Blood

The plan for rewriting Yappr from Rust to [Blood](https://github.com/anomalyco/blood).
`prompt.md` starts the agents, `ledger.tsv` says which unit owns which file.

## What counts as done

- Every line of the ledger is `done`: each function, constant and test of the Rust
  file has a counterpart in Blood, or a sentence that says why it needs none.
- The black-box tests in `crates/yappr/tests` pass against the Blood program.
- Rust and Blood versions of Yappr work with each other: pairing, dictating, typing.
- A Rust version updates itself to the Blood version and can go back, with its
  settings, history and paired computers.
- The program runs on a processor without AVX.
- `docs/manual-test.md` has been gone through by a person.

"Line by line" means that nothing is left out, not that the syntax is copied. Blood
has no `dyn`, no stored closures that capture and no async, and `pkg/ui` isn't GPUI.
There, the behaviour is carried over and the shape is new.

## What was checked, with Blood 0.0.28

| Question | Answer |
|---|---|
| Does the compiler run without AVX2? | No: "CPU ISA level is lower than required". Agents need x86-64-v3. |
| Do its programs run without AVX? | A hello world does with `BLOOD_CPU=generic`. With the default it dies with "Illegal instruction". |
| Layer-shell for the pill? | Yes, `ui.Window.open_layer`. |
| SQLite, WebSocket frames, TOML, JSON, tar, gzip? | Yes, in `std` or `pkg`. |
| TLS that accepts a certificate by its fingerprint? | No, [#5896](https://github.com/anomalyco/blood/issues/5896). Yappr's pairing needs it. |
| D-Bus? | No, [#170](https://github.com/anomalyco/blood/issues/170). GNOME and pausing music need it. |
| Microphone? | No, [#610](https://github.com/anomalyco/blood/issues/610). |
| Android? | arm64 only, from Android 9. Yappr also supports 32-bit phones and Android 8. |

Blood calls itself early pre-alpha, promises no compatibility before 1.0, and says that
its ownership checker still accepts some unsafe programs. So the Rust version keeps
shipping from `main` until the last gate.

## Decisions

1. **Everything happens on the branch `blood`,** in the folder `blood/`. `main` and
   `crates/` stay as they are, except for the test hooks in unit X1. The Rust code is
   the reference and is only removed at the end.
2. **The compiler is pinned to 0.0.28** in `workspace.blood`. Only the coordinator
   raises it, between waves, in a pull request of its own.
3. **`BLOOD_CPU=generic` for every build and test.** CI also starts the program with
   `qemu-x86_64 -cpu Westmere`. Searching the binary for AVX doesn't work: AWS-LC and
   the engine contain it and choose at runtime.
4. **`pkg/ui`, `pkg/ui/app` and `pkg/tls/awslc` are copied into `blood/vendor/`.** As
   fetched packages they refuse `wgpu-native` outside `/usr/local`, and they need
   patches. Each patch is one commit that names its issue. Their other dependencies
   stay `source: .Blood`.
5. **C libraries stay where a mistake would cost someone their data:** SQLite's own C
   code for the history and AWS-LC for TLS and signatures. Not `bsqlite`,
   `tls.Unaudited` or `crypto.Unaudited`. The engine stays `libtranscribe`, through
   its C header.
6. **Traits become services.** `Microphone`, `Inserter`, `Players` and `Engine` are
   each a `service` with a real layer and a pretended one.
7. **Two programs instead of `debug_assertions`.** `yappr.main` is what people get.
   `yappr.dev.main` also knows the variables that weaken updates. CI fails if the
   finished program contains `YAPPR_TEST_RELEASES` or `YAPPR_TEST_UPDATE_KEY`.
8. **A recording is in a private file from its first moment.** In Rust a panic ends one
   thread, in Blood a trap ends the program, and `defer` doesn't run. The file is
   deleted once the text is safe. One that is left over goes into the history as
   failed. Recordings of paired computers still stay in memory only.
9. **Kotlin stays for what Android requires:** the keyboard and accessibility services,
   the activity, the recorder, autofill, and the views in them. Rust and React behind
   and around it are replaced.

## Traps for whoever writes the code

- Integer overflow, `v[i]` out of bounds and slicing inside a UTF-8 character end the
  program, in finished builds too. Whatever comes from outside is checked first.
- Rust's `wrapping_`, `saturating_` and `checked_` calls are there for a reason. Each
  needs its counterpart.
- `Map` and `Set` can be flooded. Keys that come from the network go into
  `std.SecureMap`.
- `with_timeout` can't interrupt C code. Anything slow in C runs in a task of its own,
  never on the hub's or the window's.
- Known gaps of the window on Linux:

| Gap | What it means here |
|---|---|
| [#9248](https://github.com/anomalyco/blood/issues/9248) | Nothing is drawn with `lavapipe`, so agents see no window. Has a patch. First of all. |
| [#13742](https://github.com/anomalyco/blood/issues/13742) | The app ID has to be `yappr` and `yappr-overlay`. |
| [#8640](https://github.com/anomalyco/blood/issues/8640) | An overlay can't be clicked, but the pill has "Retry". |
| [#2325](https://github.com/anomalyco/blood/issues/2325) | Every window makes its own GPU device, so the pill comes late. |
| [#180](https://github.com/anomalyco/blood/issues/180) | `libwgpu_native.so` has to be shipped in `lib/`. Blood refuses `$ORIGIN`, so `patchelf` sets it after the build. |
| [#13425](https://github.com/anomalyco/blood/issues/13425) | No title bar on GNOME. |
| [#175](https://github.com/anomalyco/blood/issues/175) | Blurred at 125% and 150%. Has a patch. |
| [#173](https://github.com/anomalyco/blood/issues/173), [#174](https://github.com/anomalyco/blood/issues/174) | No screen reader and no input methods. |
| 128 triangles per `v.canvas` | A display has 741 dots. `v.tris` or rounded boxes instead. |

## How it's checked

1. **The tests that exist.** X1 lets `crates/yappr/tests` start any program, through
   `YAPPR_TEST_PROGRAM`. They start the finished program and read its files with Rust,
   so they also show that settings and history stay readable. There are 53.
2. **Mixed pairs.** `YAPPR_TEST_OTHER_PROGRAM` gives the second computer the other
   version. `crates/yappr-phone/tests` runs against the Blood server, for phones that
   aren't updated.
3. **Comparing with Rust.** `crates/yappr-oracle` reads a line of JSON and answers with
   what the Rust function returns. Each unit adds its functions in a file of its own
   and compares both on given and random input.
4. **The tests inside the crates,** 460 of them, are ported with their unit under the
   same sentence as a name.
5. **Pictures.** Every page in light and dark, on a headless Sway with `grim`, next to
   the one from the Rust version.

## Gate 0: does it work at all?

Nine small programs. Nothing else starts until all have passed or the owner has
decided what happens instead. Each ends in a command that succeeds or fails.

| Unit | Has to show |
|---|---|
| S1 | A container with Blood 0.0.28, Clang 19 or newer, `wgpu-native` v29, `lavapipe`, Sway, `grim`, QEMU, `patchelf` and Rust. Finished programs run on Ubuntu 22.04. |
| S2 | With the patches for #9248, #13742 and #8640: a window and a pill on headless Sway. The pill takes no keyboard, its button works, and 57 by 13 moving dots are drawn. |
| S3 | TLS 1.3 by fingerprint, whole and first half, Blood to Rust and back. The wrong certificate is refused before anything is sent, and so is a right one without its key. |
| S4 | `libtranscribe` through its C header: `assets/speech/jfk.wav` gives the same text as in Rust, stopping works, and the modules are found in `lib/`. |
| S5 | A microphone through PulseAudio, then ALSA, in the order of `handy-recorder`. Listed, recorded at 16 kHz, unplugged. Tested with a pretended source in PipeWire. |
| S6 | D-Bus on a private bus: calls, properties, signals, and offering an object. [blood-bluetooth](https://github.com/Dgies1/blood-bluetooth/tree/main/pkg/dbus) has a client to look at. |
| S7 | A history written by Rust is read, changed and read by Rust again, with WAL, `secure_delete` and both programs at once. |
| S8 | S2 to S7 linked into one program that starts under `qemu-x86_64 -cpu Westmere`. |
| S9 | A Blood library for `android-arm64` that Kotlin calls in the emulator or on a phone. A trap in it must not end the app without a word. |

## The units

Each unit is one agent, one branch and one pull request into `blood`. Lines are Rust,
tests included. The files are in `ledger.tsv`.

**Wave 1: no dependencies among each other**

| Unit | What | Lines |
|---|---|---|
| X1 | Test hooks, `crates/yappr-oracle`, CI for `blood/` | new |
| D1 | Dots | 512 |
| L1 | Codes, files, audio, languages, who is paired | 1165 |
| L2 | Protocol messages | 489 |
| C1 | Paths, subprocesses, clock, machine, service, IPC | 1219 |
| C2 | Settings, setup, vocabulary | 1309 |
| C3 | Key combinations and Hyprland lines | 1444 |
| C4 | Catalogue, grades, recommendation | 1154 |
| C6 | Dictation state machine and view | 769 |
| F1 | Keyboard: words, guessing, gliding, sounds | 3132 |

**Wave 2: needs wave 1 and gate 0**

| Unit | What | Lines |
|---|---|---|
| L3 | TLS and client | 874 |
| C5 | Downloads and history | 1002 |
| C7 | Engine and worker | 1446 |
| C8 | Recorder, with decision 8 | 184 |
| C9 | Inserting | 1996 |
| C10 | Pausing music | 1621 |
| C12 | Pretended GNOME, for tests | 1145 |
| C13 | Moving in from Handy | 1900 |
| C15 | Updates | 984 |
| U1 | Colours, building blocks, dots, pill, QR code | 1789 |
| F2 | Keyboard: what a key does | 4201 |

**Wave 3**

| Unit | What | Lines |
|---|---|---|
| C11 | GNOME | 2037 |
| C14 | Server | 1537 |
| F3 | Phone: connections, history, words | 2191 |

**Wave 4: one agent, alone**

| Unit | What | Lines |
|---|---|---|
| C16 | The hub | 2884 |

**Wave 5**

| Unit | What | Lines |
|---|---|---|
| P1 | Command line, background, session, fakes | 670 |
| U2 | Main window, menu, picker, dictation page | 1911 |
| U3 | Setup | 2174 |
| U4 | History, vocabulary and updates pages | 1288 |
| U5 | Models and grades pages | 869 |
| U6 | Computers and GNOME pages | 944 |
| U7 | Settings and inserting pages | 844 |
| M1 | What Kotlin calls, and the dots in WebAssembly | 951 |
| M2 | Phone screens, from React to `ui.android` | 3358 |

**Wave 6: the end**

| Unit | What |
|---|---|
| T1 | The black-box tests in Blood (1901 lines). The Rust ones stay until the end. |
| R1 | `scripts/`, packages, AppImage, licences, CI and release workflow |
| R2 | From Rust 1.4.0 to Blood and back, through the real launcher, also when the new version doesn't start |
| R3 | `README.md`, `CLAUDE.md`, `docs/decisions.md` |
| R4 | Removes `crates/`, the oracle and `docs/blood/`. Only after the owner agreed. |

## Gates

| After | Has to pass |
|---|---|
| Gate 0 | S1 to S9 |
| Wave 3 | All ported tests, all comparisons, mixed pairs over TLS |
| Wave 4 | The program without a window: `one_computer`, `two_computers`, `media`, `phone`, `updates`, all 53 |
| Wave 5 | The same with a window, all pictures, a day of random dictations without a trap |
| Wave 6 | Everything at the top of this page |

At each gate the coordinator writes to the owner and waits.

## For the owner

- **Phones.** Blood can't build for 32-bit phones or Android 8. By default M1 and M2 make
  an arm64 app next to the current one, and the Rust phone app isn't removed.
- **When to stop.** If S3, S4 or S8 fails, there's no useful Yappr in Blood yet. The
  others can be worked around.
- **By hand.** Real microphones, GNOME, graphics cards, Wi-Fi and phones are in
  `docs/manual-test.md`. No agent can do these.
