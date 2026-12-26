import { createSignal, For, onCleanup, onMount, Show } from "solid-js";

import { backdropDismiss } from "./backdrop";
import { CloseIcon } from "./icons";
import { shortcutSheet } from "./keys";
import type { ShortcutKeysState } from "./shortcutKeys";
import { createRecorder, ResetAll, ShortcutRow } from "./ShortcutRows";

/** The sheet's controls Tab can reach: enabled, and not inside a closed `<details>` other than its summary. */
function tabStops(sheet: HTMLElement): HTMLElement[] {
  return [
    ...sheet.querySelectorAll<HTMLElement>(
      "button, input, select, textarea, summary",
    ),
  ].filter(
    (el) =>
      !el.matches(":disabled") &&
      (el.tagName === "SUMMARY" || !el.closest("details:not([open])")),
  );
}

/** Wraps Tab and Shift+Tab inside the sheet, so focus never reaches the page behind a modal. */
export function keepInside(sheet: HTMLElement, event: KeyboardEvent): boolean {
  const stops = tabStops(sheet);
  const first = stops[0];
  const last = stops.at(-1);
  const active = document.activeElement;
  if (!first || !last) return true;
  const target =
    active === null || !sheet.contains(active)
      ? first
      : event.shiftKey && (active === first || active === sheet)
        ? last
        : !event.shiftKey && active === last
          ? first
          : undefined;
  target?.focus();
  return target !== undefined;
}

/** Every app shortcut and where to change them, over whatever is showing; Escape, a click outside or its own chord closes it. */
export function ShortcutsSheet(props: {
  keys: ShortcutKeysState;
  onClose: () => void;
}) {
  let sheet: HTMLDivElement | undefined;
  const sections = shortcutSheet();
  const recorder = createRecorder(
    // The app makes one for the life of its window.
    // eslint-disable-next-line solid/reactivity
    props.keys,
    sections.flatMap(({ rows }) =>
      rows.flatMap(({ does, shortcut }) =>
        shortcut === undefined ? [] : [{ does, shortcut }],
      ),
    ),
  );
  const [askingAll, setAskingAll] = createSignal(false);
  const [allError, setAllError] = createSignal<string>();
  const changed = () => props.keys.bindings().some((b) => b.keys !== b.usual);
  const askAll = (asking: boolean) => {
    recorder.quiet();
    setAllError(undefined);
    setAskingAll(asking);
    if (!asking) sheet?.focus();
  };
  onMount(() => {
    // Usually the terminal, which should have the keyboard back once the sheet closes.
    const opener = document.activeElement;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        if (askingAll()) askAll(false);
        else if (!recorder.dismiss()) props.onClose();
      } else if (event.key === "Tab" && sheet && keepInside(sheet, event)) {
        event.preventDefault();
      }
    };
    window.addEventListener("keydown", onKey);
    onCleanup(() => {
      window.removeEventListener("keydown", onKey);
      if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
    });
    sheet?.focus();
  });

  return (
    <div
      class="sheet-backdrop"
      {...backdropDismiss(() => {
        props.onClose();
      })}
    >
      <div
        class="sheet"
        role="dialog"
        aria-modal="true"
        aria-labelledby="sheet-title"
        tabIndex={-1}
        ref={(el) => {
          sheet = el;
        }}
      >
        <header class="sheet-head">
          <h2 id="sheet-title">Keyboard shortcuts</h2>
          <button
            type="button"
            class="icon-button"
            aria-label="Close"
            onClick={() => {
              props.onClose();
            }}
          >
            <CloseIcon />
          </button>
        </header>
        <p class="sheet-lead">
          Press a shortcut to change it. The ones without a button are fixed.
        </p>
        <p class="sheet-said" role="status">
          {recorder.said()}
        </p>
        <For each={sections}>
          {(section) => (
            <section class="sheet-section">
              <h3>{section.title}</h3>
              <dl class="sheet-keys">
                <For each={section.rows}>
                  {(row) => (
                    <Show
                      when={row.shortcut}
                      fallback={
                        <>
                          <dt>{row.does}</dt>
                          <dd>
                            <For each={row.keys}>
                              {(keys) => <kbd class="fixed">{keys}</kbd>}
                            </For>
                          </dd>
                        </>
                      }
                    >
                      {(shortcut) => (
                        <ShortcutRow
                          row={{ does: row.does, shortcut: shortcut() }}
                          recorder={recorder}
                        />
                      )}
                    </Show>
                  )}
                </For>
              </dl>
            </section>
          )}
        </For>
        <Show when={changed()}>
          <ResetAll
            asking={askingAll()}
            onAsk={askAll}
            onReset={() => {
              props.keys.resetAll().then(
                () => {
                  setAskingAll(false);
                  // A row may have started to wait meanwhile, and losing the focus would end that.
                  if (!props.keys.waiting()) sheet?.focus();
                },
                (error: unknown) => {
                  setAllError(String(error));
                },
              );
            }}
            error={allError()}
          />
        </Show>
      </div>
    </div>
  );
}
