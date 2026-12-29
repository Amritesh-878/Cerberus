import { emit as emitEvent } from "@tauri-apps/api/event";
import { afterEach, expect, test } from "vitest";

import type { PanelPrefs, PanelTab, Profiles } from "./accounts";
import {
  activeTitle,
  button,
  cleanup,
  click,
  emit,
  field,
  open,
  press,
  ptyCore,
  renderApp,
  SAVED,
  settle,
} from "./harness";
import { type Changes, type Skill, skillCommand } from "./panelData";
import { CARD_ORDER, fullOrder, movedCard, tabOfCard } from "./panelPrefs";
import type { SavedTree } from "./saved";

afterEach(cleanup);

const ALPHA = String.raw`C:\code\alpha`;
const NOTES = String.raw`C:\code\notes`;

const TREE: SavedTree = {
  projects: [
    { id: 1, name: "alpha", folder: ALPHA },
    { id: 2, name: "notes", folder: NOTES },
  ],
  tabs: [
    {
      id: 3,
      projectId: 1,
      parentId: null,
      title: "planner",
      program: "claude",
      cwd: ALPHA,
      account: 1,
    },
    {
      id: 4,
      projectId: 2,
      parentId: null,
      title: "notes shell",
      program: "powershell",
      cwd: NOTES,
      account: 0,
    },
  ],
  nextId: 5,
};

const REPO: Changes = {
  kind: "repo",
  name: "alpha",
  root: ALPHA,
  branch: "feature",
  commit: null,
  base: "origin/main",
  added: 736,
  removed: 2,
  gh: true,
  pulls: { kind: "github", repo: "example/alpha", label: "alpha" },
  vscode: true,
};

// In the core's use order: most used first, then by name.
const SKILLS: Skill[] = [
  { name: "verify", description: "Run the gate", scope: "project", uses: 9 },
  { name: "release", description: null, scope: "account", uses: 2 },
  { name: "notes", description: "Draft notes", scope: "account", uses: 0 },
];

function withPanel(panel: Partial<PanelPrefs>): Profiles {
  return {
    ...SAVED,
    panel: {
      open: false,
      width: null,
      collapsed: [],
      expanded: [],
      favourites: {},
      ...panel,
    },
  };
}

/** A core whose panel reads are recorded, answering per folder. */
function panelCore(start: Profiles) {
  const pty = ptyCore();
  const calls: { cmd: string; args: unknown }[] = [];
  const saved: PanelPrefs[] = [];
  let profiles = start;
  const record = (cmd: string, answer: (args: unknown) => unknown) => ({
    [cmd]: (args: unknown) => {
      calls.push({ cmd, args });
      return answer(args);
    },
  });
  return {
    pty,
    calls,
    saved,
    profiles: () => profiles,
    reads: () => calls.filter((c) => c.cmd.startsWith("panel_")),
    core: {
      ...pty.core,
      tree_load: () => ({ tree: TREE, notice: null }),
      set_panel: (args: unknown) => {
        const panel = field(args, "panel") as PanelPrefs;
        saved.push(panel);
        profiles = { ...profiles, panel, revision: profiles.revision + 1 };
        return profiles;
      },
      ...record("panel_changes", (args) =>
        field(args, "folder") === ALPHA ? REPO : { kind: "notRepo" },
      ),
      ...record("panel_prs", () => [
        {
          number: 21,
          title: "Add the export",
          state: "open",
          key: "example/alpha#21",
          updated: "u1",
        },
      ]),
      ...record("panel_connectors", (args) => ({
        servers:
          field(args, "account") === 1
            ? [{ name: "browser", kind: "stdio", scope: "user" }]
            : [],
        unreadable: [],
      })),
      ...record("panel_skills", () => SKILLS),
      ...record("panel_open_pr", () => null),
      ...record("panel_open_folder", () => null),
      ...record("panel_open_vscode", () => null),
    },
  };
}

function panel(root: HTMLElement): HTMLElement | null {
  return root.querySelector<HTMLElement>(".panel");
}

function card(root: HTMLElement, title: string): HTMLElement {
  const found = [...root.querySelectorAll<HTMLElement>(".card")].find(
    (c) => c.querySelector(".card-title")?.textContent === title,
  );
  if (!found) throw new Error(`no ${title} card`);
  return found;
}

/** The titles of the cards on screen, from the top. */
function shownCards(root: HTMLElement): (string | null | undefined)[] {
  // Context has no order of its own: it stands above the others.
  const place = (c: HTMLElement) => Number(c.style.order || -1);
  return [...root.querySelectorAll<HTMLElement>(".panel .card:not([hidden])")]
    .sort((a, b) => place(a) - place(b))
    .map((c) => c.querySelector(".card-title")?.textContent);
}

/** The panel's tabs, the open one in brackets; none when it has only one kind of card. */
function panelTabs(root: HTMLElement): string[] {
  return [...root.querySelectorAll("[data-panel-tab]")].map((tab) =>
    tab.getAttribute("aria-selected") === "true"
      ? `[${tab.textContent}]`
      : tab.textContent,
  );
}

