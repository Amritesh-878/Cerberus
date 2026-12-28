import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { createUpdates } from "./updateState";
import {
  button,
  cleanup,
  click,
  field,
  open,
  ptyCore,
  renderApp,
  SAVED,
  sendOn,
  settle,
  openSettings,
} from "./harness";

vi.mock("./ownNotes", () => ({
  OWN_NOTES: "## Mine\n* what 1.1.2 brought <img src=x>",
}));

let now = 0;

beforeEach(() => {
  now = 10_000;
  vi.spyOn(performance, "now").mockImplementation(() => now);
});

afterEach(async () => {
  await cleanup();
  vi.restoreAllMocks();
});

const ABOUT = { version: "1.1.2", packageManaged: false };
const NOTHING = { tabs: [], services: [], work: [] };
const ONE_TAB = { tabs: [4], services: [], work: [] };

type Answer = (args: unknown) => unknown;

/** The core's errors reach the webview as their message string. */
function refuse(reason: string): Promise<never> {
  // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- the core rejects with a string, not an Error
  return Promise.reject(reason);
}

const OWN = "What's new in this version";

const never = () => new Promise(() => undefined);

const TREE = {
  tree: {
    projects: [{ id: 1, name: "alpha", path: "C:\\code\\alpha" }],
    tabs: [
      {
        id: 2,
        projectId: 1,
        parentId: null,
        title: "shell",
        program: "powershell",
        cwd: "C:\\code\\alpha",
        account: 0,
      },
    ],
    nextId: 3,
  },
  ended: [],
  notice: null,
};

/** The app on its Settings page over a fake updater, with every update call recorded. */
async function accounts(
  answers: Record<string, Answer> = {},
): Promise<{ root: HTMLElement; calls: string[] }> {
  const calls: string[] = [];
  const updater: Record<string, Answer> = {
    update_about: () => ABOUT,
    update_check: () => AVAILABLE,
    update_running: () => NOTHING,
    update_install: never,
    ...answers,
  };
  const core = Object.fromEntries(
    Object.entries(updater).map(([cmd, answer]): [string, Answer] => [
      cmd,
      (args) => {
        calls.push(cmd);
        return answer(args);
      },
    ]),
  );
  const root = await renderApp(() => SAVED, {
    ...ptyCore().core,
    tree_load: () => TREE,
    ...core,
  });
  openSettings(root);
  await settle();
  return { root, calls };
}

function section(root: HTMLElement): HTMLElement {
  const found = root.querySelector<HTMLElement>(".update-setting");
  if (!found) throw new Error("no update section");
  return found;
}

const status = (root: HTMLElement) =>
  section(root).querySelector("[role=status]")?.textContent;

/** Checks, then opens the second step, and waits until it takes clicks. */
async function toStepTwo(root: HTMLElement): Promise<void> {
  click(root, "Check for updates");
  await settle();
  click(root, "Update to 1.1.3…");
  await settle();
  now += 1_000;
}

const AVAILABLE = {
  kind: "available",
  version: "1.1.3",
  notes: "## New\n* **Tabs** `resume`, see https://github.com/a/b/pull/1",
};

test("opening Settings shows the version, and nothing asks GitHub until the button is pressed", async () => {
  const { root, calls } = await accounts({
    update_check: () => ({ kind: "upToDate" }),
  });

  expect(section(root).textContent).toContain("Cerberus 1.1.2");
  expect(calls).toEqual(["update_about"]);

  click(root, "Check for updates");
  await settle();

  expect(calls).toEqual(["update_about", "update_check"]);
  expect(status(root)).toBe("Cerberus is up to date");
  expect(button(root, "Check for updates").disabled).toBe(false);
});

