import { Channel, invoke } from "@tauri-apps/api/core";

import type { LiveState } from "./board";
import type { PathQuoting } from "./fileDrop";

export interface SpawnSpec {
  program: string;
  args: string[];
  /** `null` starts in the user's home folder. */
  cwd: string | null;
  /** The account a shell in the tab runs on too, which an Antigravity chat itself ignores. */
  account: number | null;
  /** Folders beside `cwd` that a Claude Code or Antigravity chat starts with; the core checks each one. Missing means none. */
  dirs?: string[];
}

export interface ProgramChoice {
  id: string;
  label: string;
  /** `null` when the program is not installed. */
  program: string | null;
  args: string[];
  /** Sent for a paste of only an image, so the program reads the clipboard itself. */
  imagePasteKey: string | null;
  /** Whether the Shell button can open it. */
  isShell: boolean;
  /** What a shell runs to install the program while it is missing. */
  installCommand: string | null;
  /** The shell `installCommand` is written for; `null` means the user's own. */
  installShell: string | null;
  /** Where the core looked, while the program is missing. */
  searched: string | null;
}

export interface Size {
  cols: number;
  rows: number;
}

/** A `claude` or `agy` started by hand in a shell tab: `cwd` is its folder when the core found one, and `saved` says its chat can be resumed. */
export type HandChat =
  | {
      chat: "started";
      cwd: string | null;
      wrapped: boolean;
      cli: "claude" | "agy";
    }
  /** The chat can be resumed from here on. */
  | { chat: "kept" }
  | { chat: "ended"; saved: boolean };

/** An Antigravity chat: up with its title, not found when resumed, already running in another tab, or not followed as `agy` was too slow to answer. */
export type AgyChat =
  | { agy: "up"; title: string | null }
  | { agy: "notFound" }
  | { agy: "slow" }
  | { agy: "openIn"; tab: number };

export interface SessionHandlers {
  output: (bytes: Uint8Array) => void;
  /** `ended`: a Claude chat ended by itself, so the core runs the shell when the tab starts again. */
  exit: (code: number | null, ended: boolean) => void;
  /** The program's output stopped while it still runs; only a new start brings it back. */
  lost?: () => void;
  /** A Claude tab's chat state, or that of a `claude` started in a shell tab; other programs report none. */
  state?: (state: LiveState) => void;
  chat?: (chat: HandChat) => void;
  agy?: (chat: AgyChat) => void;
}

interface Exited {
  exitCode: number | null;
  ended?: boolean;
}

interface Lost {
  lost: boolean;
}

/** What a session's channel carries; output can come as a plain array (see `outputBytes`). */
type SessionEvent =
  ArrayBuffer | number[] | Exited | Lost | LiveState | HandChat | AgyChat;

/** Output bytes, or `undefined`; after one failed custom-protocol fetch Tauri sends output of 1 KiB or more as a number array. */
export function outputBytes(event: unknown): Uint8Array | undefined {
  if (event instanceof ArrayBuffer) return new Uint8Array(event);
  if (ArrayBuffer.isView(event))
    return new Uint8Array(event.buffer, event.byteOffset, event.byteLength);
  if (Array.isArray(event) && event.every((n) => typeof n === "number"))
    return Uint8Array.from(event);
  return undefined;
}

/** `missing`: the saved chat is gone, so a new one started; `ended`: the chat ended, so the shell runs. */
export type Resume = "new" | "resuming" | "missing" | "ended";

interface Spawned {
  id: number;
  resume: Resume;
  quoting: PathQuoting;
}

export function listPrograms(): Promise<ProgramChoice[]> {
  return invoke<ProgramChoice[]>("list_programs");
}

/** The command that updates an installed Antigravity CLI too old for Cerberus to follow its chats; `null` for any other. */
export function agyUpdate(): Promise<string | null> {
  return invoke<string | null>("agy_update");
}

const ACK_BATCH_BYTES = 64 * 1024;

/** A program in a pseudo-terminal; calls run in order, and those made before it starts wait. */
export class PtySession {
  readonly started: Promise<number>;
  readonly resume: Promise<Resume>;
  /** How a dropped path is typed for the program that started, which after an ended chat is the shell. */
  readonly quoting: Promise<PathQuoting>;
  #tail: Promise<unknown>;
  /** Nothing more is sent: the program exited, failed to start, or was killed. */
  #ended = false;
  /** The core reported the exit or the start failed, so there is nothing left to kill. */
  #gone = false;
  #killed = false;
  /** Output stopped while the program runs; its watcher's reports would only hide that from the tab. */
  #lost = false;
  #drawn = 0;

