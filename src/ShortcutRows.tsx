import {
  createSignal,
  For,
  Index,
  onCleanup,
  onMount,
  Show,
  untrack,
} from "solid-js";

import {
  type Binding,
  holders,
  rebind,
  recordKeys,
  type Shortcut,
  shownKeys,
} from "./keys";
import type { Rebinding, ShortcutKeysState } from "./shortcutKeys";

type Slot = Pick<Binding, "shortcut" | "slot">;

export interface ChangeableRow {
  does: string;
  shortcut: Shortcut;
}

/** What a row says under itself; with `take`, it asks whether to take the keys from who has them. */
interface Note {
  shortcut: Shortcut;
  text: string;
  bad?: boolean;
  take?: () => void;
}

const HOW = "Escape cancels, Backspace leaves it without keys.";

/** Records new keys for the sheet's rows, one row at a time. */
export function createRecorder(
  keys: ShortcutKeysState,
  rows: readonly ChangeableRow[],
) {
  const [at, setAt] = createSignal<Slot>();
  const [note, setNote] = createSignal<Note>();
  const buttons = new Map<string, HTMLButtonElement>();
  const nameOf = (shortcut: Shortcut) =>
    rows.find((row) => row.shortcut === shortcut)?.does ?? shortcut;
  const focus = ({ shortcut, slot }: Slot) =>
    buttons.get(`${shortcut} ${String(slot)}`)?.focus();

  const stop = () => {
    // Also called late, once another sheet may be waiting.
    if (untrack(at) === undefined) return;
    setAt(undefined);
    keys.setWaiting(false);
  };
  const start = (slot: Slot) => {
    setNote(undefined);
    setAt(slot);
    keys.setWaiting(true);
    // A click alone leaves the focus behind on a Mac, and losing it is what ends the wait.
    focus(slot);
  };
  const change = (
    shortcut: Shortcut,
    rebinding: Rebinding,
    fromTerminal = false,
  ) => {
    setNote(undefined);
    const say = (text: string, bad: boolean) => {
      if (untrack(at) === undefined) setNote({ shortcut, text, bad });
    };
    keys.change(rebinding).then(
      () => {
        if (fromTerminal)
          say("The terminal won't get this key any more.", false);
      },
      (error: unknown) => {
        say(`Not saved: ${String(error)}`, true);
      },
    );
  };
  /** Makes the change, first asking when it takes keys from another action. */
  const settle = (
    slot: Slot,
    losers: readonly Binding[],
    rebinding: Rebinding,
    fromTerminal = false,
  ) => {
    const { shortcut } = slot;
    if (losers.length === 0) {
      change(shortcut, rebinding, fromTerminal);
      return;
    }
    stop();
    const taken = losers.map(
      (b) => `${shownKeys(b.keys)} is taken by ${nameOf(b.shortcut)}.`,
    );
    setNote({
      shortcut,
      text: taken.join(" "),
      take: () => {
        change(shortcut, rebinding, fromTerminal);
        focus(slot);
      },
    });
  };
  const record = (slot: Slot, event: KeyboardEvent) => {
    const { shortcut } = slot;
    const refuse = (text: string) => setNote({ shortcut, text, bad: true });
    const got = recordKeys(event);
    if (got.kind === "waiting") return;
    if (got.kind === "refused") {
      refuse(got.why);
      return;
    }
    const find = () => holders(keys.bindings(), got.keys, undefined, event);
    const own = find().find((b) => b.shortcut === shortcut);
    if (own && own.slot !== slot.slot) {
      refuse(`${nameOf(shortcut)} has ${shownKeys(own.keys)} already.`);
      return;
    }
    stop();
    setNote(undefined);
    if (own) return;
    void keys.settled().then(() => {
      const held = find().filter((b) => b.shortcut !== shortcut);
      settle(
        slot,
        held,
        (now) => rebind(now, slot, got.keys, held),
        got.fromTerminal,
      );
    });
  };

  onMount(() => {
    // Capture phase and nothing after it, so the press reaches no shortcut, dialog or terminal.
    const onKey = (event: KeyboardEvent) => {
      const slot = at();
      if (!slot) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      // The Enter that started the wait may still be held.
      if (event.repeat) return;
      const plain =
        !event.ctrlKey && !event.altKey && !event.metaKey && !event.shiftKey;
      if (plain && event.key === "Escape") {
        stop();
        setNote(undefined);
      } else if (plain && ["Backspace", "Delete"].includes(event.key)) {
        stop();
        change(slot.shortcut, (now) => rebind(now, slot, ""));
      } else {
        record(slot, event);
      }
    };
    window.addEventListener("keydown", onKey, true);
    onCleanup(() => {
      window.removeEventListener("keydown", onKey, true);
      stop();
    });
  });

  return {
    note,
    waitsAt: (slot: Slot) =>
      at()?.shortcut === slot.shortcut && at()?.slot === slot.slot,
    slotsOf: (shortcut: Shortcut) =>
      keys.bindings().filter((b) => b.shortcut === shortcut),
    start,
    /** The focus left the waiting button, for another control or another window. */
    left: (slot: Slot) => {
      if (at()?.shortcut !== slot.shortcut || at()?.slot !== slot.slot) return;
      stop();
      setNote(undefined);
    },
    reset: (shortcut: Shortcut) => {
      stop();
      void keys.settled().then(() => {
        const slots = keys.bindings().filter((b) => b.shortcut === shortcut);
        const losers = slots
          .flatMap((b) => holders(keys.bindings(), b.usual))
          .filter((b) => b.shortcut !== shortcut);
        const first = { shortcut, slot: 0 };
        settle(first, losers, (now) =>
          slots.reduce((all, b) => rebind(all, b, b.usual, losers), now),
        );
        if (losers.length === 0) focus(first);
      });
    },
    /** Closes an open question; false when there was none. */
    dismiss: (): boolean => {
      const open = note();
      if (!open?.take) return false;
      setNote(undefined);
      focus({ shortcut: open.shortcut, slot: 0 });
      return true;
    },
    quiet: () => {
      stop();
      setNote(undefined);
    },
    /** For a screen reader, which is not told of a focused button's new text. */
    said: () => {
      const slot = at();
      const text = note()?.text;
      if (text !== undefined) return text;
      return slot
        ? `Press the new keys for ${nameOf(slot.shortcut)}. ${HOW}`
        : "";
    },
    keep: (slot: Slot, button: HTMLButtonElement) => {
      buttons.set(`${slot.shortcut} ${String(slot.slot)}`, button);
    },
  };
}