test("checking says so until GitHub answers", async () => {
  let answer: (checked: unknown) => void = () => undefined;
  const { root } = await accounts({
    update_check: () =>
      new Promise((resolve) => {
        answer = resolve;
      }),
  });

  click(root, "Check for updates");
  await settle();

  expect(status(root)).toBe("Checking…");
  expect(() => button(root, "Check for updates")).toThrow();

  answer({ kind: "upToDate" });
  await settle();

  expect(status(root)).toBe("Cerberus is up to date");
});

test("the notes are drawn as elements, and a link opens through the core", async () => {
  const opened: unknown[] = [];
  const { root } = await accounts({
    update_open_link: (args) => {
      opened.push(field(args, "url"));
      return null;
    },
  });
  click(root, "Check for updates");
  await settle();

  const notes = section(root).querySelector(".update-notes");
  expect(notes?.querySelector("h4")?.textContent).toBe("New");
  expect(notes?.querySelector("li strong")?.textContent).toBe("Tabs");
  expect(notes?.querySelector("li code")?.textContent).toBe("resume");
  const link = notes?.querySelector("a");
  expect(link?.textContent).toBe("https://github.com/a/b/pull/1");
  // Without an address of its own, no click or menu can take the window there.
  expect(link?.hasAttribute("href")).toBe(false);

  link?.click();
  await settle();

  expect(opened).toEqual(["https://github.com/a/b/pull/1"]);
});

test("HTML in the notes stays text", async () => {
  const { root } = await accounts({
    update_check: () => ({ ...AVAILABLE, notes: "* <img src=x onerror=y>" }),
  });
  click(root, "Check for updates");
  await settle();

  expect(section(root).querySelector("img")).toBeNull();
  expect(section(root).querySelector("li")?.textContent).toBe(
    "<img src=x onerror=y>",
  );
});

test("the two steps have their own names, and the second takes the keyboard and says what ends", async () => {
  const { root, calls } = await accounts({
    update_running: () => ({
      tabs: [4],
      services: [
        { id: 0, name: "api" },
        { id: 1, name: "tunnel" },
      ],
      work: [
        {
          tab: 4,
          chat: null,
          tasks: 2,
          command: false,
          unchecked: false,
          unseen: false,
          marks: ["task a", "task b"],
          line: null,
        },
      ],
    }),
  });
  click(root, "Check for updates");
  await settle();
  expect(section(root).textContent).toContain("1.1.3 is available");

  click(root, "Update to 1.1.3…");
  await settle();

  const confirm = section(root).querySelector(".update-confirm");
  expect(confirm?.textContent).toContain("Step 2 of 2: Cerberus will restart.");
  expect(confirm?.textContent).toContain(
    "Your tabs come back and resume their chats.",
  );
  expect(confirm?.textContent).toContain("Text you haven't sent is lost");
  expect(confirm?.textContent).toContain(
    "Still running, and ends: 2 background tasks.",
  );
  expect(confirm?.textContent).toContain("Services that stop: api, tunnel.");
  expect(() => button(root, "Update to 1.1.3…")).toThrow();
  expect(document.activeElement).toBe(button(root, "Restart and update now"));
  expect(calls).not.toContain("update_install");

  click(root, "Cancel");
  await settle();

  expect(button(root, "Update to 1.1.3…")).toBeTruthy();
  expect(calls).not.toContain("update_install");
});

test("with nothing running, the second step names no tabs or services", async () => {
  const { root } = await accounts();
  await toStepTwo(root);

  const confirm = section(root).querySelector(".update-confirm")?.textContent;
  expect(confirm).toContain("Cerberus will restart.");
  expect(confirm).not.toContain("tabs");
  expect(confirm).not.toContain("Services");
});

