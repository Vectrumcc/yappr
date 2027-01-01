# Decisions

What the plan for Yappr 1.0 left open, what was chosen, and why. The first part
lists what the old app could do that this one can't.

## Gone since the old Yappr

Left out on purpose for now:

- Tray icon, and with it "Pause dictation". Closing the window leaves Yappr
  running; "Quit" is in Settings.
- The endpoint and plugin for OpenClaw.
- Inserting through `libei`.
- Per-app styles.
- The choice of theme. Yappr follows the system's light or dark mode.

Also missing, because the mockup doesn't have it or nothing needs it any more:

- `--settings`, `--wizard`, `--debug`, `--subscribe`, `--reload`,
  `--print-shortcuts`, `--purge-logs`, `--update-lock`, `--bench`, `--replay`.
  The window, `yappr status` and Settings → Shortcuts take their place.
- Debug recordings of every dictation. Nothing you say is written to a log.
- Capital letters and full stops added by Yappr itself. Most of the new models
  write them themselves.
- Lines for Hyprland's old `.conf` format. Current Hyprland uses Lua.
- X11, which the old one supported in part.
- The old speech models. They are in another format. Their files stay.

The old design documents described code that is gone, so they are gone as well.
They are in the git history before 1.0. `data/` is untouched.

## Dictation

- **Talking again while the last one is still being transcribed** starts a new
  recording at once. The texts are inserted in the order they were spoken.
- **Cancel** throws away the current recording. If there is none, it stops
  everything that isn't at the cursor yet. Text that is being inserted can't be
  stopped halfway.
- **"Try again" in the history** puts the text into the history, not at the
  cursor, because by then the cursor is somewhere else. "Retry" on the pill does
  insert it.
- **Letting go of a combination** ends the recording in whatever order its keys
  go up. Hyprland's plain `release` lines don't manage that, so the ones Yappr
  shows have more options, and remember whether they started something.
  `shortcuts.rs` explains each.
- **A modifier on its own**, such as Right Ctrl, works too. It has to be typed,
  because the window can't tell left from right. AltGr only counts after a
  moment, so it still types.
- **Risky keys**, such as a single letter or Ctrl+C, get a warning and can be
  used anyway. If Omarchy uses a combination itself, the lines free it first.
- **Cancelling** is Shift and the key, or has keys of its own. If Shift is in
  the key already, Ctrl comes on top instead.
- **Pasting** uses Ctrl+Shift+V in terminals and Ctrl+V everywhere else, unless
  you choose the keys yourself. The clipboard is put back afterwards.
- **Shift+Insert** pastes the selection in many terminals and the clipboard in
  other apps, so the text is put into both for a moment, as in Handy.
- **The ways to insert and the tools** are those of Handy. Text only goes to
  their standard input. An old `kwtype` can't read it there, and `ydotool` leaves
  out everything that isn't on a US keyboard, so in these cases Yappr pastes.
- **Another tool only takes over if the one before didn't start.** One that
  failed or hung may have typed half of the text, and trying again would insert
  that half twice. The text goes to the clipboard instead.
- **`wtype` types longer texts in several runs.** It numbers its keys in the order
  the characters appear. Chromium and Electron apps look at the number of anything
  that isn't a plain letter or digit, so the 14th different character was Backspace
  and "später" became "ster". A new run starts counting again.
- **`dotool` and `xdotool`** don't call it a failure when they leave characters
  out. Yappr does, and copies the text.
- **A script of your own** also gets the text on its standard input, unlike in
  Handy. Nothing it prints is logged, and it's stopped after 30 seconds.
- **"Clipboard only"** is Handy's "None". There, the text would be lost without a
  history.
- **The pill** opens a window only while it shows something, so an idle Yappr
  can't be in the way of anything.
- **If the desktop goes away**, for example when you log out with lingering on,
  the process starts itself again without a window. GPUI can't move from one
  desktop to the next.
- A recording can be at most 30 minutes, also from the settings file, because
  that is what a sharing computer accepts.
- **Pausing music and videos** is off at first. Players are reached through MPRIS
  on the session's D-Bus, only with "Pause" and "Play" and never with
  "PlayPause", which can start something. It never asks what is playing.
- The music goes on once the microphone is closed, so that it isn't recorded.
  It doesn't wait for the text.
- Whoever is started, stopped or closed during a recording is left alone
  afterwards. In the first second, a player that says it plays is taken for one
  that is slow to pause.
- A player has a second to answer, and nobody waits for it: not the recording,
  not the text, not the other players. Quitting waits half a second for the
  music to be back.
- If a browser speaks for itself, its Plasma helper isn't told as well.

