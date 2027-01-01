// The first questions.

import {
  cancel,
  Format,
  openAppSettings,
  requestPermissions,
  scan,
} from "@tauri-apps/plugin-barcode-scanner";
import { useEffect, useRef, useState } from "react";
import { setup, useStatus } from "../android";
import { useBack } from "../back";
import { Languages, ownLanguages } from "../Languages";
import { Models } from "../Models";
import { Button, Face } from "../parts";
import {
  changeSettings,
  chosenOf,
  pair,
  type PairProblem,
  type Snapshot,
} from "../phone";
import { Typing } from "./Typing";

const PROBLEMS: Record<PairProblem, string> = {
  "not-a-code": "That isn’t a code from Yappr. Copy all of it.",
  unreachable:
    "The computer doesn’t answer. Is Yappr running there, on the same network?",
  "wrong-computer": "A different computer answered. Make a new code.",
  "used-code":
    "That code has expired. Codes work once, for 10 minutes. Make a new one.",
  "too-many": "Too many wrong codes. Wait 5 minutes and try again.",
  "phone-too-old": "This phone needs a newer Yappr first.",
  "computer-too-old": "The computer needs a newer Yappr first.",
  refused: "The computer said no. Make a new code there and try again.",
};

type Step =
  "welcome" | "languages" | "connect" | "connected" | "alone" | "typing";
/** What is part of connecting. */
const CONNECT: Step[] = ["connected", "alone"];
const DOTS: Step[] = ["languages", "connect", "typing"];

/** With `onDone` it only adds another computer. */
export const Setup = ({
  now,
  onDone,
}: {
  now: Snapshot;
  onDone?: () => void;
}) => {
  useBack(() => onDone?.(), onDone !== undefined);
  const computer = chosenOf(now);
  const [step, setStep] = useState<Step>(
    now.settings.setup_done
      ? "connect"
      : computer || now.own.model
        ? "typing"
        : "welcome",
  );
  const { languages } = now.settings;

  const start = async () => {
    if (languages.length === 0) {
      await changeSettings(now.settings, { languages: await ownLanguages() });
    }
    setStep("languages");
  };
  const finish = () => void changeSettings(now.settings, { setup_done: true });

  if (step === "welcome") {
    return (
      <main className="setup middle">
        <Face which="laughing" size={112} />
        <h1>Speak. It’s typed.</h1>
        <p>
          A few quick questions, then this phone and your computer work
          together.
        </p>
        <Button look="main" size="huge" onClick={() => void start()}>
          Let’s go
        </Button>
      </main>
    );
  }
  return (
    <main className="setup">
      <div className="steps">
        {step === "languages" && (
          <>
            <Says>Hello! Hallo! Hola!</Says>
            <h1>Which languages do you speak?</h1>
            <Languages
              chosen={languages}
              onChange={(codes) =>
                void changeSettings(now.settings, { languages: codes })
              }
            />
          </>
        )}
        {step === "connect" && (
          <Connect
            onPaired={() => setStep("connected")}
            onWithout={
              now.own.possible && !onDone ? () => setStep("alone") : undefined
            }
          />
        )}
        {step === "connected" && (
          <>
            <Says>Nice to meet you, {computer?.name}!</Says>
            <h1>They know each other now</h1>
            <p>
              Speak on this phone, and the text can appear on {computer?.name}.
              For that, turn on “Let {now.phone} type here” on {computer?.name},
              under Computers.
            </p>
          </>
        )}
        {step === "alone" && (
          <>
            <Says>I can do it alone, too</Says>
            <h1>Which model should this phone get?</h1>
            <p>
              A computer is faster. You can connect one later in Settings.
            </p>
            <Models now={now} />
          </>
        )}
        {step === "typing" && (
          <>
            <Says>I can type here too</Says>
            <h1>Speak into other apps</h1>
            <Typing alone={now.computers.length === 0} />
          </>
        )}
      </div>
      <footer>
        {step === "typing" ? (
          <Button look="plain" onClick={finish}>
            Do it later
          </Button>
        ) : onDone && step === "connect" ? (
          <Button look="plain" onClick={onDone}>
            Cancel
          </Button>
        ) : (
          <Button
            look="plain"
            style={{
              visibility:
                step === "connected" ||
                (now.settings.setup_done && step !== "alone")
                  ? "hidden"
                  : undefined,
            }}
            onClick={() =>
              setStep(
                step === "connect"
                  ? "languages"
                  : step === "alone"
                    ? "connect"
                    : "welcome",
              )
            }
          >
            Back
          </Button>
        )}
        <span className="progress" aria-hidden>
          {!onDone &&
            DOTS.map((d) => (
              <i
                key={d}
                className={
                  d === (CONNECT.includes(step) ? "connect" : step) ? "on" : ""
                }
              />
            ))}
        </span>
        <Button
          look="main"
          style={{ visibility: step === "connect" ? "hidden" : undefined }}
          disabled={
            (step === "languages" && languages.length === 0) ||
            (step === "alone" && !now.own.model)
          }
          onClick={() =>
            step === "languages"
              ? setStep("connect")
              : CONNECT.includes(step) && !now.settings.setup_done
                ? setStep("typing")
                : (onDone ?? finish)()
          }
        >
          {step === "typing" || now.settings.setup_done ? "Done" : "Next"}
        </Button>
      </footer>
    </main>
  );
};