test("a double-click or a held Enter on the first step doesn't go through the second", async () => {
  const { root, calls } = await accounts({ update_running: () => ONE_TAB });
  click(root, "Check for updates");
  await settle();
  click(root, "Update to 1.1.3…");
  await settle();

  const second = new MouseEvent("mousedown", {
    detail: 2,
    bubbles: true,
    cancelable: true,
  });
  section(root).querySelector(".update-notes")?.dispatchEvent(second);
  // A press moves the focus unless it is cancelled.
  expect(second.defaultPrevented).toBe(true);

  now += 300;
  click(root, "Restart and update now");
  await settle();
  expect(calls).not.toContain("update_install");

  const held = new KeyboardEvent("keydown", {
    key: "Enter",
    repeat: true,
    bubbles: true,
    cancelable: true,
  });
  button(root, "Restart and update now").dispatchEvent(held);
  expect(held.defaultPrevented).toBe(true);

  now += 700;
  click(root, "Restart and update now");
  await settle();
  expect(calls).toContain("update_install");
});

test("the restart is agreed for what was running when it was asked", async () => {
  let sent: unknown;
  const { root } = await accounts({
    update_running: () => ONE_TAB,
    update_install: (args) => {
      sent = args;
      return never();
    },
  });
  await toStepTwo(root);
  click(root, "Restart and update now");
  await settle();

  expect(field(sent, "agreed")).toEqual(ONE_TAB);
  expect(status(root)).toBe("Downloading…");

  sendOn(sent, "progress", "Downloading: 4.2 of 9.8 MB");
  await settle();
  expect(status(root)).toBe("Downloading: 4.2 of 9.8 MB");
});

test("leaving Settings keeps the progress in the top bar, and coming back shows it", async () => {
  let sent: unknown;
  const { root } = await accounts({
    update_install: (args) => {
      sent = args;
      return never();
    },
  });
  await toStepTwo(root);
  click(root, "Restart and update now");
  await settle();

  click(root, "Done");
  await open(root, "shell");
  sendOn(sent, "progress", "Downloading: 4.2 of 9.8 MB");
  await settle();

  expect(root.querySelector(".update-setting")).toBeNull();
  expect(root.querySelector(".bar .update-note")?.textContent).toBe(
    "Downloading: 4.2 of 9.8 MB",
  );

  root.querySelector<HTMLButtonElement>(".bar .update-note")?.click();
  await settle();

  expect(status(root)).toBe("Downloading: 4.2 of 9.8 MB");
  expect(() => button(root, "Check for updates")).toThrow();
});

test("something started during the download is asked about before the restart", async () => {
  const sent: unknown[] = [];
  let answer: (running: unknown) => void = () => undefined;
  const { root } = await accounts({
    update_install: (args) => {
      sent.push(field(args, "agreed"));
      return sent.length === 1
        ? new Promise((resolve) => {
            answer = resolve;
          })
        : never();
    },
  });
  await toStepTwo(root);
  click(root, "Restart and update now");
  await settle();
  click(root, "Done");
  await open(root, "shell");
  const typing = document.createElement("textarea");
  root.append(typing);
  typing.focus();

  answer(ONE_TAB);
  await settle();

  expect(document.activeElement).toBe(typing);
  const note = root.querySelector<HTMLButtonElement>(".bar .update-note");
  expect(note?.textContent).toBe("Restart to update…");
  const card = root.querySelector<HTMLElement>(".update-card");
  expect(card?.textContent).toContain("Cerberus 1.1.3 is ready");

  if (card) click(card, "Review");
  await settle();

  expect(root.querySelector(".update-card")).toBeNull();
  expect(section(root).textContent).toContain("1.1.3 is downloaded.");
  expect(section(root).textContent).toContain("Text you haven't sent is lost");
  expect(document.activeElement).toBe(button(root, "Restart and update now"));

  now += 1_000;
  click(root, "Restart and update now");
  await settle();

  expect(sent).toEqual([NOTHING, ONE_TAB]);
});

