import { createSignal, For, Show } from "solid-js";

import { shortcutSheet } from "./keys";
import type { ShortcutKeysState } from "./shortcutKeys";
import { createRecorder, ResetAll, ShortcutRow } from "./ShortcutRows";
import { Dialog } from "./ui/Dialog";
import { Note } from "./ui/Form";

/** Every app shortcut and where to change them, over whatever is showing; Escape, a click outside or its own chord closes it. */
export function ShortcutsSheet(props: {
  keys: ShortcutKeysState;
  onClose: () => void;
}) {
  let sheet: HTMLElement | undefined;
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

  return (
    <Dialog
      titleId="sheet-title"
      title="Keyboard shortcuts"
      onDismiss={(event) => {
        if (event && askingAll()) askAll(false);
        else if (!event || !recorder.dismiss()) props.onClose();
      }}
      onClose={() => {
        props.onClose();
      }}
      focus={(el) => (sheet = el)}
    >
      <Note class="sheet-lead">
        Press a shortcut to change it. The ones without a button are fixed.
      </Note>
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
    </Dialog>
  );
}
