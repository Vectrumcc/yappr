// What can be changed about the keyboard's keys and words.

import { useState } from "react";
import { setup, useStatus } from "../android";
import { Button, Choices, Dialog, Icon, Page, Row, Section, Toggle } from "../parts";
import {
  changeSettings,
  forgetWords,
  type Keyboard as Options,
  type Shortcut,
  type Snapshot,
  teach,
  unteach,
  useWords,
} from "../phone";

/** Those with keys and a list of words, see typing/layout.rs. */
const LANGUAGES = [
  ["en", "English", "QWERTY"],
  ["de", "Deutsch", "QWERTZ with ä, ö and ü"],
] as const;

/** What the keyboard takes for one word, so that it can be typed. */
const oneWord = (text: string) =>
  text.replace(/[^\p{L}\p{N}']/gu, "").replace(/^[^\p{L}]+/u, "");

/** A few letters and what becomes of them. Without `old`, it's a new one. */
const EditShortcut = ({
  old,
  taken,
  onSave,
  onClose,
}: {
  old?: Shortcut;
  taken: string[];
  onSave: (shortcut: Shortcut | null) => void;
  onClose: () => void;
}) => {
  const [from, setFrom] = useState(old?.from ?? "");
  const [to, setTo] = useState(old?.to ?? "");
  const twice = taken.includes(from.toLowerCase());
  return (
    <Dialog
      title={old ? "Change shortcut" : "New shortcut"}
      yes="Save"
      look="main"
      busy={!from || !to.trim() || twice}
      onNo={onClose}
      onYes={() => onSave({ from, to: to.trim() })}
    >
      <div className="fields">
        <input
          className="input"
          aria-label="What you type"
          placeholder="What you type, like mfg"
          autoCapitalize="none"
          autoCorrect="off"
          maxLength={30}
          value={from}
          onChange={(e) => setFrom(oneWord(e.target.value))}
        />
        <textarea
          className="input"
          aria-label="What it becomes"
          placeholder="What it becomes"
          rows={3}
          maxLength={2000}
          value={to}
          onChange={(e) => setTo(e.target.value)}
        />
        {twice && <span className="soft">You already have this one.</span>}
        {old && (
          <Button look="plain" icon="delete" onClick={() => onSave(null)}>
            Delete it
          </Button>
        )}
      </div>
    </Dialog>
  );
};

/** Names and the like, which the computers get too. */
const YourWords = ({ now }: { now: Snapshot }) => {
  const words = useWords();
  const [word, setWord] = useState("");
  const [odd, setOdd] = useState(false);
  const add = async () => {
    const added = await teach(word);
    setOdd(!added);
    if (added) setWord("");
  };
  const names = (ids: string[]) =>
    now.computers
      .filter((c) => ids.includes(c.id))
      .map((c) => c.name)
      .join(", ");
  return (
    <>
      <Section>Your words</Section>
      <p className="soft">
        Names and other words that Yappr should know. Your computers get the ones
        you add here, and this phone gets theirs. What the keyboard learned by
        itself stays on this phone.
      </p>
      <form
        className="paste"
        onSubmit={(e) => {
          e.preventDefault();
          if (word.trim()) void add();
        }}
      >
        <input
          className="input"
          aria-label="New word"
          placeholder="New word"
          autoCorrect="off"
          maxLength={60}
          value={word}
          onChange={(e) => {
            setWord(e.target.value);
            setOdd(false);
          }}
        />
        <Button type="submit" busy={!word.trim()}>
          Add
        </Button>
      </form>
      {odd && <p className="soft">That one can’t be added.</p>}
      {!!words?.length && (
        <div className="rows">
          {words.map(({ text, computers }) => (
            <Row
              key={text}
              title={text}
              below={names(computers) && `Also on ${names(computers)}`}
              right={
                <Button
                  look="plain"
                  size="small"
                  aria-label={`Delete ${text}`}
                  onClick={() => void unteach(text)}
                >
                  Delete
                </Button>
              }
            />
          ))}
        </div>
      )}
    </>
  );
};

export const Keyboard = ({
  now,
  onBack,
}: {
  now: Snapshot;
  onBack: () => void;
}) => {
  const status = useStatus();
  const [forgetting, setForgetting] = useState(false);
  const [forgotten, setForgotten] = useState(false);
  /** The number of the shortcut that is being changed, or that of a new one. */
  const [editing, setEditing] = useState<number | null>(null);
  const { keyboard } = now.settings;
  const { shortcuts } = keyboard;
  const change = (part: Partial<Options>) =>
    void changeSettings(now.settings, { keyboard: { ...keyboard, ...part } });
  return (
    <Page title="Keyboard" onBack={onBack}>
      {!status.keyboardSelected && (
        <div className="rows">
          <Row
            title={
              status.keyboardEnabled
                ? "Another keyboard is chosen"
                : "The keyboard is off"
            }
            below="Android asks you which one you want"
            right={
              <Button
                size="small"
                onClick={() =>
                  status.keyboardEnabled
                    ? setup?.showKeyboardPicker()
                    : setup?.openKeyboardSettings()
                }
              >
                {status.keyboardEnabled ? "Choose" : "Turn on"}
              </Button>
            }
          />
        </div>
      )}
      <Section>Languages</Section>
      <div className="rows">
        {LANGUAGES.map(([code, name, keys]) => {
          const on = keyboard.languages.includes(code);
          return (
            <Row
              key={code}
              title={name}
              below={keys}
              right={
                <Toggle
                  on={on}
                  label={name}
                  onChange={(yes) => {
                    const rest = keyboard.languages.filter((c) => c !== code);
                    // One has to stay.
                    if (yes || rest.length)
                      change({ languages: yes ? [...rest, code] : rest });
                  }}
                />
              }
            />
          );
        })}
        {keyboard.languages.length > 1 && (
          <Row
            title="Both at once"
            below="Words of both languages, whichever keys you see"
            right={
              <Toggle
                on={keyboard.together}
                label="Both at once"
                onChange={(together) => change({ together })}
              />
            }
          />
        )}
      </div>
      <p className="soft">
        With both, a globe next to the space bar changes the keys.
      </p>

      <Section>Typing</Section>
      <div className="rows">
        <Row
          title="Correct slips"
          below="When you press space. Delete brings back what you typed"
          right={
            <Toggle
              on={keyboard.correct}
              label="Correct slips"
              onChange={(correct) => change({ correct })}
            />
          }
        />
        <Row
          title="Suggest emoji"
          below="One that fits the word, next to the other suggestions"
          right={
            <Toggle
              on={keyboard.emoji}
              label="Suggest emoji"
              onChange={(emoji) => change({ emoji })}
            />
          }
        />
        <Row
          title="Row of digits"
          below="Always above the letters. Otherwise hold a letter"
          right={
            <Toggle
              on={keyboard.number_row}
              label="Row of digits"
              onChange={(number_row) => change({ number_row })}
            />
          }
        />
        <Row
          title="Keep what I copy"
          below="For an hour, or for good if you pin it. Only on this phone, and not what apps mark as private"
          right={
            <Toggle
              on={keyboard.clipboard}
              label="Keep what I copy"
              onChange={(clipboard) => change({ clipboard })}
            />
          }
        />
        <Row
          title="Learn from what I type"
          below="Your own words, and which one you use next. Only on this phone, and never from passwords or private tabs"
          right={
            <Toggle
              on={keyboard.learn}
              label="Learn from what I type"
              onChange={(learn) => change({ learn })}
            />
          }
        />
        <Row
          title="Learned words"
          below={forgotten ? "All forgotten" : "Start again from nothing"}
          right={
            <Button
              look="plain"
              size="small"
              onClick={() => setForgetting(true)}
            >
              Forget
            </Button>
          }
        />
      </div>

      <Section>Height of the keys</Section>
      <Choices
        label="Height of the keys"
        all={[
          ["small", "Low"],
          ["normal", "Normal"],
          ["large", "High"],
        ]}
        chosen={keyboard.size}
        onChoose={(size) => change({ size })}
      />
      <Section>Vibration</Section>
      <Choices
        label="Vibration"
        all={[
          ["off", "Off"],
          ["phone", "Phone’s"],
          ["light", "Light"],
          ["strong", "Strong"],
        ]}
        chosen={keyboard.vibration}
        onChoose={(vibration) => change({ vibration })}
      />
      <p className="soft">
        To type with one hand, hold enter on the keyboard and slide to the hand.
      </p>

      <Section>Shortcuts</Section>
      <p className="soft">
        Type a few letters and a space, and they become a whole text.
      </p>
      <div className="rows">
        {shortcuts.map(({ from, to }, number) => (
          <Row
            key={from}
            title={from}
            below={to}
            right={<Icon name="forward" />}
            onClick={() => setEditing(number)}
          />
        ))}
        <Row
          title="New shortcut"
          onClick={() => setEditing(shortcuts.length)}
          right={<Icon name="forward" />}
        />
      </div>

      <YourWords now={now} />

      {editing !== null && (
        <EditShortcut
          old={shortcuts[editing]}
          taken={shortcuts
            .filter((_, number) => number !== editing)
            .map((s) => s.from.toLowerCase())}
          onClose={() => setEditing(null)}
          onSave={(shortcut) => {
            const next = [...shortcuts];
            next.splice(editing, 1, ...(shortcut ? [shortcut] : []));
            setEditing(null);
            change({ shortcuts: next });
          }}
        />
      )}
      {forgetting && (
        <Dialog
          title="Forget learned words?"
          yes="Forget"
          onNo={() => setForgetting(false)}
          onYes={() => {
            setForgetting(false);
            void forgetWords().then(() => setForgotten(true));
          }}
        >
          The keyboard no longer suggests your own words, nor what you usually
          write next.
        </Dialog>
      )}
    </Page>
  );
};
