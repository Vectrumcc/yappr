// How to talk, the dots, and what was said today.

import { useRef } from "react";
import { dictation, usePhase, useStatus } from "../android";
import { Dots } from "../Dots";
import { Button, Card, Icon, Page, Section } from "../parts";
import { changeSettings, reconnect, type Entry, type Snapshot } from "../phone";
import { dayOf, EntryRow } from "./History";

/** Shorter than this is a tap. */
const TAP = 350;

export const Dictation = ({
  now,
  entries,
  onOpen,
}: {
  now: Snapshot;
  entries: Entry[];
  onOpen: (id: number) => void;
}) => {
  const phase = usePhase();
  const status = useStatus();
  const name = now.computer ?? "your computer";
  const canType = now.link !== "connected" || now.typing !== "impossible";
  const there = now.settings.to_computer && canType;
  const today = entries
    // What is being said right now is in the title already.
    .filter((e) => dayOf(e.id) === "Today" && !(e.busy && phase !== "idle"))
    .slice(0, 20);

  // Held, it records until it's let go. Tapped, until the next tap.
  const pressed = useRef({ at: 0, began: false });
  const down = (e: React.PointerEvent<HTMLButtonElement>) => {
    e.currentTarget.setPointerCapture(e.pointerId);
    dictation?.feel();
    pressed.current = { at: Date.now(), began: phase === "idle" };
    if (phase === "idle") dictation?.start(there);
  };
  const up = () => {
    const { at, began } = pressed.current;
    if (at === 0) return;
    pressed.current.at = 0;
    if (phase === "writing" && !began) return;
    if (!began || Date.now() - at > TAP) dictation?.stop();
  };

  const [title, below] = {
    idle: [
      "Hold and speak",
      there
        ? `The text appears on ${name}`
        : "The text is copied on this phone",
    ],
    recording: ["Listening", "Let go when you’re done"],
    writing: ["Writing", "Your text is on its way"],
  }[phase];

  return (
    <Page title={title} below={below}>
      <div className="where" role="radiogroup" aria-label="Where the text goes">
        {(
          [
            [true, name, now.laptop ? "laptop" : "computer"],
            [false, "This phone", "phone"],
          ] as const
        ).map(([value, label, icon]) => (
          <button
            key={label}
            type="button"
            role="radio"
            aria-checked={there === value}
            disabled={value && !canType}
            onClick={() =>
              void changeSettings(now.settings, { to_computer: value })
            }
          >
            <Icon name={icon} size={18} />
            <span>{label}</span>
          </button>
        ))}
      </div>
      <div className="field">
        <Dots
          height={150}
          scene={
            phase === "recording"
              ? "voice"
              : phase === "writing"
                ? "writing"
                : "idle"
          }
        />
      </div>
      <div className="talk">
        <button
          type="button"
          className={phase}
          onPointerDown={down}
          onPointerUp={up}
          onPointerCancel={up}
          onContextMenu={(e) => e.preventDefault()}
          disabled={phase === "writing"}
        >
          <Icon name="mic" size={26} />
          <span>
            {phase === "recording"
              ? "Listening"
              : phase === "writing"
                ? "Writing"
                : "Hold and speak"}
          </span>
        </button>
        {phase !== "idle" && (
          <button
            type="button"
            className="throw"
            aria-label="Throw away"
            onClick={() => dictation?.cancel()}
          >
            <Icon name="close" size={24} />
          </button>
        )}
      </div>

      {now.link === "off" && (
        <Card
          title={`${name} is off`}
          action={
            <Button size="small" onClick={() => void reconnect()}>
              Try again
            </Button>
          }
        >
          {status.localNetwork
            ? "Turn it on, or check the network. Until then your recordings wait here."
            : "This phone may not look for it. Allow nearby devices in Settings."}
        </Card>
      )}
      {(now.link === "not-paired" || now.link === "wrong-computer") && (
        <Card title={`${name} doesn’t know this phone any more`}>
          Forget it in Settings, then pair it with a new code.
        </Card>
      )}
      {now.link === "phone-too-old" && (
        <Card title="This phone needs a newer Yappr">
          Get it from the same place as this one.
        </Card>
      )}
      {now.link === "computer-too-old" && (
        <Card title={`${name} needs a newer Yappr`}>Update it there.</Card>
      )}
      {now.link === "connected" && now.no_model && (
        <Card title={`${name} has no model yet`}>
          Open Yappr there and download one.
        </Card>
      )}
      {now.link === "connected" &&
        now.settings.to_computer &&
        now.typing === "not-allowed" && (
          <Card title={`${name} doesn’t let this phone type yet`}>
            Open Yappr there, go to Computers, and turn on “Let {now.phone} type
            here”. Until then the text is copied on this phone.
          </Card>
        )}
      {now.link === "connected" && now.typing === "impossible" && (
        <Card title={`${name} can’t type for you yet`}>
          It needs a newer Yappr for that. Until then the text is copied on this
          phone.
        </Card>
      )}

      {today.length > 0 && (
        <>
          <Section>Today</Section>
          <div className="rows">
            {today.map((e) => (
              <EntryRow key={e.id} entry={e} onClick={() => onOpen(e.id)} />
            ))}
          </div>
        </>
      )}
      {entries.length === 0 && phase === "idle" && (
        <div className="nothing">
          <h2>Say something</h2>
          <p>What you say shows up here too.</p>
        </div>
      )}
    </Page>
  );
};