## Clean-up

- **The model is Utter's Qwen3 1.7B** (`hpal007/utter-dictation-cleanup-GGUF`,
  Apache 2.0, Q6_K, 1.4 GB), with a short task of our own instead of the one it was
  trained with: as good in English, better in German, and quicker to read. Seven
  models did the same 32 English and 32 German sentences with fillers, corrections,
  numbers, names and wrong grammar. "Good" means that everything that has to be
  there is, and everything that has to go is gone. On an i7-10510U, with llama.cpp:

  | Model | English | German | Typical sentence |
  |---|---|---|---|
  | **Utter 1.7B, our task** | 28 | 29 | 2.2 s |
  | Utter 1.7B, its own task | 29 | 27 | 2.5 s |
  | liangyue36's dictation-polish 1.7B | 28 | 28 | 2.8 s |
  | Herald 1.7B | 25 | 26 | 3.0 s |
  | S1-mini, for German as well (`de-v3`) | 24 | 24 | 0.5 s |
  | S1-mini | 25 | 24 | 0.6 s |
  | liangyue36's dictation-polish 0.6B | 23 | 22 | 1.2 s |
  | Qwen3.5 0.8B, not trained for it | 17 | 20 | 3.4 s |
  | Qwen3 1.7B, not trained for it | 10 | 27 | 1.5 s |

- **In Yappr itself** a typical sentence takes 1.1 s on that laptop, nine in ten take
  less than 1.8 s, and 180 words take 13 to 22 s. The model is loaded in 2 to 5 s and
  needs 1.6 GB, most of which the system can drop. Of those 64 answers and two long
  ones, the check used 60 as they were, put a word back in three, and refused three
  that had left something out.
- **S1-mini, which the old Yappr had,** is four times as fast, but fixes no grammar,
  leaves "Ähm" at the start, and made 11 out of "zwölf" and "Sie" out of "du". The
  models that weren't trained for it answer, translate and write poems. liangyue36's
  makes lists and leaves out halves of sentences.
- **The model runs in a process of its own,** which is this program with a hidden
  command. A crash, a hang or too little memory there costs one text its clean-up
  and nothing else. It ends with Yappr, and is the first to go if the system runs
  out of memory.
- **There is no llama.cpp in here.** It brings another version of ggml than the
  speech engine, with the same names. `clean_up/qwen.cpp` only knows this one kind of
  model and runs on the engine's ggml, so the modules for each processor count for
  it as well, and packages need nothing new.
- **On the processor only.** The graphics memory belongs to the speech model.
- **Nobody trusts the answer.** `clean_up/check.rs` compares it with what was said,
  word by word and each sentence alone. Only fillers, small words, repetitions and
  what was corrected may go. Only small words and other forms of spoken ones may be
  new. Numbers count by their value. Names, addresses, who is meant, "not" and
  questions have to stay. A sentence that fails stays as it was spoken, and the
  others are still used. When in doubt it refuses, so sometimes a good answer isn't
  used.
- **A phrase that a speech model repeats over and over** is still taken out for
  everyone, with clean-up or without. That is `repetition.rs`, which needs no model.
- **What looks like an instruction is only text.** The model could still fall for it.
  Then its answer has other words, and isn't used.
- **It comes first,** before the vocabulary, and before everything else that changes a
  text: the model was trained with what speech models write, and what comes later
  has the last word. The vocabulary also corrects what the model writes.
- **Who has it:** dictations here, those a paired computer transcribed, "Try again",
  "Retry", the trial in setup, and what a phone types on this computer. Always on the
  computer whose user turned it on, and once.
- **Who doesn't:** a computer that only transcribes for another, or it would happen
  twice or against the other's wishes. Text that stays on the phone, which has no
  such setting. `yappr transcribe`, which leaves out the vocabulary as well, because
  it shows what a model hears.
- **Under four words** there is nothing to clean up. Other languages than English and
  German stay as they are, because the check can't judge them. Long texts go to the
  model in pieces of whole sentences up to 60 words, never across a line break. A
  sentence with more than 150 words stays as it was spoken.
- **5 seconds and 0.2 more per word,** 30 at most, and 15 for a phone, which waits 45
  seconds including the typing. What is done by then is used, and the rest stays as
  it was spoken. After two failures in a row the texts go straight to the cursor for
  10 minutes, so that a slow computer doesn't make everyone wait each time. A model
  that was only slow to load goes on loading and is there for the second one.
- **The helper starts when you begin to speak,** so the model is loaded by the time
  the text comes. It's released together with the speech model, after
  `unload_model_after_seconds`.
