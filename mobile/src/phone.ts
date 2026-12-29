// The way to Rust (src-tauri/src/lib.rs, crates/yappr-phone), which decides
// everything. The screens only show it.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";

export type Link =
  | "unpaired"
  | "connecting"
  | "connected"
  | "off"
  | "not-paired"
  | "phone-too-old"
  | "computer-too-old"
  | "wrong-computer";

export interface Settings {
  languages: string[];
  keep_history: boolean;
  to_computer: boolean;
  setup_done: boolean;
}

export interface Snapshot {
  link: Link;
  computer: string | null;
  laptop: boolean;
  version: string | null;
  typing: "impossible" | "not-allowed" | "allowed";
  no_model: boolean;
  settings: Settings;
  phone: string;
}

export interface Entry {
  /** Also when it was said, in milliseconds. */
  id: number;
  text: string | null;
  problem: string | null;
  typed_on: string | null;
  busy: boolean;
}

export type PairProblem =
  | "not-a-code"
  | "unreachable"
  | "wrong-computer"
  | "used-code"
  | "too-many"
  | "phone-too-old"
  | "computer-too-old"
  | "refused";

export const pair = (text: string) => invoke<void>("pair", { text });
export const unpair = () => invoke<void>("unpair");
export const reconnect = () => invoke<void>("reconnect");
export const again = (id: number) => invoke<void>("again", { id });
export const remove = (id: number) => invoke<void>("delete", { id });
export const clearHistory = () => invoke<void>("clear_history");
export const levels = () =>
  invoke<{ count: number; levels: number[] }>("levels");

export const changeSettings = (now: Settings, change: Partial<Settings>) =>
  invoke<void>("change_settings", { settings: { ...now, ...change } });

type Event = { type: string } & Partial<Snapshot>;

export const useSnapshot = (): Snapshot | null => {
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  useEffect(() => {
    const read = () => void invoke<Snapshot>("snapshot").then(setSnapshot);
    const stop = listen<Event>("phone", ({ payload }) => {
      if (payload.type === "link") setSnapshot(payload as unknown as Snapshot);
    });
    // Afterwards, so that nothing falls in between.
    void stop.then(read);
    return () => void stop.then((f) => f());
  }, []);
  return snapshot;
};

export const useHistory = (): Entry[] | null => {
  const [entries, setEntries] = useState<Entry[] | null>(null);
  useEffect(() => {
    const read = () => void invoke<Entry[]>("history").then(setEntries);
    const stop = listen<Event>("phone", ({ payload }) => {
      if (payload.type === "history") read();
    });
    void stop.then(read);
    return () => void stop.then((f) => f());
  }, []);
  return entries;
};