test("the panel's two tabs keep Context on top of both, and the open one is there after a restart", async () => {
  const core = panelCore(withPanel({ open: true }));
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");
  expect(panelTabs(root)).toEqual(["[Project]", "Session"]);

  click(root, "Session");
  await settle();

  expect(shownCards(root)).toEqual([
    "Context",
    "Checklist",
    "Notes",
    "Outputs",
    "Background tasks",
  ]);
  expect(core.saved.at(-1)?.tab).toBe("session");

  await cleanup();
  const again = await renderApp(core.profiles, core.core);
  await open(again, "planner");
  expect(panelTabs(again)).toEqual(["Project", "[Session]"]);
});

test("a tab with cards of one kind only has no tabs in its panel, whichever was open", async () => {
  const core = panelCore(withPanel({ open: true, tab: "session" }));
  const root = await renderApp(core.profiles, core.core);
  await open(root, "notes shell");

  expect(panelTabs(root)).toEqual([]);
  expect(shownCards(root)).toEqual([
    "Environment",
    "Usage",
    "Changes",
    "Skills",
    "Connectors",
  ]);
});

/** happy-dom reports AltGr whenever Alt is held, which a real press of Alt doesn't. */
function altPress(key: string): void {
  const event = new KeyboardEvent("keydown", {
    key,
    code: `Digit${key}`,
    altKey: true,
    bubbles: true,
  });
  event.getModifierState = (name) => name === "Alt";
  window.dispatchEvent(event);
}

test("Alt+1 and Alt+2 switch the panel's tabs and open it when it is closed", async () => {
  const core = panelCore(withPanel({}));
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");

  altPress("2");
  await settle();
  expect(panelTabs(root)).toEqual(["Project", "[Session]"]);
  expect(core.saved.at(-1)).toMatchObject({ open: true, tab: "session" });

  altPress("1");
  await settle();
  expect(panelTabs(root)).toEqual(["[Project]", "Session"]);
  const saves = core.saved.length;
  altPress("1");
  await settle();
  expect(core.saved.length).toBe(saves);
});

test("a card dropped on the other tab's name moves there for good, and Reset brings it back", async () => {
  const core = panelCore(withPanel({ open: true }));
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");
  const name = button(root, "Session");
  name.getBoundingClientRect = () => new DOMRect(150, 0, 150, 30);
  const head = card(root, "Changes").querySelector<HTMLElement>(".card-head");
  const at = (type: string, x: number, y: number) =>
    head?.dispatchEvent(
      new PointerEvent(type, {
        bubbles: true,
        clientX: x,
        clientY: y,
        button: 0,
        buttons: 1,
      }),
    );

  at("pointerdown", 200, 300);
  at("pointermove", 200, 15);
  await settle();
  expect(name.classList.contains("drop-into")).toBe(true);
  expect(root.querySelector(".drop-before, .drop-after")).toBeNull();
  at("pointerup", 200, 15);
  await settle();

  expect(core.saved.at(-1)?.moved).toEqual(["changes"]);
  expect(panelTabs(root)).toEqual(["[Project]", "Session"]);
  expect(shownCards(root)).not.toContain("Changes");
  click(root, "Session");
  await settle();
  expect(shownCards(root)).toContain("Changes");

  click(root, "Reset card order");
  await settle();
  expect(core.saved.at(-1)?.moved).toEqual([]);
  expect(shownCards(root)).not.toContain("Changes");
});

test("Alt and the arrows move a card without a mouse, and its menu does the same", async () => {
  const core = panelCore(withPanel({ open: true }));
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");
  const title = () =>
    card(root, "Usage").querySelector<HTMLButtonElement>(".card-title");
  const key = async (name: string) => {
    title()?.dispatchEvent(
      new KeyboardEvent("keydown", { key: name, altKey: true, bubbles: true }),
    );
    await settle();
  };
  title()?.focus();

  await key("ArrowDown");
  expect(shownCards(root).slice(1, 4)).toEqual([
    "Environment",
    "Changes",
    "Usage",
  ]);
  await key("ArrowUp");
  await key("ArrowUp");
  await key("ArrowUp");
  expect(shownCards(root)[1]).toBe("Usage");
  expect(document.activeElement).toBe(title());

  // To the other tab, which opens with the keyboard still on the card.
  await key("ArrowRight");
  expect(panelTabs(root)).toEqual(["Project", "[Session]"]);
  expect(shownCards(root)).toContain("Usage");
  expect(document.activeElement).toBe(title());

  title()?.dispatchEvent(
    new MouseEvent("contextmenu", { bubbles: true, cancelable: true }),
  );
  await settle();
  click(root, "Move to ProjectAlt+Left");
  await settle();
  expect(panelTabs(root)).toEqual(["[Project]", "Session"]);
  expect(shownCards(root)).toContain("Usage");
  expect(core.saved.at(-1)?.moved).toEqual([]);
});