- **The original in the History** is what would have been inserted without clean-up.
  It's an extra column that older versions don't mind, so the database keeps its
  number.
- **The model isn't on the Models page.** That list is Handy's and is about speech.
  The file lies in the same folder and is checked in the same way.

## GNOME

- **Text goes into the focused field through AT-SPI first,** then by pasting with
  the keyboard of the RemoteDesktop portal, then it stays on the clipboard. The
  next way is only tried if the one before certainly did nothing. If an app
  doesn't answer, or says yes and the text doesn't show up, the text is copied
  and nothing else is tried.
- **The portal's keyboard only pastes.** Mutter leaves out letters that aren't on
  the current keyboard layout, without an error.
- **The clipboard isn't put back after pasting there.** GNOME never says whether a
  paste worked, for example with a keyboard layout that has no V. So the text can
  still be found.
- **Keys you chose yourself** are pressed with the same keyboard. For Shift+Insert
  the text is put into the selection as well, as on other desktops.
- If something is selected, Yappr pastes, because AT-SPI would insert next to the
  selection instead of replacing it. If two apps say they have the keyboard,
  neither gets the text through AT-SPI.
- **Accessibility isn't turned on by Yappr.** It shows the line that does it. While
  it's off, Yappr doesn't look at other apps at all.
- **The key belongs to GNOME** once it has been granted, and can only be changed
  there. Yappr asks for it when you click, never by itself. The key that cancels
  comes with it.
- **No pill.** A normal window on GNOME can take the keyboard, and the text would
  end up in it. Problems become notifications.
- The keyboard's session is opened for each paste and closed after it, or GNOME
  would show that the screen is being controlled all the time. If you allow it
  without letting GNOME remember, it stays open until Yappr quits.
- The answers are in `~/.local/state/yappr/gnome.json`.

## Models

- **`dynamic-backends`** builds one engine module per kind of processor and
  picks the best at runtime. This is how one build works without AVX and still
  uses AVX2. Checked with an emulated processor of each kind.
- Whisper and similar models get at most the length they allow. Longer
  recordings are cut at pauses.
- The "Small" filter shows models up to 550 MB.
- A model stays in the list to download while one of your computers doesn't have
  it. The one in use has no delete button.
- For models that may not be used for work, Yappr suggests a free relative. You
  can still download the other one.
- The grades from A to F have the limits of Handy's `@handy-computer/models`
  0.5.0, with plus and minus, so both apps say the same. They come from the same
  measurements as the recommendation but don't change it. The window shows only
  letters and words, no percentages. More than five languages share one grade,
  from the geometric mean of their mistakes.
- The estimate for your hardware compares cores, clock speed and instruction set
  with the computer in Handy's benchmark. For graphics cards, it knows the big
  families. Once a model is installed, it's measured.

## Several computers

- Every message is JSON, and audio is sent as raw samples. Both sides say which
  version of this they speak. One version apart works.
- **Limits of a sharing computer:** 10 seconds to sign in, 32 callers that
  haven't yet and 8 of them per address, 2 connections per paired computer,
  8 recordings at once and an hour of sound together per connection, 30
  minutes per recording, 256 KiB per message. Of the 16 places in the queue, 4
  are kept for the computer's own dictations.
- Wrong codes are limited to 8 per address in 5 minutes and 40 in total. Wrong
  tokens aren't: they can't be guessed, and a computer that was removed keeps
  trying its old one, which would lock it out of pairing again.
- Someone in your network can still keep new connections out by calling all the
  time. Nothing they send is used, and open connections stay.
- Only one pairing code is valid at a time, and only while Yappr runs. It has a
  checksum, so a typo is recognised without asking anyone.
- **The code contains up to four IP addresses and no name.** Many networks and
  phones can't look up `name.local`, or need seconds for it. Without a network
  there is no code. `name.local` is learned while connected, like later addresses,
  to find a paired computer again when the router gave it another address.
- While the name of a computer is still being looked up, addresses that failed are
  tried again. A lookup can take longer than a dictation waits.
- A client answers a lost connection within 12 seconds. A dictation gives up on
  connecting after 2 seconds, and waits 60 seconds plus ten times its length for
  the text.
- If the desktop is known to be off and this computer may step in, it starts at
  once and says so on the pill.

## Phone

- **It started as a copy of the author's Handy-Mobile** and kept how its bubble
  and keyboard work. What it says to the computer is Yappr's own protocol, so the
  computer needs no second open port.
- **Everything it decides is in `yappr-phone`,** without Android, so that it can be
  tested together with the real program. App, keyboard and bubble run in one
  process and share one connection to each computer.