test("a second step that comes back by itself leaves a field being typed in alone", async () => {
  let answer: (running: unknown) => void = () => undefined;
  const { root } = await accounts({
    update_install: () =>
      new Promise((resolve) => {
        answer = resolve;
      }),
  });
  await toStepTwo(root);
  click(root, "Restart and update now");
  await settle();
  const picker = root.querySelector<HTMLElement>(".defaults select");
  picker?.focus();

  answer(ONE_TAB);
  await settle();

  expect(section(root).querySelector(".update-confirm")).not.toBeNull();
  expect(root.querySelector(".update-card")).toBeNull();
  expect(document.activeElement).toBe(picker);
});

test("a failed check gives its reason and the button to try again", async () => {
  const { root } = await accounts({
    update_check: () => refuse("GitHub didn't answer within 30 seconds"),
  });

  click(root, "Check for updates");
  await settle();

  expect(section(root).querySelector(".error")?.textContent).toBe(
    "Couldn't check for updates: GitHub didn't answer within 30 seconds.",
  );
  expect(button(root, "Check for updates").disabled).toBe(false);
});

test("a download that fails while another tab shows says so, and can be tried again", async () => {
  let fail: (reason: string) => void = () => undefined;
  const { root } = await accounts({
    update_install: () =>
      new Promise((_, reject) => {
        fail = reject;
      }),
  });
  await toStepTwo(root);
  click(root, "Restart and update now");
  await settle();
  click(root, "Done");
  await open(root, "shell");

  fail("the download stopped: nothing arrived for 60 seconds");
  await settle();

  const note = root.querySelector<HTMLButtonElement>(".bar .update-note");
  expect(note?.textContent).toBe("Update failed");
  const card = root.querySelector<HTMLElement>(".update-card");
  expect(card?.textContent).toContain(
    "Couldn't update: the download stopped: nothing arrived for 60 seconds.",
  );
  // Later puts the card away, and the top bar still says it.
  if (card) click(card, "Later");
  await settle();
  expect(root.querySelector(".update-card")).toBeNull();
  note?.click();
  await settle();

  expect(root.querySelector(".bar .update-note")).toBeNull();
  expect(section(root).querySelector(".error")?.textContent).toBe(
    "Couldn't update: the download stopped: nothing arrived for 60 seconds.",
  );

  click(root, "Check for updates");
  await settle();
  expect(button(root, "Update to 1.1.3…")).toBeTruthy();
});

test("a package manager's install says to update there and offers no button", async () => {
  const { root, calls } = await accounts({
    update_about: () => ({ version: "1.1.2", packageManaged: true }),
  });

  expect(section(root).textContent).toContain(
    "Installed by your package manager. Update it there.",
  );
  expect(
    [...section(root).querySelectorAll("button")].map((b) => b.textContent),
  ).toEqual([OWN]);
  expect(calls).toEqual(["update_about"]);
  expect(section(root).querySelector("input")).toBeNull();
});

test("Review keeps the news while Settings can't open, as during setup", async () => {
  mockIPC((cmd) => {
    if (cmd === "update_running") return NOTHING;
    return cmd === "update_install" ? refuse("no network") : null;
  });
  let open = false;
  const updates = createUpdates({
    shown: () => open,
    show: () => undefined,
    clear: () => true,
    changed: () => undefined,
  });
  updates.install({
    kind: "confirming",
    found: { kind: "available", version: "1.1.3", notes: "" },
    running: NOTHING,
    downloaded: false,
    clicked: true,
  });
  await settle();

  updates.review();
  expect(updates.card()?.title).toBe("Update failed");
  expect(updates.note()).toBe("Update failed");

  open = true;
  updates.review();
  expect(updates.card()).toBeUndefined();
  clearMocks();
});

const corner = (root: HTMLElement) =>
  root.querySelector<HTMLElement>(".update-card");