/** Right-clicks a card's title. */
async function cardMenu(root: HTMLElement, title: string): Promise<void> {
  card(root, title)
    .querySelector(".card-title")
    ?.dispatchEvent(
      new MouseEvent("contextmenu", { bubbles: true, cancelable: true }),
    );
  await settle();
}

test("under a card's open menu the shortcuts wait, so it is never hidden with its card", async () => {
  const core = panelCore(withPanel({ open: true }));
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");
  await cardMenu(root, "Usage");

  altPress("2");
  await settle();
  expect(panelTabs(root)).toEqual(["[Project]", "Session"]);
  expect(root.querySelector(".panel [role=menu]")).not.toBeNull();

  press("Escape");
  await settle();
  altPress("2");
  await settle();
  expect(panelTabs(root)).toEqual(["Project", "[Session]"]);
});

test("a card that Reset takes to the other tab leaves the keyboard on the open tab's name", async () => {
  const core = panelCore(
    withPanel({ open: true, tab: "session", moved: ["usage"] }),
  );
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");
  await cardMenu(root, "Usage");
  const menu = root.querySelector(".panel [role=menu]");
  if (!menu) throw new Error("no menu");

  click(menu, "Reset card order");
  await settle();

  expect(shownCards(root)).not.toContain("Usage");
  expect(document.activeElement).toBe(button(root, "Session"));
});

test("a closed panel reads nothing, and its button opens it and saves that", async () => {
  const core = panelCore(withPanel({}));
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");

  expect(panel(root)).toBeNull();
  expect(core.reads()).toEqual([]);

  click(root, "Right panel");
  await settle();

  expect(panel(root)).not.toBeNull();
  expect(core.saved.at(-1)?.open).toBe(true);
  expect(core.reads().map((c) => c.cmd)).toEqual(
    expect.arrayContaining([
      "panel_changes",
      "panel_prs",
      "panel_connectors",
      "panel_skills",
    ]),
  );
  expect(button(root, "Right panel").getAttribute("aria-pressed")).toBe("true");
});

test("Ctrl+Shift+B closes and opens the panel, and closing stops the reads", async () => {
  const core = panelCore(withPanel({ open: true }));
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");
  expect(panel(root)).not.toBeNull();

  press("B", { ctrlKey: true, shiftKey: true });
  await settle();
  const before = core.reads().length;
  await open(root, "notes shell");

  expect(panel(root)).toBeNull();
  expect(core.saved.at(-1)?.open).toBe(false);
  expect(core.reads()).toHaveLength(before);

  press("B", { ctrlKey: true, shiftKey: true });
  await settle();
  expect(panel(root)).not.toBeNull();
});

test("the cards show the shown tab and switch with it", async () => {
  const core = panelCore(withPanel({ open: true, expanded: ["connectors"] }));
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");

  const changes = card(root, "Changes").textContent;
  expect(changes).toContain("+736");
  expect(changes).toContain("−2");
  expect(changes).toContain("Add the export");
  expect(changes).toContain("alpha #21");
  expect(card(root, "Environment").textContent).toContain("work");
  expect(card(root, "Environment").textContent).toContain("feature");
  expect(card(root, "Connectors").textContent).toContain("1 configured");

  await open(root, "notes shell");

  expect(card(root, "Changes").textContent).toBe("ChangesNot a git repository");
  expect(card(root, "Environment").textContent).toContain("personal");
  expect(card(root, "Environment").textContent).not.toContain("feature");
  expect(card(root, "Connectors").textContent).toContain("None configured");
  const last = core.calls.filter((c) => c.cmd === "panel_connectors").at(-1);
  expect(field(last?.args, "folder")).toBe(NOTES);
  expect(field(last?.args, "account")).toBe(0);
  expect(field(last?.args, "tab")).toBe(4);
});

test("a Codex CLI tab's panel shows only Environment and Changes, with no account", async () => {
  const core = panelCore(withPanel({ open: true }));
  const tree: SavedTree = {
    ...TREE,
    tabs: [
      ...TREE.tabs,
      {
        id: 5,
        projectId: 1,
        parentId: null,
        title: "codex",
        program: "codex",
        cwd: ALPHA,
        account: null,
      },
    ],
    nextId: 6,
  };
  const root = await renderApp(core.profiles, {
    ...core.core,
    tree_load: () => ({ tree, notice: null }),
  });
  await open(root, "codex");

  const titles = [...root.querySelectorAll(".panel .card-title")].map(
    (t) => t.textContent,
  );
  expect(titles).toEqual(["Environment", "Changes"]);
  expect(card(root, "Environment").textContent).toContain("alpha");
  expect(card(root, "Environment").textContent).toContain("feature");
  expect(card(root, "Environment").textContent).not.toContain("No account");
  expect(card(root, "Changes").textContent).toContain("Add the export");
  const reads = core.reads().map((c) => c.cmd);
  expect(reads).not.toContain("panel_skills");
  expect(reads).not.toContain("panel_connectors");
});

