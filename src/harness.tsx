import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { render } from "solid-js/web";

import type { Profiles } from "./accounts";
import { App } from "./App";
import { ARM_MS } from "./arming";
import type { ProgramChoice } from "./pty";

let dispose: (() => void) | undefined;

/** Call from `afterEach`, so each test starts with no app and no IPC mock. */
export async function cleanup(): Promise<void> {
  dispose?.();
  document.body.innerHTML = "";
  // Event listeners unregister a tick after disposal and need the mocks still in place.
  await settled();
  clearMocks();
}

export const CHOICES: ProgramChoice[] = [
  {
    id: "claude",
    label: "Claude Code",
    program: String.raw`C:\bin\claude.exe`,
    args: [],
    imagePasteKey: "\x1bv",
    isShell: false,
    installCommand: "irm https://claude.ai/install.ps1 | iex",
    installShell: "powershell",
    searched: null,
  },
  {
    id: "powershell",
    label: "PowerShell",
    program: String.raw`C:\ps\powershell.exe`,
    args: ["-NoLogo"],
    imagePasteKey: null,
    isShell: true,
    installCommand: null,
    installShell: null,
    searched: null,
  },
];

export const EMPTY: Profiles = {
  checkUpdates: false,
  accounts: [],
  defaultAccount: null,
  shell: null,
  newTabProgram: null,
  startFolder: null,
  sidebarWidth: null,
  splitShare: null,
  sidebarCollapsed: false,
  panel: {
    open: false,
    width: null,
    collapsed: [],
    expanded: [],
    favourites: {},
  },
  alerts: true,
  suggestions: true,
  messages: true,
  live: true,
  warnAt: 85,
  retired: [],
  setup: "install",
  revision: 0,
};

export const SAVED: Profiles = {
  checkUpdates: false,
  accounts: [
    { id: 0, name: "personal", configDir: String.raw`C:\h\.claude` },
    { id: 1, name: "work", configDir: String.raw`C:\h\.claude-work` },
  ],
  defaultAccount: 1,
  shell: null,
  newTabProgram: null,
  startFolder: null,
  sidebarWidth: null,
  splitShare: null,
  sidebarCollapsed: false,
  panel: {
    open: false,
    width: null,
    collapsed: [],
    expanded: [],
    favourites: {},
  },
  alerts: true,
  suggestions: true,
  messages: true,
  live: true,
  warnAt: 85,
  retired: [],
  setup: null,
  revision: 0,
};

// Taken before a test fakes the clock, so waiting for the page still works under one.
const tick = setTimeout;

export async function settled(): Promise<void> {
  await new Promise((resolve) => tick(resolve, 0));
}