/** The app as it starts, with the core's answers to its one question and every update call recorded. */
async function starting(
  answers: unknown[],
  core: Record<string, Answer> = {},
  profiles = SAVED,
): Promise<{ root: HTMLElement; calls: string[]; saved: unknown[] }> {
  const calls: string[] = [];
  const saved: unknown[] = [];
  const root = await renderApp(() => profiles, {
    ...ptyCore().core,
    tree_load: () => TREE,
    update_about: () => ABOUT,
    update_check: () => {
      calls.push("update_check");
      return AVAILABLE;
    },
    update_on_start: () => {
      calls.push("update_on_start");
      return answers.shift();
    },
    set_check_updates: (args) => {
      saved.push(field(args, "on"));
      return { ...profiles, checkUpdates: field(args, "on"), revision: 9 };
    },
    ...core,
  });
  await settle();
  return { root, calls, saved };
}

test("a first start asks once, in the corner card, and No is saved with nothing checked", async () => {
  const { root, calls, saved } = await starting([{ kind: "ask" }]);

  expect(corner(root)?.textContent).toContain(
    "Check for updates when Cerberus starts?",
  );
  click(corner(root) ?? root, "No");
  await settle();

  expect(saved).toEqual([false]);
  expect(corner(root)?.textContent).toContain(
    "You can always check in Settings > About",
  );
  click(corner(root) ?? root, "Got it");
  await settle();
  expect(corner(root)).toBeNull();
  expect(calls).toEqual(["update_on_start"]);
});

test("Yes is saved and checks at once, and a new version takes the card without the keyboard", async () => {
  const { root, saved } = await starting([{ kind: "ask" }, AVAILABLE]);
  const before = document.activeElement;

  click(corner(root) ?? root, "Yes");
  await settle();

  expect(saved).toEqual([true]);
  expect(corner(root)?.textContent).toContain("Cerberus 1.1.3 is available");
  expect(document.activeElement).toBe(before);

  click(corner(root) ?? root, "Review");
  await settle();
  expect(button(root, "Update to 1.1.3…")).toBeTruthy();
  expect(section(root).querySelector(".update-notes h4")?.textContent).toBe(
    "New",
  );
});

test("Later leaves a new version in the top bar, which opens its notes", async () => {
  const { root } = await starting([AVAILABLE]);
  click(corner(root) ?? root, "Later");
  await settle();

  expect(corner(root)).toBeNull();
  const note = root.querySelector<HTMLButtonElement>(".bar .update-note");
  expect(note?.textContent).toBe("1.1.3 available");
  note?.click();
  await settle();
  expect(button(root, "Update to 1.1.3…")).toBeTruthy();
});

test("Don't show again turns the check on start off, and says where to check instead", async () => {
  const { root, saved } = await starting([AVAILABLE]);

  click(corner(root) ?? root, "Don't show again");
  await settle();

  expect(saved).toEqual([false]);
  expect(corner(root)?.textContent).toContain(
    "You can always check in Settings > About",
  );
  expect(root.querySelector(".bar .update-note")).toBeNull();

  click(corner(root) ?? root, "Got it");
  await settle();
  expect(corner(root)).toBeNull();
});

test("a start with nothing new, or a check that fails, says nothing", async () => {
  const { root } = await starting([{ kind: "nothing" }]);
  expect(corner(root)).toBeNull();
  await cleanup();

  const failed = await starting([], {
    update_on_start: () => refuse("couldn't reach GitHub (dns error)"),
  });
  expect(corner(failed.root)).toBeNull();
  expect(failed.root.querySelector(".bar .update-note")).toBeNull();
});

test("an answer that couldn't be saved keeps the question, with the reason", async () => {
  const { root } = await starting([{ kind: "ask" }], {
    set_check_updates: () => refuse("disk full (fake)"),
  });
  click(corner(root) ?? root, "No");
  await settle();

  expect(corner(root)?.textContent).toContain("disk full (fake)");
  expect(button(corner(root) ?? root, "No").disabled).toBe(false);
});