export type Recorder = ReturnType<typeof createRecorder>;

/** One action's keys as buttons, its Reset, and what the last press came to. */
export function ShortcutRow(props: { row: ChangeableRow; recorder: Recorder }) {
  const recorder = () => props.recorder;
  const slots = () => recorder().slotsOf(props.row.shortcut);
  const note = () => {
    const said = recorder().note();
    return said?.shortcut === props.row.shortcut ? said : undefined;
  };
  const waits = () => slots().some((slot) => recorder().waitsAt(slot));
  return (
    <>
      <dt>{props.row.does}</dt>
      <dd>
        <Index each={slots()}>
          {(slot) => (
            <button
              type="button"
              class="key-button"
              classList={{
                waiting: recorder().waitsAt(slot()),
                none: slot().keys === "",
              }}
              aria-label={
                recorder().waitsAt(slot())
                  ? `Press the new keys for ${props.row.does}`
                  : `${props.row.does}: ${shownKeys(slot().keys) || "no keys"}. Change`
              }
              ref={(el) => {
                recorder().keep(untrack(slot), el);
              }}
              onClick={() => {
                recorder().start(slot());
              }}
              onBlur={() => {
                recorder().left(slot());
              }}
            >
              {recorder().waitsAt(slot())
                ? "Press keys…"
                : shownKeys(slot().keys) || "No keys"}
            </button>
          )}
        </Index>
        <Show when={slots().some((slot) => slot.keys !== slot.usual)}>
          <button
            type="button"
            class="key-reset"
            aria-label={`Reset ${props.row.does}`}
            onClick={() => {
              recorder().reset(props.row.shortcut);
            }}
          >
            Reset
          </button>
        </Show>
      </dd>
      <Show
        when={note()}
        fallback={
          <Show when={waits()}>
            <dd class="key-note">{HOW}</dd>
          </Show>
        }
      >
        {(said) => (
          <dd class="key-note" classList={{ bad: said().bad === true }}>
            <span>{said().text}</span>
            <Show when={said().take}>
              {(take) => (
                <>
                  <button
                    type="button"
                    class="secondary"
                    ref={(el) => {
                      // Not in the page yet while the row is being built.
                      queueMicrotask(() => {
                        el.focus();
                      });
                    }}
                    onClick={() => {
                      take()();
                    }}
                  >
                    Use here instead
                  </button>
                  <button
                    type="button"
                    class="secondary"
                    onClick={() => {
                      recorder().dismiss();
                    }}
                  >
                    Cancel
                  </button>
                </>
              )}
            </Show>
          </dd>
        )}
      </Show>
    </>
  );
}

/** Puts every shortcut back, once the user has said so twice. */
export function ResetAll(props: {
  asking: boolean;
  onAsk: (asking: boolean) => void;
  onReset: () => void;
  error: string | undefined;
}) {
  return (
    <div class="key-reset-all">
      <Show
        when={props.asking}
        fallback={
          <button
            type="button"
            class="secondary"
            onClick={() => {
              props.onAsk(true);
            }}
          >
            Reset all
          </button>
        }
      >
        <span>Put every shortcut back to its default?</span>
        <For
          each={[
            {
              label: "Reset all",
              run: () => {
                props.onReset();
              },
            },
            {
              label: "Cancel",
              run: () => {
                props.onAsk(false);
              },
            },
          ]}
        >
          {(choice) => (
            <button
              type="button"
              class="secondary"
              ref={(el) => {
                if (choice.label === "Cancel") {
                  queueMicrotask(() => {
                    el.focus();
                  });
                }
              }}
              onClick={() => {
                choice.run();
              }}
            >
              {choice.label}
            </button>
          )}
        </For>
      </Show>
      <Show when={props.error}>
        {(error) => <p class="error">Not saved: {error()}</p>}
      </Show>
    </div>
  );
}
