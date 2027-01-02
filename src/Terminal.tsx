import { FitAddon } from "@xterm/addon-fit";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { WebglAddon } from "@xterm/addon-webgl";
import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import {
  createEffect,
  createMemo,
  createSignal,
  on,
  onCleanup,
  onMount,
  Show,
  untrack,
} from "solid-js";

import type { LiveState } from "./board";
import { terminalFont } from "./font";
import {
  asPaste,
  CLAUDE_COPY,
  holdsText,
  isReport,
  movesCursor,
  PLATFORM,
  pasteInput,
  type TabKind,
  type TerminalAction,
  terminalAction,
  terminalHandlesKey,
} from "./keys";
import {
  type AgyChat,
  type HandChat,
  PtySession,
  type Resume,
  settledResize,
  type SpawnSpec,
} from "./pty";
import { START_FAIL_MS } from "./chatFile";
import { attachLinks, type PickedLink } from "./links";
import { endedScreen } from "./endedScreen";
import { dropText } from "./fileDrop";
import { agyInput, isBlankDraft } from "./agyInput";
import { endsAtCursor } from "./agyPrompt";
import { type Screen, screenOf } from "./agyTools";
import { PROGRAM_MODES_OFF } from "./programModes";
import { throttle } from "./throttle";
import { agyAsksTrust, promptedFolder } from "./trustPrompt";
import { sendTypedText } from "./typedText";
import { openLink } from "./updates";
import { attachWheel } from "./wheel";

const FIT_INTERVAL_MS = 30;
const TRUST_SCAN_MS = 500;
// Quiet time before the program hears of a new size; each resize makes Claude Code redraw its screen.
const PTY_RESIZE_SETTLE_MS = 120;
// Long enough for a large chat to load; the first state report usually ends it sooner.
const RESUMING_NOTICE_MS = 20_000;
const MISSING_NOTICE_MS = 10_000;
const RESUMING = "Resuming chat…";
const MISSING = "The saved chat is gone. This is a new one.";
const ENDED = "The chat ended. Resume chat is in the tab's menu.";

/** The rows on screen as text, top to bottom. */
function visibleLines(
  term: Terminal,
  top = term.buffer.active.viewportY,
): string[] {
  const buffer = term.buffer.active;
  const lines: string[] = [];
  for (let row = 0; row < term.rows; row++) {
    lines.push(buffer.getLine(top + row)?.translateToString() ?? "");
  }
  return lines;
}

function canvasesOf(term: Terminal): HTMLCanvasElement[] {
  return [...(term.element?.querySelectorAll("canvas") ?? [])];
}

// xterm learns that it is on screen a frame late, which would show an empty tab first, so it is told here.
function setDrawing(term: Terminal, on: boolean): void {
  const { _core: core } = term as Terminal & {
    _core?: {
      _renderService?: {
        _handleIntersectionChange?: (entry: {
          isIntersecting: boolean;
        }) => void;
      };
    };
  };
  try {
    core?._renderService?._handleIntersectionChange?.({ isIntersecting: on });
  } catch (error) {
    console.warn("xterm finds out by itself, a frame late:", error);
  }
}

// WebKit keeps only a few WebGL contexts alive, so only the tab on screen holds one.
export function createRenderer(term: Terminal): {
  show: () => void;
  hide: () => void;
} {
  let webgl: WebglAddon | undefined;
  let contexts: WebGL2RenderingContext[] = [];
  const drop = () => {
    webgl?.dispose();
    webgl = undefined;
    // The addon leaves its context to the garbage collector, which may not run before the next tab needs one.
    for (const gl of contexts) {
      gl.getExtension("WEBGL_lose_context")?.loseContext();
    }
    contexts = [];
  };
  const load = () => {
    if (webgl) return;
    try {
      const addon = new WebglAddon();
      // Disposing the addon on a lost context hands drawing back to the DOM renderer.
      addon.onContextLoss(() => {
        if (webgl === addon) drop();
      });
      const before = new Set(canvasesOf(term));
      term.loadAddon(addon);
      webgl = addon;
      // A canvas the addon drew in 2D has no WebGL context, so it is skipped.
      contexts = canvasesOf(term)
        .filter((canvas) => !before.has(canvas))
        .flatMap((canvas) => canvas.getContext("webgl2") ?? []);
    } catch (error) {
      console.warn("WebGL unavailable, using the DOM renderer:", error);
    }
  };
  return {
    show: () => {
      load();
      setDrawing(term, true);
    },
    hide: () => {
      // Without it xterm still counts a hidden tab as on screen, and nothing but the call in `show` would wake it.
      if (CSS.supports("content-visibility", "hidden")) setDrawing(term, false);
      drop();
    },
  };
}