test("nothing is asked or checked during setup", async () => {
  const { root, calls } = await starting(
    [{ kind: "ask" }],
    {},
    {
      ...SAVED,
      setup: "install",
    },
  );

  expect(calls).toEqual([]);
  expect(corner(root)).toBeNull();
});

test("the switch shows what Don't show again chose, and turns the check back on", async () => {
  const { root, saved } = await starting(
    [AVAILABLE],
    {},
    {
      ...SAVED,
      checkUpdates: true,
    },
  );
  click(corner(root) ?? root, "Don't show again");
  await settle();
  click(corner(root) ?? root, "Got it");
  openSettings(root);
  await settle();

  const box = section(root).querySelector<HTMLInputElement>(
    "input[type=checkbox]",
  );
  expect(box?.checked).toBe(false);
  box?.click();
  await settle();
  expect(saved).toEqual([false, true]);
  expect(box?.checked).toBe(true);
});

test("Settings has the switch for the check on start", async () => {
  const { root, saved } = await starting([{ kind: "nothing" }]);
  openSettings(root);
  await settle();

  const box = section(root).querySelector<HTMLInputElement>(
    "input[type=checkbox]",
  );
  expect(box?.checked).toBe(false);
  box?.click();
  await settle();

  expect(saved).toEqual([true]);
  expect(box?.checked).toBe(true);
});

test("a second click on the question before the first is saved does nothing", async () => {
  let settleSave: () => void = () => undefined;
  const { root, saved, calls } = await starting(
    [{ kind: "ask" }, { kind: "nothing" }],
    {
      set_check_updates: (args) => {
        saved.push(field(args, "on"));
        return new Promise((resolve) => {
          settleSave = () => {
            resolve({ ...SAVED, checkUpdates: true, revision: 9 });
          };
        });
      },
    },
  );
  const card = corner(root) ?? root;
  click(card, "Yes");
  click(card, "Yes");
  click(card, "No");
  await settle();
  // Off while it saves, so no click is taken and then ignored.
  expect(button(card, "Yes").disabled).toBe(true);
  expect(button(card, "No").disabled).toBe(true);
  settleSave();
  await settle();

  expect(saved).toEqual([true]);
  expect(calls).toEqual(["update_on_start", "update_on_start"]);
});

test("a switch whose save fails shows the saved choice again", async () => {
  const { root } = await starting(
    [{ kind: "nothing" }],
    { set_check_updates: () => refuse("disk full (fake)") },
    { ...SAVED, checkUpdates: true },
  );
  openSettings(root);
  await settle();
  const box = section(root).querySelector<HTMLInputElement>(
    "input[type=checkbox]",
  );
  box?.click();
  await settle();

  expect(section(root).textContent).toContain("disk full (fake)");
  expect(box?.checked).toBe(true);
});

test("a start's news that comes after the choice was made in Settings is dropped when it no longer fits", async () => {
  for (const [news, on] of [
    [{ kind: "ask" }, true],
    [AVAILABLE, false],
  ] as const) {
    let answer: (news: unknown) => void = () => undefined;
    const { root } = await starting(
      [],
      {
        update_on_start: () =>
          new Promise((resolve) => {
            answer = resolve;
          }),
      },
      { ...SAVED, checkUpdates: !on },
    );
    openSettings(root);
    await settle();
    section(root)
      .querySelector<HTMLInputElement>("input[type=checkbox]")
      ?.click();
    await settle();
    click(root, "Done");
    answer(news);
    await settle();

    expect(corner(root)).toBeNull();
    await cleanup();
  }
});

test("turning the check on in Settings takes the card that says it is off away", async () => {
  const { root } = await starting(
    [AVAILABLE],
    {},
    {
      ...SAVED,
      checkUpdates: true,
    },
  );
  click(corner(root) ?? root, "Don't show again");
  await settle();
  expect(corner(root)?.textContent).toContain("No checks on start");

  openSettings(root);
  await settle();
  section(root)
    .querySelector<HTMLInputElement>("input[type=checkbox]")
    ?.click();
  await settle();

  expect(corner(root)).toBeNull();
});

