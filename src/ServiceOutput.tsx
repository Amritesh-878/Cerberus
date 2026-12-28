import { FitAddon } from "@xterm/addon-fit";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import { createSignal, onCleanup, onMount, Show, untrack } from "solid-js";

import { terminalFont } from "./font";
import { matches, PLATFORM } from "./keys";
import { attachLinks, type PickedLink } from "./links";
import { type ServiceId, watchOutput } from "./services";
import { copySelection, createRenderer } from "./Terminal";
import { throttle } from "./throttle";
import { Button } from "./ui/Button";
import { openLink } from "./updates";

const FIT_INTERVAL_MS = 30;
const COPY_KEY = PLATFORM === "mac" ? "Cmd+C" : "Ctrl+C";

function hasText(term: Terminal): boolean {
  const buffer = term.buffer.active;
  for (let row = 0; row < buffer.length; row++) {
    if (buffer.getLine(row)?.translateToString(true).trim()) return true;
  }
  return false;
}

/** Keeps what comes while the left button is down on `element`, or its rows would move under the pointer and a drag end on another one. */
function heldWhilePressed<T>(element: HTMLElement, write: (piece: T) => void) {
  let pressed = false;
  let held: T[] = [];
  const release = () => {
    pressed = false;
    const pieces = held;
    held = [];
    for (const piece of pieces) write(piece);
  };
  const onDown = (event: MouseEvent) => {
    if (event.button === 0) pressed = true;
  };
  // After the release itself, so the selection ends on the rows the user saw.
  const onBlur = () => {
    if (pressed) setTimeout(release, 0);
  };
  const onUp = (event: MouseEvent) => {
    if (event.button === 0) onBlur();
  };
  // Let go where this window heard nothing of it.
  const onMove = (event: MouseEvent) => {
    if (pressed && (event.buttons & 1) === 0) release();
  };
  element.addEventListener("mousedown", onDown, true);
  window.addEventListener("mouseup", onUp, true);
  window.addEventListener("mousemove", onMove, true);
  window.addEventListener("blur", onBlur);
  return {
    write: (piece: T) => {
      if (pressed) held.push(piece);
      else write(piece);
    },
    stop: () => {
      held = [];
      element.removeEventListener("mousedown", onDown, true);
      window.removeEventListener("mouseup", onUp, true);
      window.removeEventListener("mousemove", onMove, true);
      window.removeEventListener("blur", onBlur);
    },
  };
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
  /** A link was right-clicked, which opens the same menu as in a tab. */
  onLink: (link: PickedLink & { focus: () => void }) => void;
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
    const still = heldWhilePressed(element, (bytes: Uint8Array) => {
      // Read once drawn, since a shell's first bytes only set the screen up.
      term.write(bytes, () => {
        setBlank(!hasText(term));
      });
    });
    // Read once: a new service gets a new view, keyed by the caller.
    const stop = watchOutput(props.service, still.write);
    const detachLinks = attachLinks(
      term,
      element,
      (link) => {
        untrack(() => props.onLink)({
          ...link,
          focus: () => {
            term.focus();
          },
        });
      },
      (url) => {
        openLink(url).catch((error: unknown) => {
          console.error("link not opened:", error);
        });
      },
    );
    const copy = term.onSelectionChange(() => {
      copySelection(term);
    });
    // Nothing runs here that could take the key, so it copies, as anywhere else.
    term.attachCustomKeyEventHandler((event) => {
      if (!matches(event, COPY_KEY, PLATFORM)) return true;
      if (event.type === "keydown") {
        event.preventDefault();
        copySelection(term);
      }
      return false;
    });

    onCleanup(() => {
      stop();
      still.stop();
      copy.dispose();
      detachLinks();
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
          <Button
            onClick={() => {
              props.onStart();
            }}
          >
            Start
          </Button>
        </div>
      </Show>
    </>
  );
}
