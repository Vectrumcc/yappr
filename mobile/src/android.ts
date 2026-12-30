// What only Android can do, from MainActivity.kt.

import { useEffect, useState } from "react";

export interface Status {
  microphone: boolean;
  localNetwork: boolean;
  /** Whether this Android asks about the local network at all. */
  localNetworkNeeded: boolean;
  keyboardEnabled: boolean;
  keyboardSelected: boolean;
  bubbleEnabled: boolean;
}

interface SetupBridge {
  bottom(): number;
  status(): string;
  takeSetupRequest(): boolean;
  takeKeyboardRequest(): boolean;
  requestPermission(which: "microphone" | "localNetwork"): void;
  openKeyboardSettings(): void;
  openBubbleSettings(): void;
  openAppSettings(): void;
  showKeyboardPicker(): void;
}

interface DictationBridge {
  start(toComputer: boolean): void;
  stop(): void;
  cancel(): void;
  copy(text: string): void;
  feel(): void;
}

const bridges = window as unknown as {
  YapprSetup?: SetupBridge;
  YapprDictation?: DictationBridge;
};

export const setup = bridges.YapprSetup;
export const dictation = bridges.YapprDictation;

const makeRoom = (pixels: number) =>
  document.documentElement.style.setProperty("--bottom", `${pixels}px`);
makeRoom(setup?.bottom() ?? 0);
window.addEventListener("bottom", (e) =>
  makeRoom((e as CustomEvent<number>).detail),
);

const NOTHING: Status = {
  microphone: false,
  localNetwork: true,
  localNetworkNeeded: false,
  keyboardEnabled: false,
  keyboardSelected: false,
  bubbleEnabled: false,
};

const read = (): Status => {
  const json = setup?.status();
  return json ? (JSON.parse(json) as Status) : NOTHING;
};

/** Changes happen in Android's own settings, so it's read again and again. */
export const useStatus = (): Status => {
  const [status, setStatus] = useState(read);
  useEffect(() => {
    const look = () =>
      setStatus((old) => {
        const now = read();
        return JSON.stringify(now) === JSON.stringify(old) ? old : now;
      });
    const timer = setInterval(look, 700);
    document.addEventListener("visibilitychange", look);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", look);
    };
  }, []);
  return status;
};

export type Phase = "idle" | "recording" | "writing";

export const usePhase = (): Phase => {
  const [phase, setPhase] = useState<Phase>("idle");
  useEffect(() => {
    const change = (e: Event) => setPhase((e as CustomEvent<Phase>).detail);
    window.addEventListener("dictation", change);
    return () => window.removeEventListener("dictation", change);
  }, []);
  return phase;
};