test("a card folds from its title and the folded set is saved", async () => {
  const core = panelCore(withPanel({ open: true }));
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");

  card(root, "Skills").querySelector<HTMLButtonElement>(".card-title")?.click();
  await settle();

  expect(card(root, "Skills").querySelector(".card-body")).toBeNull();
  expect(core.saved.at(-1)?.collapsed).toEqual(["skills"]);
  expect(core.profiles().panel.collapsed).toEqual(["skills"]);
});

test("a click on a card's title folds it in a webview that retargets captured clicks", async () => {
  const core = panelCore(withPanel({ open: true }));
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");
  const head = card(root, "Skills").querySelector<HTMLElement>(".card-head");
  const title = head?.querySelector<HTMLButtonElement>(".card-title");
  if (!head || !title) throw new Error("no title");
  const captures: number[] = [];
  head.setPointerCapture = (pointer) => {
    captures.push(pointer);
  };
  head.hasPointerCapture = () => captures.length > 0;
  // WebView2 sends the release and click after a captured press to the capturing element.
  const target = () => (captures.length > 0 ? head : title);
  const pointer = { bubbles: true, clientY: 20, button: 0, buttons: 1 };

  title.dispatchEvent(new PointerEvent("pointerdown", pointer));
  target().dispatchEvent(new PointerEvent("pointerup", pointer));
  target().click();
  await settle();

  expect(captures).toEqual([]);
  expect(card(root, "Skills").classList.contains("folded")).toBe(true);
});

test("a saved folded card and width come back on start", async () => {
  const core = panelCore(
    withPanel({ open: true, width: 360, collapsed: ["skills"] }),
  );
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");

  expect(panel(root)?.style.getPropertyValue("--panel-width")).toBe("360px");
  expect(card(root, "Skills").querySelector(".card-body")).toBeNull();
  expect(card(root, "Changes").querySelector(".card-body")).not.toBeNull();
});

test("the panel edge resizes from the left and double-click resets", async () => {
  Object.defineProperty(window, "innerWidth", {
    value: 1280,
    configurable: true,
  });
  const core = panelCore(withPanel({ open: true, width: 300 }));
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");
  const edge = root.querySelector(".panel-edge");

  edge?.dispatchEvent(
    new KeyboardEvent("keydown", { key: "ArrowLeft", bubbles: true }),
  );
  await settle();
  expect(panel(root)?.style.getPropertyValue("--panel-width")).toBe("316px");

  edge?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
  await settle();

  expect(core.saved.map((p) => p.width)).toEqual([316, 300]);
});

test("Create PR opens a shell in the folder with the command typed, never sent", async () => {
  const core = panelCore(withPanel({ open: true }));
  const writes: string[] = [];
  const root = await renderApp(core.profiles, {
    ...core.core,
    pty_write: (args: unknown) => {
      writes.push(String(field(args, "data")));
    },
  });
  await open(root, "planner");

  click(card(root, "Changes"), "Create PR");
  await settle();
  // The command is typed once the shell has drawn its prompt.
  emit(
    core.pty.spawned,
    core.pty.spawned.length - 1,
    new TextEncoder().encode("PS> ").buffer,
  );
  await settle();
  await settle();

  expect(activeTitle(root)).toBe("Create PR");
  const spawn = core.pty.spawned.at(-1);
  expect(field(field(spawn, "request"), "cwd")).toBe(ALPHA);
  expect(field(field(spawn, "request"), "program")).toBe(
    String.raw`C:\ps\powershell.exe`,
  );
  expect(writes).toEqual([
    "gh pr create --fill --repo github.com/example/alpha",
  ]);
});

test("the PR row opens through the core, which holds the URL", async () => {
  const core = panelCore(withPanel({ open: true }));
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");

  click(card(root, "Changes"), "Open #21 on GitHub");
  await settle();

  const opened = core.calls.filter((c) => c.cmd === "panel_open_pr");
  expect(
    opened.map((c) => [field(c.args, "folder"), field(c.args, "number")]),
  ).toEqual([[ALPHA, 21]]);
});

function skillNames(root: HTMLElement): string[] {
  return [...card(root, "Skills").querySelectorAll(".skill-row .row-main")].map(
    (row) => row.textContent,
  );
}

function skillRow(root: HTMLElement, name: string): HTMLElement {
  const found = [
    ...card(root, "Skills").querySelectorAll<HTMLElement>(".skill-row"),
  ].find((row) => row.querySelector(".row-main")?.textContent === name);
  if (!found) throw new Error(`no ${name} skill`);
  return found;
}

function insertButton(row: HTMLElement): HTMLElement {
  const found = row.querySelector<HTMLElement>(".skill-main");
  if (!found) throw new Error("no insert button");
  return found;
}

function shiftClick(row: HTMLElement): void {
  insertButton(row).dispatchEvent(
    new MouseEvent("click", { bubbles: true, shiftKey: true }),
  );
}

/** A panel core whose terminal writes are recorded. */
function typingCore() {
  const core = panelCore(withPanel({ open: true }));
  const writes: string[] = [];
  return {
    core,
    writes,
    ipc: {
      ...core.core,
      pty_write: (args: unknown) => {
        writes.push(String(field(args, "data")));
      },
    },
  };
}