/** `send` goes straight to the program, so a copy never counts as typing. */
export function runAction(
  term: Terminal,
  action: TerminalAction,
  kind: TabKind,
  send: (keys: string) => void,
): void {
  if (action.kind === "send") term.input(action.bytes);
  else if (action.kind === "clear") term.clear();
  else if (action.kind === "selectAll") term.selectAll();
  else if (term.hasSelection()) copySelection(term);
  // Full-screen Claude Code draws its own selection, which xterm knows nothing of; nothing else is known to take this key safely.
  else if (
    kind === "claude" &&
    term.modes.mouseTrackingMode !== "none" &&
    term.buffer.active.type === "alternate"
  )
    send(CLAUDE_COPY);
}

export function copySelection(term: Terminal): void {
  const text = term.getSelection();
  if (!text) return;
  navigator.clipboard.writeText(text).catch((error: unknown) => {
    console.error("copy failed:", error);
  });
}

/** Sends one local command with Enter; only for `/add-dir`, never a prompt. */
export interface Sender {
  empty: () => boolean;
  /** The core typed text into the program by itself, so `empty` is over. */
  filled: () => void;
  /** The core is about to do so: `empty` is over until `coreTyped`, whatever the user presses. */
  coreTypes: () => void;
  /** It is done; `typed` says whether the text is there, until the user sends or clears it. */
  coreTyped: (typed: boolean) => void;
  send: (command: string) => void;
  /** Once the program has everything sent to it so far. */
  written: () => Promise<void>;
  /** Milliseconds since something was last typed into the program, by the user or for them. */
  quiet: () => number;
  /** When the user last pressed Enter, in milliseconds. */
  entered: () => number;
  /** What Antigravity shows in its input; see `agyInput`. */
  input: () => string | undefined;
  /** What the pane shows now. */
  screen: () => Screen;
  /** Whether this text ends where the cursor stands. */
  endsWith: (text: string) => boolean;
  /** Sends keys as they are, which `quiet` doesn't count but `empty` does. */
  keys: (keys: string) => void;
}