export async function renderApp(
  profiles: () => Profiles,
  core: Record<string, (args: unknown) => unknown> = {},
): Promise<HTMLElement> {
  mockIPC(
    (cmd, args) => {
      if (cmd in core) return core[cmd]?.(args);
      switch (cmd) {
        case "list_programs":
          return CHOICES;
        case "load_profiles":
          return profiles();
        case "detect_accounts":
          return [];
        case "account_logins":
          return [];
        case "wrapper_failure":
          return null;
        case "tab_has_chat":
          return true;
        case "tabs_work":
          return [];
        case "close_check":
          return { check: 1, work: [] };
        case "close_kept":
          return 0;
        case "services_view":
          return { folded: false, services: [] };
        case "live_view":
          return {
            tabs: [],
            meters: [],
            pool: { fiveHour: [], sevenDay: [] },
            warnings: [],
            agy: { fiveHour: [], sevenDay: [] },
            agyWarning: null,
          };
        case "update_on_start":
          return { kind: "nothing" };
        case "live_offers":
          return [];
        case "panel_written":
          return [];
        case "account_status":
          return { state: "loggedIn", summary: "user@example.com · Pro" };
        case "plugin:window|is_focused":
          return true;
        case "set_setup_step": {
          const now = profiles();
          return {
            ...now,
            // The app sends only the steps it knows, so the mock passes the value back as is.
            setup: field(args, "step") as Profiles["setup"],
            revision: now.revision + 1,
          };
        }
        case "tree_load":
          return {
            tree: { projects: [], tabs: [], nextId: 1 },
            notice: null,
          };
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
  mockWindows("main");
  const root = document.createElement("div");
  document.body.append(root);
  dispose = render(() => <App />, root);
  await settled();
  await settled();
  return root;
}

export function button(root: ParentNode, text: string): HTMLButtonElement {
  const found = [...root.querySelectorAll("button")].find(
    (b) =>
      b.textContent.trim() === text || b.getAttribute("aria-label") === text,
  );
  if (!found) throw new Error(`no ${text} button`);
  return found;
}

export function click(root: ParentNode, text: string): void {
  button(root, text).click();
}

/** Opens Settings from the gear at the foot of the sidebar. */
export function openSettings(root: HTMLElement): void {
  click(root, "Settings menu");
  const item = [...root.querySelectorAll<HTMLElement>("[role=menuitem]")].find(
    (i) => i.textContent.startsWith("Settings"),
  );
  if (!item) throw new Error("no Settings item");
  item.click();
}

/** A press from `from` released on `to`, as a mouse makes it: the click lands on what both share. */
export function pressAndRelease(from: Element, to: Element): void {
  from.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
  to.dispatchEvent(new PointerEvent("pointerup", { bubbles: true }));
  to.dispatchEvent(new MouseEvent("click", { bubbles: true }));
}

/** Until the popup on screen takes clicks. */
export async function armed(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, ARM_MS + 50));
}

export async function settle(): Promise<void> {
  await settled();
  await settled();
}

// A core whose sessions get ids 1, 2, 3 in order and whose spawns and kills are recorded.
export function ptyCore() {
  const spawned: unknown[] = [];
  const killed: unknown[] = [];
  return {
    spawned,
    killed,
    core: {
      "plugin:dialog|open": () => String.raw`C:\code\alpha`,
      pty_spawn: (args: unknown) => {
        spawned.push(args);
        const program = String(field(field(args, "request"), "program"));
        // As the core reads it from the program's file name.
        const quoting = program.endsWith("powershell.exe")
          ? "powershell"
          : "plain";
        return { id: spawned.length, resume: "new", quoting };
      },
      pty_kill: (args: unknown) => {
        killed.push(field(args, "id"));
      },
    },
  };
}

export function sidebarTitles(root: HTMLElement): string[] {
  return [...root.querySelectorAll(".tab-row")].map((row) => {
    const indent = row.classList.contains("sub") ? "  " : "";
    return indent + (row.querySelector(".tab-title")?.textContent ?? "");
  });
}

export function activeTitle(root: HTMLElement): string | undefined {
  return (
    root.querySelector(".tab-row.active .tab-title")?.textContent ?? undefined
  );
}

export function press(key: string, mods: KeyboardEventInit = {}): void {
  window.dispatchEvent(
    new KeyboardEvent("keydown", { key, bubbles: true, ...mods }),
  );
}

export function field(args: unknown, key: string): unknown {
  if (typeof args !== "object" || args === null) return undefined;
  return Object.entries(args).find(([k]) => k === key)?.[1];
}

export function row(root: HTMLElement, title: string): HTMLElement {
  const found = [...root.querySelectorAll<HTMLElement>(".tab-row")].find(
    (r) => r.querySelector(".tab-title")?.textContent === title,
  );
  if (!found) throw new Error(`no ${title} row`);
  return found;
}

export async function open(root: HTMLElement, title: string): Promise<void> {
  row(root, title).querySelector<HTMLButtonElement>(".tab-select")?.click();
  await settle();
}

// The mocked core delivers channel messages through the callback the channel registered.
interface MockInternals {
  runCallback: (id: number, data: unknown) => void;
}

const sentCount = new Map<number, number>();

/** Sends `messages` on the channel the `nth` spawn was given, as the core would. */
export function emit(
  spawned: unknown[],
  nth: number,
  ...messages: unknown[]
): void {
  sendOn(spawned[nth], "events", ...messages);
}

/** Sends `messages` on the channel a call passed as its `key` argument, as the core would. */
export function sendOn(
  args: unknown,
  key: string,
  ...messages: unknown[]
): void {
  const channel = field(args, key) as { id: number };
  const internals = (
    window as unknown as { __TAURI_INTERNALS__: MockInternals }
  ).__TAURI_INTERNALS__;
  const sent = (sentCount.get(channel.id) ?? 0) + messages.length;
  messages.forEach((message, i) => {
    internals.runCallback(channel.id, {
      index: sent - messages.length + i,
      message,
    });
  });
  sentCount.set(channel.id, sent);
}
