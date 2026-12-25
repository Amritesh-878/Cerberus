import { FitAddon } from "@xterm/addon-fit";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import { createSignal, onCleanup, onMount, Show } from "solid-js";

import { terminalFont } from "./font";
import { PLATFORM } from "./keys";
import { type ServiceId, watchOutput } from "./services";
import { createRenderer } from "./Terminal";
import { throttle } from "./throttle";

const FIT_INTERVAL_MS = 30;

function hasText(term: Terminal): boolean {
  const buffer = term.buffer.active;
  for (let row = 0; row < buffer.length; row++) {
    if (buffer.getLine(row)?.translateToString(true).trim()) return true;
  }
  return false;
}

/** A service's output, read only: what it printed so far, then as it comes. */
export function ServiceOutput(props: {
  service: ServiceId;
  name: string;
  /** Running, or about to be. */
  on: boolean;
  /** Why its last start failed. */
  problem: string | null;
  onStart: () => void;
}) {
  let host: HTMLDivElement | undefined;
  const [blank, setBlank] = createSignal(true);

  onMount(() => {
    if (!host) return;
    const element = host;
    const term = new Terminal({
      fontFamily: terminalFont(PLATFORM),
      fontSize: 14,
      cursorBlink: false,
      disableStdin: true,
      scrollback: 10_000,
      theme: { background: "#1a1a1a", cursor: "#1a1a1a" },
      allowProposedApi: true,
    });
    term.loadAddon(new Unicode11Addon());
    term.unicode.activeVersion = "11";
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(element);
    const renderer = createRenderer(term);
    renderer.show();
    fit.fit();
    const refit = throttle(() => {
      fit.fit();
    }, FIT_INTERVAL_MS);
    const observer = new ResizeObserver(refit.call);
    observer.observe(element);
    let printed = false;
    // Read once: a new service gets a new view, keyed by the caller.
    const stop = watchOutput(props.service, (bytes) => {
      // Read once drawn, since a shell's first bytes only set the screen up.
      term.write(bytes, () => {
        if (printed || !hasText(term)) return;
        printed = true;
        setBlank(false);
      });
    });
    const copy = term.onSelectionChange(() => {
      const text = term.getSelection();
      if (text) {
        navigator.clipboard.writeText(text).catch((error: unknown) => {
          console.error("copy failed:", error);
        });
      }
    });

    onCleanup(() => {
      stop();
      copy.dispose();
      observer.disconnect();
      refit.cancel();
      renderer.hide();
      term.dispose();
    });
  });

  return (
    <>
      <div
        class="terminal service-terminal"
        ref={(el) => {
          host = el;
        }}
      />
      <Show when={blank() && !props.on}>
        <div class="service-empty">
          <p>{props.name} isn't running.</p>
          <Show when={props.problem}>{(problem) => <p>{problem()}</p>}</Show>
          <button
            type="button"
            class="secondary"
            onClick={() => {
              props.onStart();
            }}
          >
            Start
          </button>
        </div>
      </Show>
    </>
  );
}