  /** `tab` lets the core save the tab's chat and resume it on the next start. */
  constructor(
    spec: SpawnSpec,
    size: Size,
    handlers: SessionHandlers,
    tab: number | null = null,
  ) {
    const events = new Channel<SessionEvent>((event) => {
      const bytes = outputBytes(event);
      if (bytes) {
        handlers.output(bytes);
      } else if (typeof event !== "object" || Array.isArray(event)) {
        // Only the core's own messages end a session; anything else is never taken for an exit.
        console.warn("terminal: an unknown message was ignored");
      } else if ("state" in event) {
        // The session-file watcher can report once more after the exit; an ended tab stays done.
        if (!this.#ended && !this.#lost) handlers.state?.(event);
      } else if ("chat" in event) {
        if (!this.#ended && !this.#lost) handlers.chat?.(event);
      } else if ("agy" in event) {
        if (!this.#ended && !this.#lost) handlers.agy?.(event);
      } else if ("lost" in event) {
        if (this.#ended || this.#lost) return;
        this.#lost = true;
        handlers.lost?.();
      } else if ("exitCode" in event) {
        this.#ended = true;
        this.#gone = true;
        handlers.exit(event.exitCode, event.ended ?? false);
      } else {
        console.warn("terminal: an unknown message was ignored");
      }
    });
    const { account, ...request } = spec;
    const spawned = invoke<Spawned>("pty_spawn", {
      request: { ...request, ...size },
      account,
      tab,
      events,
    });
    this.started = spawned.then((s) => s.id);
    // A failed start is reported through `started`; nothing was resumed.
    this.resume = spawned.then(
      (s) => s.resume,
      (): Resume => "new",
    );
    this.quoting = spawned.then(
      (s) => s.quoting,
      (): PathQuoting => "plain",
    );
    this.#tail = this.started.catch(() => {
      this.#ended = true;
      this.#gone = true;
    });
  }

  write(data: string): void {
    this.#then((id) => invoke("pty_write", { id, data }));
  }

  /** Once every call made so far has ended, well or not. */
  async written(): Promise<void> {
    await this.#tail;
  }

  resize(size: Size): void {
    this.#then((id) => invoke("pty_resize", { id, ...size }));
  }

  /** Reports output the terminal has drawn, so the core keeps sending. */
  drawn(bytes: number): void {
    this.#drawn += bytes;
    if (this.#ended || this.#drawn < ACK_BATCH_BYTES) return;
    const count = this.#drawn;
    this.#drawn = 0;
    // Not queued: a write stuck on a stalled program must not hold back the credit that unstalls it.
    this.started
      .then((id) => invoke("pty_ack", { id, bytes: count }))
      .catch((error: unknown) => {
        console.error("terminal ack failed:", error);
      });
  }

  /** Ends the program unless the core already reported its exit; the core waits for its whole tree. */
  kill(): void {
    if (this.#gone || this.#killed) return;
    this.#killed = true;
    this.#ended = true;
    // Not queued: a write stuck on a program that ignores its input must not keep the tab alive.
    this.started
      .then(
        (id) => invoke("pty_kill", { id }),
        () => undefined,
      )
      .catch((error: unknown) => {
        console.error("terminal kill failed:", error);
      });
  }

  #then(call: (id: number) => Promise<unknown>): void {
    if (this.#ended) return;
    this.#tail = this.#tail
      .then(async () => call(await this.started))
      .catch((error: unknown) => {
        console.error("terminal call failed:", error);
      });
  }
}

export interface Resizer {
  /** The size the program was started at, so the same size is not sent again. */
  started: (size: Size) => void;
  call: (size: Size) => void;
  cancel: () => void;
}

/** Sends the last size once resizing stops for `ms`, so the program redraws once at the settled size. */
export function settledResize(send: (size: Size) => void, ms: number): Resizer {
  let last: Size | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  return {
    started: (size) => {
      last = size;
    },
    call: (size) => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        timer = undefined;
        if (last?.cols === size.cols && last.rows === size.rows) return;
        last = size;
        send(size);
      }, ms);
    },
    cancel: () => {
      clearTimeout(timer);
      timer = undefined;
    },
  };
}
