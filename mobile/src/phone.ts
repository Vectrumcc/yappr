// The way to Rust (src-tauri/src/lib.rs, crates/yappr-phone), which decides
// everything. The screens only show it.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";

export type Link =
  | "connecting"
  | "connected"
  | "off"
  | "not-paired"
  | "phone-too-old"
  | "computer-too-old"
  | "wrong-computer";

export interface Keyboard {
  /** With both there is a globe to choose one or both. */
  languages: string[];
  /** The one on the keys. Only the keyboard changes it. */
  language: string | null;
  /** Both count, whichever is on the keys. Only the keyboard changes it. */
  together: boolean;
  correct: boolean;
  learn: boolean;
  number_row: boolean;
  /** Suggest one that fits the word. */
  emoji: boolean;
  size: "small" | "normal" | "large";
  vibration: "off" | "phone" | "light" | "strong";
  /** Keep what was copied, for a while. */
  clipboard: boolean;
  shortcuts: Shortcut[];
}

export interface Shortcut {
  from: string;
  to: string;
}

export interface Settings {
  languages: string[];
  keep_history: boolean;
  to_computer: boolean;
  setup_done: boolean;
  /** Looks for new versions of the app. */
  updates: boolean;
  keyboard: Keyboard;
}

export interface Computer {
  id: string;
  name: string;
  laptop: boolean;
  link: Link;
  version: string | null;
  typing: "impossible" | "not-allowed" | "allowed";
  no_model: boolean;
}

export interface Snapshot {
  computers: Computer[];
  /** The one whose cursor is meant. */
  chosen: string | null;
  /** The chosen one, or another while that one can't. */
  transcriber: string | null;
  settings: Settings;
  phone: string;
}

export const chosenOf = (now: Snapshot) =>
  now.computers.find((c) => c.id === now.chosen);
export const transcriberOf = (now: Snapshot) =>
  now.computers.find((c) => c.id === now.transcriber);

export interface Entry {
  /** Also when it was said, in milliseconds. */
  id: number;
  text: string | null;
  problem: string | null;
  typed_on: string | null;
  busy: boolean;
}

/** One that someone added on purpose. */
export interface Word {
  text: string;
  /** The ids of those that know it. */
  computers: string[];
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
export const unpair = (id: string) => invoke<void>("unpair", { id });
/** Text goes to this computer's cursor from now on. */
export const choose = (id: string) => invoke<void>("choose", { id });
export const reconnect = () => invoke<void>("reconnect");
export const again = (id: number) => invoke<void>("again", { id });
export const remove = (id: number) => invoke<void>("delete", { id });
export const clearHistory = () => invoke<void>("clear_history");
/** What the keyboard learned from typing. */
export const forgetWords = () => invoke<void>("forget_words");
/** Shows it to the computers, too. False if it can't be a word. */
export const teach = (word: string) => invoke<boolean>("teach", { word });
export const unteach = (word: string) => invoke<void>("unteach", { word });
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

export type UpdateProblem =
  | "offline"
  | "busy"
  | "gone"
  | "space"
  | "storage"
  | "damaged"
  | "not-genuine"
  | "wrong-app"
  | "other-key"
  | "too-old"
  | "blocked"
  | "unverified"
  | "android";

export interface Update {
  /** A newer version, in a few words. */
  offer: { version: string; news: string[]; size: number } | null;
  /** It is on the phone already. */
  downloaded: boolean;
  /** Someone doesn't want to hear about it now. */
  later: boolean;
  step: {
    at: "downloading" | "checking" | "waiting" | "installing";
    percent?: number;
  } | null;
  problem: UpdateProblem | null;
  /** This version is new here, and nobody has seen that yet. */
  updated: { version: string; news: string[] } | null;
}

export const updateLater = () => invoke<void>("update_later");
export const updateSeen = () => invoke<void>("update_seen");

/** Null if something else updates the app. */
export const useUpdate = (): Update | null => {
  const [update, setUpdate] = useState<Update | null>(null);
  useEffect(() => {
    const read = () => void invoke<Update | null>("update").then(setUpdate);
    const stop = listen<Event>("phone", ({ payload }) => {
      if (payload.type === "update") read();
    });
    void stop.then(read);
    return () => void stop.then((f) => f());
  }, []);
  return update;
};

/** What `command` answers, again after each event of this type. */
const useList = <T,>(command: string, type: string): T[] | null => {
  const [all, setAll] = useState<T[] | null>(null);
  useEffect(() => {
    const read = () => void invoke<T[]>(command).then(setAll);
    const stop = listen<Event>("phone", ({ payload }) => {
      if (payload.type === type) read();
    });
    void stop.then(read);
    return () => void stop.then((f) => f());
  }, [command, type]);
  return all;
};

export const useHistory = () => useList<Entry>("history", "history");
export const useWords = () => useList<Word>("words", "words");
