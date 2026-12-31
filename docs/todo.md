# To do

Ideas for Yappr, in no fixed order. Nothing here is promised.

## General

- [ ] **Docker container**
- [ ] **Themes**
- [ ] **Plugins**
- [ ] **Routes**
- [ ] **Customize the output, like in Hex**
  - [ ] **Optional clean-up:** remove "um" and repeated words, and fix grammar
    with a local model. Off by default, and the original stays in the History.
    The old Yappr had AI clean-up, and 1.0 left it out on purpose.
- [ ] **Reliability first:** failed or stuck dictation annoys people more than a
  misheard word. "Never lose what was said" comes before anything new.

## Desktop

- [ ] **Vocabulary page:** Yappr already corrects names and jargon, but on the
  desktop only through the settings file.
- [ ] **Spoken symbols and numbers:** say "new line", "at sign" or "underscore",
  and choose between "3" and "three".
- [ ] **Snippets:** say "my address" and get the full text. Exact replacements
  already work, so this could build on them.
- [ ] **Transcribe audio files in the window:** drop in a file, including OGG
  voice messages from WhatsApp. Today only `yappr transcribe` does this, and only
  with WAV.
- [ ] **Try again with another model:** pick a more accurate one for a single
  History entry.
- [ ] **Live text while speaking:** a lot of work. Some models in the list are
  made for streaming.

## Phone

- [ ] **Work without a computer:** a small model on the phone for when no computer
  can be reached. The biggest gap, and also the biggest job.
- [ ] **Voice input for other keyboards:** keep SwiftKey or another keyboard and
  use Yappr through its microphone button.
- [ ] **Share a voice message to Yappr:** get the text of a WhatsApp message.
- [ ] **Quick Settings tile or widget:** record a note without opening a text
  field.
- [ ] **More keyboard languages:** it only knows English and German.
- [ ] **Easier updates:** through F-Droid or inside the app. Google's ML Kit isn't
  free software, so F-Droid would probably need another QR reader.