test("Connectors sits below Skills, folded until opened, and opening it is kept", async () => {
  const core = panelCore(withPanel({ open: true }));
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");

  expect(shownCards(root)).toEqual([
    "Context",
    "Environment",
    "Usage",
    "Changes",
    "Skills",
    "Connectors",
  ]);
  expect(card(root, "Connectors").querySelector(".card-body")).toBeNull();

  card(root, "Connectors")
    .querySelector<HTMLButtonElement>(".card-title")
    ?.click();
  await settle();

  expect(card(root, "Connectors").textContent).toContain(
    "MCP servers this chat loads",
  );
  expect(core.saved.at(-1)?.expanded).toEqual(["connectors"]);
  expect(core.saved.at(-1)?.collapsed).toEqual([]);

  await cleanup();
  const again = await renderApp(core.profiles, core.core);
  await open(again, "planner");
  expect(card(again, "Connectors").querySelector(".card-body")).not.toBeNull();
});

test("skills come in use order, and a star pins one to the top for that account", async () => {
  const core = panelCore(withPanel({ open: true }));
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");
  expect(skillNames(root)).toEqual(["verify", "release", "notes"]);

  click(skillRow(root, "notes"), "Favourite notes");
  await settle();

  expect(skillNames(root)).toEqual(["notes", "verify", "release"]);
  expect(core.saved.at(-1)?.favourites).toEqual({ "1": ["notes"] });

  await open(root, "notes shell");
  expect(skillNames(root)).toEqual(["verify", "release", "notes"]);

  await cleanup();
  const again = await renderApp(core.profiles, core.core);
  await open(again, "planner");
  expect(skillNames(again)).toEqual(["notes", "verify", "release"]);
  expect(
    button(skillRow(again, "notes"), "Favourite notes").getAttribute(
      "aria-pressed",
    ),
  ).toBe("true");
});

test("starred skills keep their use order above the rest", async () => {
  const core = panelCore(
    withPanel({ open: true, favourites: { "1": ["notes", "verify"] } }),
  );
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");

  expect(skillNames(root)).toEqual(["verify", "notes", "release"]);
});

test("shift-click or Shift+Enter types the skill into the chat without Enter, and a plain click types nothing", async () => {
  const { core, writes, ipc } = typingCore();
  const root = await renderApp(core.profiles, ipc);
  await open(root, "planner");

  insertButton(skillRow(root, "release")).click();
  click(skillRow(root, "release"), "Favourite release");
  shiftClick(skillRow(root, "verify"));
  insertButton(skillRow(root, "notes")).dispatchEvent(
    new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
  );
  insertButton(skillRow(root, "notes")).dispatchEvent(
    new KeyboardEvent("keydown", {
      key: "Enter",
      shiftKey: true,
      bubbles: true,
    }),
  );
  await settle();

  expect(writes).toEqual([
    "\x1b[200~/verify\x1b[201~",
    "\x1b[200~/notes\x1b[201~",
  ]);
  expect(skillRow(root, "verify").title).toContain(
    "Shift-click or Shift+Enter types /verify for you to send",
  );
  expect(skillRow(root, "verify").title).toContain("Used 9 times");
});

test("shift-click types nothing into a shell tab, and the tooltip says where it works", async () => {
  const { core, writes, ipc } = typingCore();
  const root = await renderApp(core.profiles, ipc);
  await open(root, "notes shell");

  shiftClick(skillRow(root, "verify"));
  await settle();

  expect(writes).toEqual([]);
  expect(skillRow(root, "verify").title).toContain(
    "Shift-click types /verify in Claude Code tabs",
  );
});

test("a skill name never types a control character, so never an Enter", () => {
  expect(skillCommand("verify")).toBe("/verify");
  expect(skillCommand("bad\rname\n\u001b[A\u009b")).toBe("/badname[A");
});

test("Open in VS Code asks the core for the folder, and hides without VS Code", async () => {
  const core = panelCore(withPanel({ open: true }));
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");

  click(card(root, "Changes"), "Open in VS Code");
  await settle();
  expect(
    core.calls
      .filter((c) => c.cmd === "panel_open_vscode")
      .map((c) => field(c.args, "folder")),
  ).toEqual([ALPHA]);

  await cleanup();
  const without = panelCore(withPanel({ open: true }));
  const again = await renderApp(without.profiles, {
    ...without.core,
    panel_changes: () => ({ ...REPO, vscode: false }),
  });
  await open(again, "planner");
  expect(card(again, "Changes").textContent).toContain("+736");
  expect(() => button(card(again, "Changes"), "Open in VS Code")).toThrow();
});