- **The phone is connected to all its computers at once** while it's in use. So it
  knows who is there and doesn't have to wait for one that is off.
- **Any computer may transcribe, only the chosen one types.** If the chosen one is
  off, has no model or fails, the next one gets the whole recording. Text for a
  cursor never goes to another computer, because someone else may sit there. It's
  copied on the phone. Which cursor is meant is settled when speaking starts.
- A computer that was just paired is the chosen one. If the chosen one is
  forgotten, text stays on the phone until someone chooses another.
- **A second tap on stop does nothing.** It used to throw the dictation away, and
  fingers do tap twice. In the bubble only holding it does that, and longer than
  it takes to start. In the app the cross isn't next to the button: it appeared
  under the finger that had just started, and took the tap for stop. For half a
  second after stop a tap doesn't start anything new either, in case the text is
  faster than the finger.
- **A recording is in a file from its first moment** and only goes away once its
  text is saved, because Android may end the app at any time. One that was cut
  off that way waits in the History.
- **Text for the computer comes to the phone first.** Only then does the phone ask
  the computer to type it, once. If the answer gets lost, the text may be there or
  not, so it's copied on the phone and the phone says to look. The computer also
  ignores a text it had already.
- **Typing is off until someone turns it on,** for each phone. Line breaks become
  spaces, because in a terminal they would run a command.
- **A locked screen** is asked about in each desktop's own way, since programs that
  lock Hyprland don't tell logind. If a desktop doesn't answer, that counts as
  locked. On others, such as Sway, Yappr looks for the known programs that lock.
- The connections end 20 seconds after the app, keyboard or bubble is gone.
- **Off in the app's Settings means off in Android.** The bubble gives back its
  access instead of only hiding, so Android has to allow it again. No app may turn
  off a keyboard, so Yappr hides its own from Android, which remembers that it was
  allowed. While it's off, it isn't in Android's list of keyboards.
- **The keyboard's bar shows the dots, and the keys stay.** The check mark is where
  the microphone was and the cross at the other end, for the same reason as in the
  app. A text that arrives in the middle of a word goes behind it, and that word
  stays as it was typed.
- **What a key does is decided in Rust,** in `yappr-phone/src/typing`, so that whole
  sentences can be typed in a test. Kotlin gets a list of edits.
- **The words are those of Android's own keyboard, corrected with sentences.** They
  are text that can be read and compared. Their German list lacks nearly all words
  that begin with an umlaut, second spellings such as Essen, and how people write to
  each other: "ich" was rarer than "Band". `scripts/words.py` counts 5 million
  sentences of Tatoeba and Common Voice, which may be used freely, and also which
  word follows which. Word lists with a share-alike licence were left out.
- **A word that exists is only corrected if another one is far likelier** after the
  words before, and the finger nearly hit it. Two German words in one may be a word,
  the likelier the more common both are.
- **The next word can still change the one before.** "Ill" may be right until "call"
  follows. Then both are looked at together, the bar shows both, and Delete brings
  both back. Only the last word is, never one that someone picked or put back, and
  only where the field says what is in it.
- **Pairs and threes of words, and no neural network.** The lists add about 6 MB to
  the download. Twice as many made hardly a difference, and all threes together
  brought 0.2 points, so a network wouldn't have changed much either.
- **An unknown word is only corrected if the other one is likelier than a new word
  with these letters.** So names and slang stay, and more so with a capital.
- **What the finger nearly hit counts,** not only which key it was.
- **A new word has to be typed three times** until it's suggested, because the first
  times it could be a slip. Undoing a correction counts at once.
- **Nothing is learned from dictations,** nor from passwords, addresses and private
  tabs. The file has no times in it, and what is rare is forgotten first.
- **The bar says that there is something to paste, not what.** The clipboard is only
  read when someone taps it. Whoever turns on "Keep what I copy" wants it read. Then
  it's kept in memory for an hour, and only what is pinned is written down. What an
  app marks as private never is, nor what comes from a private tab.
- **Only words added on purpose are shared with computers,** never what was learned
  from typing. Both sides say what they have, so a deleted word doesn't come back
  from a computer that was off. Whoever pairs a phone lets it change these words.
- **With two languages, the first few words decide which one it is.** Each word is
  more or less likely in each of them, unknown ones by their letters. A language
  that is hardly possible any more is ruled out: nothing of it is suggested or
  corrected into. Its words still aren't mistakes, so a Meeting stays one. A single
  borrowed word changes nothing, but several do, and a new sentence may be in the
  other language.
- **A new text likely goes on in the language of the last one in the same app.** Only
  the app and the language are written down, never a word of it, and nothing in
  private tabs. Which chat it is, Android doesn't say.