const Says = ({ children }: { children: React.ReactNode }) => (
  <div className="says">
    <Face which="calm" size={64} />
    <span>{children}</span>
  </div>
);

const Connect = ({
  onPaired,
  onWithout,
}: {
  onPaired: () => void;
  /** Missing if the phone can't do it by itself. */
  onWithout?: () => void;
}) => {
  const status = useStatus();
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [scanning, setScanning] = useState(false);
  const camera = useRef(false);
  // Someone who goes back while the camera looks for a code.
  useEffect(
    () => () => {
      if (camera.current) void cancel();
      document.documentElement.classList.remove("scanning");
    },
    [],
  );
  const [problem, setProblem] = useState<string | null>(null);

  const use = async (text: string) => {
    setBusy(true);
    setProblem(null);
    try {
      await pair(text);
      onPaired();
    } catch (e) {
      setProblem(PROBLEMS[e as PairProblem] ?? PROBLEMS.refused);
    } finally {
      setBusy(false);
    }
  };

  const look = async () => {
    setProblem(null);
    try {
      if ((await requestPermissions()) !== "granted") {
        setProblem(
          "Yappr may not use the camera. Allow it, or paste the code.",
        );
        await openAppSettings();
        return;
      }
      setScanning(true);
      camera.current = true;
      document.documentElement.classList.add("scanning");
      const { content } = await scan({
        windowed: true,
        formats: [Format.QRCode],
      });
      stop();
      await use(content);
    } catch {
      stop();
    }
  };
  const stop = () => {
    document.documentElement.classList.remove("scanning");
    camera.current = false;
    setScanning(false);
  };

  if (scanning) {
    return (
      <div className="scanner">
        <p>Point the camera at the code</p>
        <div />
        <Button
          look="main"
          onClick={() => {
            void cancel();
            stop();
          }}
        >
          Cancel
        </Button>
      </div>
    );
  }
  const without = onWithout && (
    <Button look="plain" onClick={onWithout}>
      Go on without a computer
    </Button>
  );
  // Without this every connection only times out, as if nobody was there.
  if (status.localNetworkNeeded && !status.localNetwork) {
    return (
      <>
        <Says>I can’t see your computer yet</Says>
        <h1>May Yappr look around?</h1>
        <p>
          Android asks whether Yappr may find nearby devices. That’s how it
          reaches your computer.
        </p>
        <Button
          look="main"
          onClick={() => setup?.requestPermission("localNetwork")}
        >
          Allow
        </Button>
        {without}
      </>
    );
  }
  return (
    <>
      <Says>Who else is joining?</Says>
      <h1>Connect your computer</h1>
      <ol>
        <li>Open Yappr on your computer and go to Computers</li>
        <li>Turn on the switch under Sharing</li>
        <li>Scan the code it shows</li>
      </ol>
      <Button look="main" icon="scan" busy={busy} onClick={() => void look()}>
        {busy ? "Connecting" : "Scan the code"}
      </Button>
      <form
        className="paste"
        onSubmit={(e) => {
          e.preventDefault();
          if (code.trim()) void use(code);
        }}
      >
        <input
          className="input"
          placeholder="Or paste it"
          autoCapitalize="off"
          autoCorrect="off"
          spellCheck={false}
          value={code}
          onChange={(e) => setCode(e.target.value)}
        />
        <Button type="submit" busy={busy || !code.trim()}>
          Pair
        </Button>
      </form>
      {problem && <p className="problem">{problem}</p>}
      {without}
    </>
  );
};