test("plugin and claude.ai skills are marked, and Connectors names Cerberus's own server and the claude.ai gap", async () => {
  const core = panelCore(withPanel({ open: true, expanded: ["connectors"] }));
  const root = await renderApp(core.profiles, {
    ...core.core,
    panel_skills: () => [
      {
        name: "tools:audit",
        description: "Check a page",
        scope: "plugin",
        uses: 3,
      },
      {
        name: "anthropic-skills:pdf",
        description: null,
        scope: "synced",
        uses: 1,
      },
      ...SKILLS.slice(0, 1),
    ],
    panel_connectors: () => ({
      servers: [
        { name: "cerberus", kind: "stdio", scope: "app" },
        { name: "tools:browser", kind: "stdio", scope: "plugin" },
      ],
      unreadable: [],
    }),
  });
  await open(root, "planner");

  const detail = (name: string) =>
    skillRow(root, name).querySelector(".row-detail")?.textContent;
  expect(detail("tools:audit")).toBe("pluginCheck a page");
  expect(detail("anthropic-skills:pdf")).toBe("claude.ai");
  expect(detail("verify")).toBe("Run the gate");
  const connectors = card(root, "Connectors").textContent;
  expect(connectors).toContain("cerberusstdio · Cerberus");
  expect(connectors).toContain("tools:browserstdio · plugin");
  expect(connectors).toContain("2 configured");
  expect(connectors).toContain("Connectors from claude.ai aren't listed");
});

test("a bridge report re-reads the shown tab's connectors, so cerberus comes and goes with its link", async () => {
  const core = panelCore(withPanel({ open: true, expanded: ["connectors"] }));
  let linked = false;
  const root = await renderApp(core.profiles, {
    ...core.core,
    panel_connectors: () => ({
      servers: linked
        ? [{ name: "cerberus", kind: "stdio", scope: "app" }]
        : [],
      unreadable: [],
    }),
  });
  await open(root, "planner");
  expect(card(root, "Connectors").textContent).not.toContain("cerberus");

  linked = true;
  await emitEvent("bridge", {
    pending: [],
    notes: [],
    senderGone: [],
    services: [],
  });
  await settle();
  expect(card(root, "Connectors").textContent).toContain("stdio · Cerberus");

  linked = false;
  await emitEvent("bridge", {
    pending: [],
    notes: [],
    senderGone: [],
    services: [],
  });
  await settle();
  expect(card(root, "Connectors").textContent).not.toContain("cerberus");
});

test("a dragged order keeps every card once, and a move lands in front of the card asked for", () => {
  expect(fullOrder(["usage", "context", "usage"]).slice(0, 3)).toEqual([
    "environment",
    "usage",
    "changes",
  ]);
  expect(fullOrder([])).toEqual(CARD_ORDER);
  expect(new Set(CARD_ORDER).size).toBe(9);
  const order = fullOrder([]);
  expect(movedCard(order, "skills", "usage").slice(0, 3)).toEqual([
    "environment",
    "skills",
    "usage",
  ]);
  expect(movedCard(order, "environment", undefined).at(-1)).toBe("environment");
});

test("an order from before the two tabs is kept in each, with the new cards on top of Session", () => {
  const order = fullOrder([
    "tasks",
    "changes",
    "context",
    "outputs",
    "usage",
    "environment",
    "skills",
    "connectors",
  ]);
  const inTab = (tab: PanelTab) =>
    order.filter((card) => tabOfCard(card, []) === tab);
  expect(inTab("project")).toEqual([
    "changes",
    "usage",
    "environment",
    "skills",
    "connectors",
  ]);
  expect(inTab("session")).toEqual(["checklist", "notes", "tasks", "outputs"]);
});

test("dragging a card's header moves it, saves the order, and Reset card order puts it back", async () => {
  const core = panelCore(withPanel({ open: true }));
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");
  // Stacked 100 px apart in the built-in order, as the panel lays them out.
  for (const section of root.querySelectorAll<HTMLElement>(
    ".panel-cards > .card",
  )) {
    const top = 100 * Number(section.style.order);
    section.getBoundingClientRect = () => new DOMRect(0, top, 300, 100);
  }
  const head = card(root, "Connectors").querySelector<HTMLElement>(
    ".card-head",
  );
  if (!head) throw new Error("no head");
  const at = (type: string, y: number) => {
    head.dispatchEvent(
      new PointerEvent(type, {
        bubbles: true,
        clientY: y,
        button: 0,
        buttons: 1,
      }),
    );
  };

  at("pointerdown", 450);
  at("pointermove", 140);
  await settle();
  expect(card(root, "Usage").classList.contains("drop-before")).toBe(true);
  at("pointerup", 140);
  card(root, "Connectors")
    .querySelector<HTMLButtonElement>(".card-title")
    ?.click();
  await settle();

  expect(core.saved.at(-1)?.order?.slice(0, 3)).toEqual([
    "environment",
    "connectors",
    "usage",
  ]);
  expect(card(root, "Connectors").style.order).toBe("1");
  // The click that ended the drag didn't open the folded card.
  expect(card(root, "Connectors").classList.contains("folded")).toBe(true);

  click(root, "Reset card order");
  await settle();
  expect(core.saved.at(-1)?.order).toEqual([]);
  expect(card(root, "Connectors").style.order).toBe("4");
  expect(root.querySelector(".panel-reset")).toBeNull();
});