- **The German list has English words such as "who".** What is far more common in the
  language that was ruled out is left out too.
- **Changes to this are measured,** not guessed: `examples/how_well.rs` types
  sentences that the lists were not made from, with shaky fingers, and counts what
  comes out wrong.
- **The globe's choice also counts for speaking into the keyboard,** and only there.
  One language is told to the computer as it is, since someone just chose it. With
  both, the languages from the settings count too. The keys stay with both, so
  whoever wants QWERTZ for it chooses German first.
- **Words that sound alike are only offered for what was spoken,** because only there
  is that the usual mistake. Nothing is changed by itself. The last five spoken texts
  are kept in memory for it.
- **A password manager's suggestions are drawn by Android.** The keyboard only gives
  them room and never sees what they say.
- Passwords can't be spoken. What is said into a private tab isn't kept once it's
  typed.
- Nothing is backed up to Google, neither the history nor the pairing.
- `yappr://` links don't open the app. Someone could send one that pairs the phone
  with a computer of theirs. The picture is only read inside the app.
- The picture is read by Google's ML Kit, which comes inside the app and works
  offline. It would send Google how it's used, so what it sends with is taken out
  of the app. It isn't free software.
- The dots come from one place for all of them: `yappr-dots`, as WebAssembly in the
  app's screens. The phone shows as many columns around the cursor as fit.
- It's in English only, like the desktop app.

## Setup

- Someone who already paired a computer isn't asked for a code.
- Leaving the key for later skips trying it out.
- "Start when I log in" is on after setup. It can be turned off in Settings.
- Closing the window keeps your answers. The questions continue next time.
- "No sound yet" appears after 5 seconds of silence.

## Moving in from Handy

- Handy's folder is `com.pais.handy` in the data directory. Models are also in
  the Hugging Face cache, which other programs share, so only the repositories
  from the list are looked at. A portable Handy can be anywhere and isn't found.
- **A model counts by its size and checksum**, not by its name. All sizes in the
  list are accepted, not only the one Yappr would download, because Handy offered
  others in the past. If there are several, one is taken.
- Yappr has copies of its own. A link into Handy's folder would break as soon as
  Handy deletes the model, or the other way round.
- **Only values that say something are taken over.** An empty list of words, the
  usual microphone and Handy's usual threshold for words leave Yappr's settings
  alone. Words are added to the ones that are there.
- An import never turns the history on, only off. Handy without a history has a
  limit of 0.
- **A script isn't switched on.** Handy gives it the text as an argument, which
  every other program can read. Yappr would send it through the input, and the
  same script would get nothing.
- The way of inserting and the tool come along as they are. "Auto" says nothing,
  so a tool chosen in Yappr stays.
- Handy's key isn't used, since both apps would react to it.
- Handy's settings contain keys for AI services. They are skipped while reading,
  and the file's text is overwritten in memory afterwards.
- Stopping leaves the settings alone. Models that were complete by then stay.

## Updates

- The launcher is a small shell script. Updates never replace it, so a broken
  version can't stop it from going back.
- A new version counts as working once it runs, has looked at the hardware and
  survived 2 more seconds. It has 60 seconds for that.
- Before the trial, the history and settings are copied. Recordings aren't,
  because new versions don't change them.
- If a new version is undone, dictations from its few seconds of trial aren't in
  the history. Their text was inserted as usual.
- Starting Yappr during a trial waits until the trial is decided. Quitting
  during one puts it off to the next start.
- A version that didn't start isn't tried again by itself, only with "Retry".
- Building and signing a release happen on separate machines, so no library's
  build script gets near the private key.
- The previous version stays on disk. Older ones are deleted.
- `yappr update` is an extra command for computers without a screen.
- Releases are drafts at first, so that you can try them before anyone gets
  them.

## Looks

- **Dots are drawn as shapes, not as small boxes.** GPUI moves boxes to whole
  pixels, which made the dots uneven.
- Where the mockup and the written sizes differ, the mockup won: section titles
  are 17, the name next to the logo 24, page and dialog titles 26.
- The light green for "connected" is a little darker than in the mockup, to
  reach a contrast of 4.5 to 1.
- Playing a recording uses `pw-play`, `paplay` or `aplay`, whichever is there.

## Known problems

- **GPUI stops if a keyboard reports a pressed key before its layout.** This
  only happened with a pretended keyboard on a screen that had no real one. The
  service starts Yappr again.
- Lines like "ICU4X data error" in the log come from a text library and mean
  nothing.
- A program that runs as you can read your history and pairing keys. The files
  are closed to other users, not to your own programs.