const notesShown = (root: HTMLElement) =>
  [...section(root).querySelectorAll(".update-notes")].map((notes) => [
    notes.getAttribute("aria-label"),
    notes.querySelector("h4")?.textContent,
  ]);

test("About opens and closes the running version's own notes, and asks nothing for them", async () => {
  const { root, calls } = await accounts();
  expect(notesShown(root)).toEqual([]);
  expect(button(root, OWN).getAttribute("aria-expanded")).toBe("false");

  click(root, OWN);
  await settle();

  expect(notesShown(root)).toEqual([["Release notes for 1.1.2", "Mine"]]);
  expect(section(root).querySelector("li")?.textContent).toBe(
    "what 1.1.2 brought <img src=x>",
  );
  expect(button(root, OWN).getAttribute("aria-expanded")).toBe("true");
  expect(calls).toEqual(["update_about"]);

  click(root, OWN);
  await settle();
  expect(notesShown(root)).toEqual([]);
});

test("an offer folds the running version's notes, and each names its version", async () => {
  const { root } = await accounts();
  click(root, OWN);
  click(root, "Check for updates");
  await settle();

  expect(notesShown(root)).toEqual([["Release notes for 1.1.3", "New"]]);
  expect(section(root).textContent).toContain(
    "New in 1.1.3, which you don't have yet",
  );

  click(root, OWN);
  await settle();
  expect(notesShown(root)).toEqual([
    ["Release notes for 1.1.2", "Mine"],
    ["Release notes for 1.1.3", "New"],
  ]);
});

test("the first start after an update says so, and What's new opens its notes in About", async () => {
  const { root, calls } = await starting([{ kind: "nothing" }], {
    update_just_done: () => "1.1.2",
  });
  const before = document.activeElement;

  expect(corner(root)?.textContent).toContain("Cerberus was updated to 1.1.2");
  expect(document.activeElement).toBe(before);
  click(corner(root) ?? root, "What's new");
  await settle();

  expect(corner(root)).toBeNull();
  expect(notesShown(root)).toEqual([["Release notes for 1.1.2", "Mine"]]);
  expect(calls).toEqual(["update_on_start"]);

  // Opened by the card once, not each time Settings opens.
  click(root, "Done");
  openSettings(root);
  await settle();
  expect(notesShown(root)).toEqual([]);
});

test("the card after an update stays until it is closed, and only then gives way to a new version", async () => {
  const { root } = await starting([AVAILABLE], {
    update_just_done: () => "1.1.2",
  });
  expect(corner(root)?.textContent).toContain("Cerberus was updated to 1.1.2");

  click(corner(root) ?? root, "Close");
  await settle();

  expect(corner(root)?.textContent).toContain("Cerberus 1.1.3 is available");
});

test("the card after an update waits while a dialog is open", async () => {
  const { root } = await starting([{ kind: "nothing" }], {
    update_just_done: () => "1.1.2",
  });

  click(root, "Settings menu");
  [...root.querySelectorAll<HTMLElement>("[role=menuitem]")]
    .find((item) => item.textContent.startsWith("Keyboard shortcuts"))
    ?.click();
  await settle();
  expect(root.querySelector("[aria-modal=true]")).not.toBeNull();
  expect(corner(root)).toBeNull();

  root.querySelector<HTMLElement>(".sheet button")?.click();
  await settle();
  expect(corner(root)?.textContent).toContain("Cerberus was updated to 1.1.2");
});

test("first setup is never asked whether Cerberus was updated", async () => {
  let asked = 0;
  const { root } = await starting(
    [],
    {
      update_just_done: () => {
        asked += 1;
        return "1.1.2";
      },
    },
    { ...SAVED, setup: "install" },
  );

  expect(asked).toBe(0);
  expect(corner(root)).toBeNull();
});