export function TerminalView(props: {
  tab: number;
  /** Read at each start, so a restart runs the tab as it is then. */
  spec: SpawnSpec;
  /** A new number starts the tab's program again in this same terminal, which keeps what it showed. */
  run: number;
  /** The program is stopped while its chat moves; its exit shows nothing, and the next `run` starts it again. */
  paused?: boolean;
  /** Shown over the terminal while it is paused. */
  note?: string;
  /** Read on each key and paste, so it follows a chat that ends or starts in the tab. */
  kind: TabKind;
  imagePasteKey: string | null;
  input: string | null;
  active: boolean;
  /** Takes the keyboard when active; false for the other half of a split. */
  focused?: boolean;
  onState: (state: LiveState) => void;
  onExit: () => void;
  /** The program could not be started, so there was no exit; Enter tries again. */
  onStartFailed?: () => void;
  /** The program's output stopped while it still runs, so it can only be started again. */
  onLost?: () => void;
  /** A resumed chat failed at start twice in a row, so Enter no longer starts it again. */
  onResumeFailed?: () => void;
  /** The saved chat is gone, so the program started a new one. */
  onChatMissing?: () => void;
  /** What the pane runs, by name: its exit or failed start offers Enter to start it again. */
  restartLabel?: string;
  onRestart?: () => void;
  /** The chat ended by itself, so this pane now runs the shell. */
  onEnded: () => void;
  /** A `claude` the user started in this pane's shell started or ended. */
  onChat?: (chat: HandChat) => void;
  /** What the core learned of the pane's Antigravity chat. */
  onAgy?: (chat: AgyChat) => void;
  /** Hands over a function that types into this pane without Enter; the returned function takes it back. */
  onTyper?: (type: (text: string) => void) => () => void;
  /** Hands over a function that types dropped files' paths, quoted for the program, without Enter. */
  onDropper?: (drop: (paths: readonly string[]) => void) => () => void;
  /** Hands over a function that gives this pane the keyboard. */
  onFocuser?: (focus: () => void) => () => void;
  /** A web link in the pane was right-clicked. */
  onLink?: (link: PickedLink) => void;
  /** Hands over the one way to send a local command with Enter (only `/add-dir`), and whether the input is empty. */
  onSender?: (sender: Sender) => () => void;
  /** The chat's extra folders, which Claude Code may ask to trust. */
  dirs?: readonly string[];
  /** Another note holds the hint back; the screen is read again once it goes. */
  trustHeld?: boolean;
  /** Claude Code's trust question about one of `dirs` is on screen; it is only read, never answered. */
  onTrustPrompt?: (folder: string) => void;
  /** Whether Antigravity's question about the tab's own folder is on screen, told as the screen changes. */
  onAgyTrustPrompt?: (asks: boolean) => void;
  /** The user typed or pasted text into the program. */
  onTyping?: () => void;
}) {
  let host: HTMLDivElement | undefined;
  const [notice, setNotice] = createSignal<string>();

  onMount(() => {
    if (!host) return;
    const element = host;
    let disposed = false;
    const term = new Terminal({
      fontFamily: terminalFont(PLATFORM),
      fontSize: 14,
      cursorBlink: true,
      scrollback: 10_000,
      theme: { background: "#1a1a1a" },
      // Option+B, Option+F and Option+arrows move by word in shells, as in Terminal.app with this set.
      macOptionIsMeta: PLATFORM === "mac",
      // The Unicode 11 widths below are a proposed API in xterm 6.
      allowProposedApi: true,
    });
    // Emoji such as ✅ take two columns, as Claude Code counts them, so its tables line up.
    term.loadAddon(new Unicode11Addon());
    term.unicode.activeVersion = "11";
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(element);
    const renderer = createRenderer(term);
    fit.fit();
    // Follows the tab, so a chat that ends or starts in it changes what Shift+Enter sends.
    let kind = props.kind;
    createEffect(() => {
      kind = props.kind;
    });
    term.attachCustomKeyEventHandler((event) => {
      const action =
        event.type === "keydown" ? terminalAction(event, kind) : undefined;
      if (!action) return terminalHandlesKey(event);
      event.preventDefault();
      runAction(term, action, kind, sendKeys);
      return false;
    });
    const sendKeys = (keys: string) => {
      session?.write(keys);
    };
    attachWheel(term, () => kind, sendKeys);
    const stopTyped = sendTypedText(term);
    const detachLinks = attachLinks(
      term,
      element,
      (link) => {
        untrack(() => props.onLink)?.(link);
      },
      (url) => {
        openLink(url).catch((error: unknown) => {
          console.error("link not opened:", error);
        });
      },
    );
    const unfocus = props.onFocuser?.(() => {
      term.focus();
    });

    // Read once: a pane keeps its tab for its whole life.
    const tab = props.tab;
    // Only the latest program's events count; one stopped for a move or a restart says nothing more.
    let paused = untrack(() => props.paused ?? false);
    const heard = (from: PtySession) =>
      !disposed && !paused && from === session;
    let noticeTimer: ReturnType<typeof setTimeout> | undefined;
    const showNotice = (text: string, ms: number) => {
      clearTimeout(noticeTimer);
      setNotice(text);
      noticeTimer = setTimeout(() => {
        if (notice() === text) setNotice(undefined);
      }, ms);
    };
    // Starts the tab's program in this pane; after an ended chat the core runs the shell instead.
    const resizer = settledResize((size) => {
      session?.resize(size);
    }, PTY_RESIZE_SETTLE_MS);
    // The program exited and the pane offers to start it again.
    let down = false;
    // Resumes in a row that died before the chat reported anything; two stop Enter from repeating it.
    let failedResumes = 0;
    // An `agy` typed in this shell was stopped, so it never turned its own screen modes off.
    let agyStopped = false;
    // Whether the running program has drawn: what an earlier one asked can still be on screen.
    let drawn = false;
    const trustScan = throttle(() => {
      if (disposed) return;
      // Not from the scrolled view, or looking back would seem to answer it.
      const asks =
        kind === "cli" &&
        drawn &&
        agyAsksTrust(visibleLines(term, term.buffer.active.baseY));
      untrack(() => props.onAgyTrustPrompt)?.(asks);
      const dirs = untrack(() => props.dirs) ?? [];
      if (kind !== "claude" || dirs.length === 0) return;
      const folder = promptedFolder(visibleLines(term), dirs);
      if (folder !== undefined) untrack(() => props.onTrustPrompt)?.(folder);
    }, TRUST_SCAN_MS);
    createEffect(
      on(
        () => props.trustHeld ?? false,
        (held) => {
          if (!held) trustScan.call();
        },
        { defer: true },
      ),
    );
    const start = (firstInput: string | null): PtySession => {
      drawn = false;
      let input = firstInput;
      const startedAt = Date.now();
      let reported = false;
      let exited = false;
      let answered: Resume | undefined;
      let running = true;
      const stopped = () => {
        running = drawn = false;
        trustScan.call();
      };
      const size = { cols: term.cols, rows: term.rows };
      resizer.started(size);
      const current = new PtySession(
        untrack(() => props.spec),
        size,
        {
          output: (bytes) => {
            if (!heard(current)) return;
            term.write(bytes, () => {
              current.drawn(bytes.length);
              drawn = running;
              trustScan.call();
              // After the first draw, so it follows xterm's answer to ConPTY's cursor query.
              if (input) current.write(input);
              input = null;
            });
          },
          exit: (code, ended) => {
            if (!heard(current)) return;
            stopped();
            // A resume that failed as it started must not still say it is resuming.
            if (notice() === RESUMING) setNotice(undefined);
            if (ended) {
              props.onEnded();
              // Read once the chat's last bytes are drawn, and start the shell after, so its prompt is never cleared.
              term.write("", () => {
                if (!heard(current)) return;
                // A lost connection may have held keys back; the shell takes them.
                down = false;
                term.write(endedScreen(visibleLines(term)));
                session = start(null);
              });
              return;
            }
            exited = true;
            const label = untrack(() => props.restartLabel);
            const shown =
              code === null ? "no exit code" : `code ${String(code)}`;
            const atStart = !reported && Date.now() - startedAt < START_FAIL_MS;
            const settle = (resume: Resume) => {
              if (!heard(current)) return;
              const failedAtStart = resume === "resuming" && atStart;
              failedResumes = failedAtStart ? failedResumes + 1 : 0;
              const exitLine = `\r\n\x1b[2m${label ?? ""} exited (${shown}).`;
              if (label !== undefined && failedResumes >= 2) {
                down = false;
                term.write(
                  `${exitLine} ${label} couldn't resume this chat.\x1b[0m\r\n`,
                );
                untrack(() => props.onResumeFailed)?.();
              } else if (label === undefined) {
                term.write(`\r\n\x1b[2m[exited with ${shown}]\x1b[0m\r\n`);
              } else {
                down = true;
                term.write(
                  `${exitLine} Press Enter to start it again.\x1b[0m\r\n`,
                );
              }
              props.onExit();
            };
            // The exit can arrive before the start's own answer; then whether it resumed is read once that is in.
            if (answered === undefined) void current.resume.then(settle);
            else settle(answered);
          },
          lost: () => {
            if (!heard(current)) return;
            stopped();
            if (notice() === RESUMING) setNotice(undefined);
            const label = untrack(() => props.restartLabel);
            // Keys reach nothing now; Enter starts the program again, and the core ends the old one first.
            down = label !== undefined;
            const what = label ?? "the program";
            const next = down ? " Press Enter to restart it." : "";
            term.write(
              `\r\n\x1b[2mLost connection to ${what}.${next}\x1b[0m\r\n`,
            );
            untrack(() => props.onLost)?.();
          },
          state: (state) => {
            if (!heard(current)) return;
            // The chat came up, so a later exit is not a failed resume.
            reported = true;
            failedResumes = 0;
            if (notice() === RESUMING) setNotice(undefined);
            props.onState(state);
          },
          chat: (chat) => {
            if (!heard(current)) return;
            // A new chat in the shell makes the old one's notice stale.
            if (chat.chat === "started" && notice() === ENDED)
              setNotice(undefined);
            if (chat.chat === "ended" && agyStopped) {
              agyStopped = false;
              term.write(PROGRAM_MODES_OFF);
            }
            props.onChat?.(chat);
          },
          agy: (chat) => {
            if (!heard(current)) return;
            if (chat.agy === "up") {
              // The chat came up, so a later exit is not a failed resume.
              reported = true;
              failedResumes = 0;
            }
            agyStopped = chat.agy === "openIn";
            if (notice() === RESUMING) setNotice(undefined);
            if (chat.agy === "notFound") showNotice(MISSING, MISSING_NOTICE_MS);
            props.onAgy?.(chat);
          },
        },
        tab,
      );
      current.started.catch((error: unknown) => {
        if (!heard(current)) return;
        stopped();
        down = untrack(() => props.restartLabel) !== undefined;
        const next = down
          ? "\x1b[2mPress Enter to start it again.\x1b[0m\r\n"
          : "";
        term.write(`\x1b[31m${String(error)}\x1b[0m\r\n${next}`);
        untrack(() => props.onStartFailed)?.();
      });
      void current.resume.then((resume) => {
        answered = resume;
        if (!heard(current) || resume === "new") return;
        if (resume === "ended") {
          props.onEnded();
          showNotice(ENDED, MISSING_NOTICE_MS);
        } else if (resume === "resuming") {
          // A program that already exited is not resuming any more.
          if (!exited) showNotice(RESUMING, RESUMING_NOTICE_MS);
        } else {
          untrack(() => props.onChatMissing)?.();
          showNotice(MISSING, MISSING_NOTICE_MS);
        }
      });
      return current;
    };
    // A pane shown while its chat moves waits for the move, so it never starts the chat where it was.
    let session: PtySession | undefined = paused
      ? undefined
      : start(props.input);
    // Typed as a paste, so the program sees what a pasted path would be: Claude Code makes an image's path an attachment.
    // A shell's quoting holds even while a `claude` runs in it, since the shell may own the prompt again before that is reported.
    const undrop = props.onDropper?.((paths) => {
      const from = session;
      void from?.quoting.then((quoting) => {
        if (!heard(from)) return;
        const text = dropText(paths, quoting);
        if (text) term.paste(text);
        // Another pane may have been picked while the program was starting.
        if (untrack(() => props.focused ?? true)) term.focus();
      });
    });

    // Anything typed or pasted since the last Enter or Ctrl+C is still in Claude Code's input, so nothing may be sent over it.
    let typed = false;
    // The same for what the core puts there, apart, as an Enter before it arrives doesn't send it.
    let coreComing = 0;
    let coreText = false;
    /** After keys to the program, which can also send or clear what the core put there. */
    const keysSent = (keys: string) => {
      typed = holdsText(typed, keys, kind);
      coreText &&= holdsText(true, keys, kind);
    };
    // Antigravity draws spaces as a cursor move alone, so with the cursor back at the start only this tells them from an empty input.
    let onlySpaces = false;
    const agyDraft = () => {
      const shown = agyInput(term.buffer.active);
      return shown === "" && onlySpaces ? " " : shown;
    };
    let lastTyped = -Infinity;
    let lastEnter = -Infinity;
    // Capture phase, so an image paste never reaches xterm's own text-paste handler.
    const onPaste = (event: ClipboardEvent) => {
      const input =
        event.clipboardData &&
        pasteInput(event.clipboardData, props.imagePasteKey);
      if (!input) return;
      event.preventDefault();
      event.stopPropagation();
      // The program reads the image off the clipboard into its input.
      typed = true;
      lastTyped = Date.now();
      props.onTyping?.();
      session?.write(input);
    };
    element.addEventListener("paste", onPaste, true);
    const untype = props.onTyper?.((text) => {
      typed = true;
      lastTyped = Date.now();
      session?.write(asPaste(text));
      term.focus();
    });
    const unsend = props.onSender?.({
      empty: () => !typed && !coreText && coreComing === 0,
      filled: () => {
        typed = true;
      },
      coreTypes: () => {
        coreComing++;
      },
      coreTyped: (there) => {
        // The program started again since, so the text went to the one before.
        if (coreComing === 0) return;
        coreComing--;
        coreText ||= there;
      },
      send: (command) => {
        session?.write(`${asPaste(command)}\r`);
      },
      written: async () => {
        await session?.written();
      },
      quiet: () => Date.now() - lastTyped,
      entered: () => lastEnter,
      input: agyDraft,
      screen: () => screenOf(term.buffer.active, term.rows),
      endsWith: (text) => endsAtCursor(term.buffer.active, text),
      keys: (keys) => {
        keysSent(keys);
        session?.write(keys);
      },
    });
    // Memos, since both are read from maps of every tab, and another tab's restart or move must not touch this one.
    const runNumber = createMemo(() => props.run);
    const pausing = createMemo(() => props.paused ?? false);
    // A pause stops the program and keeps the screen and its scroll; the next run starts the tab's program under it.
    createEffect(
      on(
        [runNumber, pausing],
        ([, pause]) => {
          session?.kill();
          paused = pause;
          if (pause) return;
          typed = false;
          coreComing = 0;
          coreText = false;
          onlySpaces = false;
          down = false;
          term.write(PROGRAM_MODES_OFF);
          session = start(untrack(() => props.input));
        },
        { defer: true },
      ),
    );

    const subscriptions = [
      term.onData((data) => {
        // Nothing runs to read keys; Enter asks for the program again, which starts it rather than typing into it.
        if (down) {
          if (data === "\r") untrack(() => props.onRestart)?.();
          return;
        }
        keysSent(data);
        if (!isReport(data)) {
          // Read before the key moves the cursor, while the spaces still show.
          onlySpaces = movesCursor(data) && isBlankDraft(agyDraft());
          lastTyped = Date.now();
        }
        if (!typed && data.endsWith("\r")) lastEnter = lastTyped;
        if (typed) untrack(() => props.onTyping)?.();
        session?.write(data);
      }),
      term.onResize((size) => {
        resizer.call(size);
      }),
      term.onSelectionChange(() => {
        copySelection(term);
      }),
    ];
    // A hidden tab skips the reflow and its program's redraw until it shows, then fits once.
    let unfitted = false;
    const refit = throttle(() => {
      if (untrack(() => props.active)) fit.fit();
      else unfitted = true;
    }, FIT_INTERVAL_MS);
    const observer = new ResizeObserver(refit.call);
    observer.observe(element);
    // A browser reports no new size of what a hidden pane holds, only of the pane itself.
    if (element.parentElement) observer.observe(element.parentElement);
    createEffect(() => {
      if (!props.active) {
        renderer.hide();
        return;
      }
      renderer.show();
      if (unfitted) {
        unfitted = false;
        fit.fit();
      }
      if (props.focused ?? true) term.focus();
    });

    onCleanup(() => {
      disposed = true;
      untype?.();
      undrop?.();
      unsend?.();
      unfocus?.();
      stopTyped();
      detachLinks();
      clearTimeout(noticeTimer);
      observer.disconnect();
      refit.cancel();
      trustScan.cancel();
      resizer.cancel();
      element.removeEventListener("paste", onPaste, true);
      subscriptions.forEach((subscription) => {
        subscription.dispose();
      });
      session?.kill();
      renderer.hide();
      term.dispose();
    });
  });

  return (
    <>
      <div
        class="terminal"
        ref={(el) => {
          host = el;
        }}
      />
      <Show when={props.paused && props.note}>
        {(text) => (
          <p class="terminal-notice" role="status">
            {text()}
          </p>
        )}
      </Show>
      <Show when={!props.paused && notice()}>
        {(text) => (
          <button
            type="button"
            class="terminal-notice"
            title="Dismiss"
            onClick={() => {
              setNotice(undefined);
            }}
          >
            {text()}
          </button>
        )}
      </Show>
    </>
  );
}