test("a card drag released outside the window ends at the next move and moves nothing", async () => {
  const core = panelCore(withPanel({ open: true }));
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");
  for (const section of root.querySelectorAll<HTMLElement>(
    ".panel-cards > .card",
  )) {
    const top = 100 * Number(section.style.order);
    section.getBoundingClientRect = () => new DOMRect(0, top, 300, 100);
  }
  const head = card(root, "Usage").querySelector<HTMLElement>(".card-head");
  if (!head) throw new Error("no head");
  const at = (type: string, y: number, buttons: number) => {
    head.dispatchEvent(
      new PointerEvent(type, { bubbles: true, clientY: y, button: 0, buttons }),
    );
  };
  const saves = core.saved.length;

  at("pointerdown", 450, 1);
  at("pointermove", 140, 1);
  await settle();
  // Back in the window with the button already up: the release was missed.
  at("pointermove", 140, 0);
  at("pointerup", 140, 0);
  await settle();

  expect(root.querySelector(".card.drop-before, .card.dragging")).toBeNull();
  expect(core.saved.length).toBe(saves);
  expect(card(root, "Usage").style.order).toBe("1");
});

test("after a drag ends without a click on its title, the title's next Enter folds the card", async () => {
  const core = panelCore(withPanel({ open: true }));
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");
  for (const section of root.querySelectorAll<HTMLElement>(
    ".panel-cards > .card",
  )) {
    const top = 100 * Number(section.style.order);
    section.getBoundingClientRect = () => new DOMRect(0, top, 300, 100);
  }
  const head = card(root, "Usage").querySelector<HTMLElement>(".card-head");
  const title = head?.querySelector<HTMLButtonElement>(".card-title");
  if (!head || !title) throw new Error("no title");
  const at = (type: string, y: number, buttons: number) => {
    head.dispatchEvent(
      new PointerEvent(type, { bubbles: true, clientY: y, button: 0, buttons }),
    );
  };
  const folded = () => card(root, "Usage").classList.contains("folded");

  // Released outside the window: the drag ends at the next move, with no click.
  at("pointerdown", 450, 1);
  at("pointermove", 140, 1);
  at("pointermove", 140, 0);
  title.click();
  await settle();
  expect(folded()).toBe(true);

  // Dropped with the pointer off the title: no click lands on it either.
  at("pointerdown", 450, 1);
  at("pointermove", 140, 1);
  at("pointerup", 140, 0);
  await new Promise((done) => setTimeout(done, 0));
  title.click();
  await settle();
  expect(folded()).toBe(false);
});

test("a card dragged while other cards leave the panel still lands where it was dropped", async () => {
  const core = panelCore(withPanel({ open: true }));
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");
  for (const section of root.querySelectorAll<HTMLElement>(
    ".panel-cards > .card",
  )) {
    const top = 100 * Number(section.style.order);
    section.getBoundingClientRect = () => new DOMRect(0, top, 300, 100);
  }
  const head = card(root, "Usage").querySelector<HTMLElement>(".card-head");
  if (!head) throw new Error("no head");
  const at = (type: string, y: number, buttons: number) => {
    window.dispatchEvent(
      new PointerEvent(type, { clientY: y, button: 0, buttons }),
    );
  };
  head.dispatchEvent(
    new PointerEvent("pointerdown", {
      bubbles: true,
      clientY: 450,
      button: 0,
      buttons: 1,
    }),
  );
  at("pointermove", 40, 1);
  await settle();

  // A shell tab has no chat, so its cards leave while Usage is still held.
  await open(root, "notes shell");
  at("pointerup", 40, 0);
  await settle();

  expect(core.saved.at(-1)?.order?.slice(0, 2)).toEqual([
    "usage",
    "environment",
  ]);
});

test("a card's drag selects nothing, keeps the grabbing hand, and marks the end of the list", async () => {
  const core = panelCore(withPanel({ open: true }));
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");
  for (const section of root.querySelectorAll<HTMLElement>(
    ".panel-cards > .card",
  )) {
    const top = 100 * Number(section.style.order);
    section.getBoundingClientRect = () => new DOMRect(0, top, 300, 100);
  }
  const head = card(root, "Usage").querySelector<HTMLElement>(".card-head");
  if (!head) throw new Error("no head");
  const at = (type: string, y: number, buttons: number) => {
    head.dispatchEvent(
      new PointerEvent(type, { bubbles: true, clientY: y, button: 0, buttons }),
    );
  };
  const page = document.documentElement;

  at("pointerdown", 450, 1);
  expect(page.className).toBe("pressed");
  at("pointermove", 600, 1);
  expect(page.className).toBe("pressed grabbing");
  at("pointermove", 790, 1);
  await settle();
  expect(page.className).toBe("pressed grabbing");
  expect(card(root, "Connectors").classList.contains("drop-after")).toBe(true);
  at("pointerup", 790, 0);
  await settle();

  expect(page.className).toBe("");
  expect(root.querySelector(".drop-before, .drop-after")).toBeNull();
  // The end of what is shown; the other tab's cards have their own order.
  const project = core.saved
    .at(-1)
    ?.order?.filter((c) => tabOfCard(c, []) === "project");
  expect(project?.at(-1)).toBe("usage");
});

