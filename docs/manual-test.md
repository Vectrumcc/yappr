# To check by hand

What only a person at a real computer can check. Everything else is in the
automatic tests.

**One computer**

- [ ] `install.sh`, then start Yappr from the app menu. The icon is the ghost.
- [ ] Go through setup with your real microphone. The dots move when you speak.
- [ ] Add the shown lines to `bindings.lua`. Hold the key, speak, let go: the
      text appears.
- [ ] Tap the key very briefly, ten times. Nothing gets stuck.
- [ ] Shift and the key cancels.
- [ ] Under Shortcuts, choose "Any other keys" and press Super + Ctrl + Space.
      Use the new lines, and let go of the three keys in different orders. It
      stops every time, and Space still types a space afterwards.
- [ ] Dictate into a browser, a terminal and an editor, with umlauts and accents.
- [ ] Choose each way in Settings under "Put text into apps by" and dictate into
      a browser and a terminal. The clipboard is the old one afterwards.
- [ ] While you speak, the pill is visible and the app underneath keeps the
      keyboard.
- [ ] Unplug a USB microphone while speaking. What you said before arrives.
- [ ] Switch the theme on Omarchy. The window follows, the pill stays black.
- [ ] Log out and in with "Start when I log in" on. The key works at once.
- [ ] With Handy and one of its models on the computer, let the setup bring them.
      The model works, the microphone is the same, and Handy still starts.

**GNOME**

- [ ] "Ask GNOME" in setup shows GNOME's question. Hold the key, speak, let go:
      the text appears.
- [ ] Dictate twice in a row into Text Editor, with umlauts and an emoji. The
      second text follows the first.
- [ ] The same in Firefox, in an Electron app and in a terminal.
- [ ] The first paste asks once, and not again after restarting Yappr.
- [ ] Say no to it. The text is on the clipboard and a notification says so.
- [ ] Choose Shift+Insert. It pastes in Text Editor and in a terminal.
- [ ] Before "Ask GNOME", choose another key to cancel. GNOME's question shows it,
      and it throws a recording away.
- [ ] Log out and in. The key works without a question.
- [ ] With Orca on, Tab through Settings. Every button says its name.

**Desktop with the GTX 1080**

- [ ] Yappr starts at all. This processor has no AVX.
- [ ] Settings → About → Help copies a report. It names the GTX 1080, not
      `llvmpipe`.
- [ ] Time the same recording with and without the graphics card:
      `time yappr transcribe test.wav`, and again with
      `VK_ICD_FILENAMES=/dev/null` in front.
- [ ] Fill the graphics memory with a game, then dictate. Text still comes.

**Both together**

- [ ] Pair them over your real Wi-Fi and dictate on the laptop.
- [ ] How long from letting go to the text? Try a short and a long sentence.
- [ ] Close the laptop, wait a minute, open it and dictate straight away.
- [ ] Turn the desktop off and dictate, once with "Switch to this laptop" on and
      once with it off.
- [ ] Turn Wi-Fi off in the middle of a sentence.
- [ ] Restart the desktop without logging in, with `loginctl enable-linger` on.
      The laptop connects.
- [ ] Dictate on both at the same time.

**Coming from the old Yappr**

- [ ] Start the new one while the old one runs. It says so.
- [ ] Microphone and vocabulary have moved over.
- [ ] `~/.config/autostart/yappr.desktop` is gone and the service is on.
