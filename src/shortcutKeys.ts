import { invoke } from "@tauri-apps/api/core";
import {
  type Accessor,
  createContext,
  createEffect,
  createMemo,
  createSignal,
  untrack,
  useContext,
} from "solid-js";

import type { Profiles } from "./accounts";
import {
  type Binding,
  bindingsFor,
  keysOf,
  type Platform,
  PLATFORM,
  type SavedShortcuts,
  savedFrom,
  type Shortcut,
} from "./keys";

const USUAL = bindingsFor();

/** Every action's keys now, for whatever names them. */
export const Bindings = createContext<Accessor<readonly Binding[]>>(
  () => USUAL,
);

/** Names an action's keys as they are now: alone, or after a hover text. */
export function useKeys() {
  const bindings = useContext(Bindings);
  const of = (shortcut: Shortcut) => keysOf(shortcut, bindings());
  return {
    bindings,
    of,
    hint: (text: string, shortcut: Shortcut) => {
      const keys = of(shortcut);
      return keys === "" ? text : `${text} (${keys})`;
    },
  };
}

export type Rebinding = (now: readonly Binding[]) => readonly Binding[];

/** What the macOS menu shows and answers to; while a row waits for keys it answers to none, so the page sees them. */
export function menuKeys(bindings: readonly Binding[], waiting: boolean) {
  const of = (shortcut: Shortcut) => {
    const keys = bindings.find((b) => b.shortcut === shortcut)?.keys ?? "";
    // A key told by its place has no name the menu could match, so the page answers it.
    return waiting || keys === "" || keys.includes(" ") ? null : keys;
  };
  return {
    settings: of("settings"),
    shortcuts: of("shortcuts"),
    quit: waiting ? null : "Cmd+Q",
  };
}

/** The shortcuts as saved, and the one way to change them. */
export function createShortcutKeys(
  setup: {
    profiles: Accessor<Profiles | undefined>;
    changed: (fresh: Profiles) => void;
  },
  platform: Platform = PLATFORM,
) {
  const bindings = createMemo(() =>
    bindingsFor(setup.profiles()?.shortcuts, platform),
  );
  // A row of the sheet waits for keys, so nothing else may act on them.
  const [waiting, setWaiting] = createSignal(false);

  // One at a time, each from what the last one left, so two quick changes both stay.
  let saving: Promise<unknown> = Promise.resolve();
  const save = (next: (saved: SavedShortcuts) => SavedShortcuts) => {
    const saved = saving.then(async () => {
      const before = untrack(setup.profiles)?.shortcuts ?? {};
      setup.changed(
        await invoke<Profiles>("set_shortcuts", { shortcuts: next(before) }),
      );
    });
    saving = saved.catch(() => undefined);
    return saved;
  };

  /** Runs an edit once no save is under way, so it looks for a clash among the keys its change will meet. */
  const whenSettled = async (edit: () => void) => {
    let seen;
    do {
      seen = saving;
      await seen;
    } while (seen !== saving);
    // At once after the check, so another edit that waited sees this one's save.
    edit();
  };

  if (platform === "mac") {
    // In turn, or the end of a wait could reach the menu before its start.
    let told: Promise<unknown> = Promise.resolve();
    createEffect(() => {
      const next = menuKeys(bindings(), waiting());
      told = told
        .then(() => invoke("set_menu_keys", next))
        .catch((error: unknown) => {
          console.error("menu keys not set:", error);
        });
    });
  }

  return {
    bindings,
    waiting,
    setWaiting,
    whenSettled,
    change: (rebinding: Rebinding) =>
      save((before) => savedFrom(rebinding(untrack(bindings)), before)),
    resetAll: () => save(() => ({})),
  };
}

export type ShortcutKeysState = ReturnType<typeof createShortcutKeys>;
