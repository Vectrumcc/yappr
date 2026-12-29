// What can be changed about the keyboard's keys and words.

import { useState } from "react";
import { setup, useStatus } from "../android";
import { Button, Dialog, Page, Row, Section, Toggle } from "../parts";
import {
  changeSettings,
  forgetWords,
  type Keyboard as Options,
  type Snapshot,
} from "../phone";

/** Those with keys and a list of words, see typing/layout.rs. */
const LANGUAGES = [
  ["en", "English", "QWERTY"],
  ["de", "Deutsch", "QWERTZ with ä, ö and ü"],
] as const;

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
  const { keyboard } = now.settings;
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
      </div>
      <p className="soft">
        With both, a globe next to the space bar changes between them.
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