test("folding Skills keeps the starred ones in view, with a count for the rest, and is saved", async () => {
  const core = panelCore(
    withPanel({ open: true, favourites: { "1": ["notes"] } }),
  );
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");
  expect(skillNames(root)).toEqual(["notes", "verify", "release"]);
  expect(button(root, "2 more").getAttribute("aria-expanded")).toBe("true");

  click(root, "2 more");
  await settle();
  expect(skillNames(root)).toEqual(["notes"]);
  expect(button(root, "2 more").getAttribute("aria-expanded")).toBe("false");
  expect(core.saved.at(-1)?.collapsed).toEqual(["skills"]);

  // The card's own title is the same fold.
  card(root, "Skills").querySelector<HTMLButtonElement>(".card-title")?.click();
  await settle();
  expect(skillNames(root)).toEqual(["notes", "verify", "release"]);
  expect(core.saved.at(-1)?.collapsed).toEqual([]);
});

test("the keyboard stays on a star as its skill moves, and goes to the count when the skill is folded away", async () => {
  const core = panelCore(withPanel({ open: true }));
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");
  const star = (name: string) => button(root, `Favourite ${name}`);

  for (const name of ["verify", "notes"]) {
    star(name).focus();
    star(name).click();
    await settle();
    expect(document.activeElement).toBe(star(name));
  }
  click(root, "1 more");
  await settle();
  star("notes").focus();
  star("notes").click();
  await settle();

  expect(skillNames(root)).toEqual(["verify"]);
  expect(document.activeElement).toBe(button(root, "2 more"));

  // The last star leaves the folded card with only its title.
  star("verify").focus();
  star("verify").click();
  await settle();
  expect(document.activeElement).toBe(
    card(root, "Skills").querySelector(".card-title"),
  );
});

test("a star whose save fails goes back with the keyboard still on it", async () => {
  const core = panelCore(withPanel({ open: true }));
  const root = await renderApp(core.profiles, {
    ...core.core,
    set_panel: () => Promise.reject(new Error("disk full")),
  });
  await open(root, "planner");
  const star = () => button(root, "Favourite notes");

  star().focus();
  star().click();
  expect(skillNames(root)).toEqual(["notes", "verify", "release"]);
  expect(document.activeElement).toBe(star());
  await settle();

  expect(skillNames(root)).toEqual(["verify", "release", "notes"]);
  expect(document.activeElement).toBe(star());
});

/** The skills whose icon says a click would type them. */
function typing(root: HTMLElement): (string | undefined)[] {
  return [...root.querySelectorAll(".skill-main.types")].map(
    (row) => row.querySelector(".row-main")?.textContent,
  );
}

function shift(type: "keydown" | "keyup"): void {
  window.dispatchEvent(
    new KeyboardEvent(type, { key: "Shift", shiftKey: type === "keydown" }),
  );
}

test("holding Shift over a skill or with the focus on it shows a click would type, until released or the window blurs", async () => {
  const { core, ipc } = typingCore();
  const root = await renderApp(core.profiles, ipc);
  await open(root, "planner");
  const verify = insertButton(skillRow(root, "verify"));
  const icon = () => verify.querySelector("svg path")?.getAttribute("d");
  const plain = icon();

  shift("keydown");
  expect(typing(root)).toEqual([]);
  verify.dispatchEvent(new PointerEvent("pointerenter"));
  expect(typing(root)).toEqual(["verify"]);
  expect(icon()).not.toBe(plain);
  shift("keyup");
  expect(typing(root)).toEqual([]);
  expect(icon()).toBe(plain);

  shift("keydown");
  expect(typing(root)).toEqual(["verify"]);
  window.dispatchEvent(new Event("blur"));
  expect(typing(root)).toEqual([]);

  verify.dispatchEvent(new PointerEvent("pointerleave"));
  insertButton(skillRow(root, "notes")).focus();
  shift("keydown");
  expect(typing(root)).toEqual(["notes"]);
  shift("keyup");
});

test("Shift changes no skill's icon in a shell tab, where a click types nothing", async () => {
  const { core, ipc } = typingCore();
  const root = await renderApp(core.profiles, ipc);
  await open(root, "notes shell");

  insertButton(skillRow(root, "verify")).focus();
  shift("keydown");

  expect(typing(root)).toEqual([]);
  shift("keyup");
});

test("a repo's row says its full name in its tooltip", async () => {
  const core = panelCore(withPanel({ open: true }));
  const root = await renderApp(core.profiles, core.core);
  await open(root, "planner");

  expect(root.querySelector(".repo-row")?.getAttribute("title")).toBe(
    "alpha\nAgainst origin/main, uncommitted work included",
  );
});
