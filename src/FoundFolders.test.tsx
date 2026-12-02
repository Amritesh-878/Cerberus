import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { render } from "solid-js/web";
import { afterEach, expect, test, vi } from "vitest";

import type { Candidate, Profiles } from "./accounts";
import { FoundFolders } from "./FoundFolders";
import { field } from "./harness";

const PROFILES: Profiles = {
  accounts: [
    { id: 2, name: "Main (24)", configDir: String.raw`C:\h\.claude-main` },
  ],
  defaultAccount: 2,
  shell: null,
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

const CHATS: Candidate = {
  name: "test2",
  configDir: String.raw`C:\h\.claude-test2`,
  login: "user@example.com · Pro",
  sameAs: 2,
};
const EMPTY_FOLDER: Candidate = {
  name: "spare",
  configDir: String.raw`C:\h\.claude-spare`,
  login: null,
  sameAs: null,
};

let dispose: (() => void) | undefined;
afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.innerHTML = "";
  clearMocks();
});

function mount(core: Record<string, (args: unknown) => unknown>) {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    const answer = core[cmd];
    return answer ? answer(args) : null;
  });
  const changed = vi.fn();
  dispose = render(
    () => (
      <FoundFolders
        found={[CHATS, EMPTY_FOLDER]}
        profiles={PROFILES}
        onProfiles={changed}
      />
    ),
    document.body,
  );
  return { calls, changed };
}

const settled = () => new Promise((resolve) => setTimeout(resolve, 0));

function rowOf(name: string): HTMLElement {
  const row = [...document.querySelectorAll<HTMLElement>(".found li")].find(
    (li) => li.querySelector("strong")?.textContent === name,
  );
  if (!row) throw new Error(`no ${name} row`);
  return row;
}

function button(root: ParentNode, text: string): HTMLButtonElement {
  const found = [...root.querySelectorAll("button")].find(
    (b) => b.textContent.trim() === text,
  );
  if (!found) throw new Error(`no ${text} button`);
  return found;
}

test("found folders say what Import keeps and show each folder's login", () => {
  mount({});

  expect(document.body.textContent).toContain(
    "Already use Claude Code? Import its folder to keep its chats and settings.",
  );
  expect(rowOf("test2").textContent).toContain("user@example.com · Pro");
  expect(rowOf("spare").textContent).toContain("checking…");
});

test("a folder whose check fails says its status is unknown, not that it is signed out", async () => {
  mount({
    found_status: (args) => {
      if (field(args, "configDir") === CHATS.configDir)
        throw new Error("Claude Code did not answer in 10 s");
      return { state: "unknown", summary: "Claude Code is not installed" };
    },
  });
  await settled();
  await settled();

  expect(rowOf("test2").textContent).toContain("user@example.com · Pro");
  expect(rowOf("spare").textContent).toContain("status unknown");
  expect(rowOf("spare").textContent).not.toContain("not signed in");
});

test("a found folder shows its plan once Claude Code reports it, as account rows do", async () => {
  mount({
    found_status: (args) =>
      field(args, "configDir") === CHATS.configDir
        ? { state: "loggedIn", summary: "user@example.com · Team · Example" }
        : { state: "loggedOut", summary: "signed out" },
  });
  await settled();
  await settled();

  expect(rowOf("test2").textContent).toContain(
    "user@example.com · Team · Example",
  );
  expect(rowOf("spare").textContent).toContain("not signed in");
});

test("a folder on an account's login says so; one with no login does not", () => {
  mount({});

  expect(rowOf("test2").textContent).toContain("Same login as Main (24)");
  expect(rowOf("spare").textContent).not.toContain("Same login");
});

test("an import refused for the same login offers the folder to that account", async () => {
  const moved = { ...PROFILES, revision: 1 };
  const { calls, changed } = mount({
    add_account: () => {
      throw new Error("Same login as Main (24). Use that account.");
    },
    same_login_account: () => 2,
    use_account_folder: () => moved,
  });

  button(rowOf("test2"), "Import").click();
  await settled();
  await settled();
  expect(rowOf("test2").textContent).toContain(
    "Same login as Main (24). Use that account.",
  );
  button(rowOf("test2"), "Use this folder for Main (24)").click();
  await settled();

  expect(calls.find((c) => c.cmd === "use_account_folder")?.args).toEqual({
    id: 2,
    configDir: CHATS.configDir,
  });
  expect(changed).toHaveBeenCalledWith(moved);
});

test("the switch is refused while the account's tabs are open, and says why", async () => {
  const { changed } = mount({
    add_account: () => {
      throw new Error("Same login as Main (24). Use that account.");
    },
    same_login_account: () => 2,
    use_account_folder: () => {
      throw new Error("Close or move Main (24)'s tabs first.");
    },
  });

  button(rowOf("test2"), "Import").click();
  await settled();
  await settled();
  button(rowOf("test2"), "Use this folder for Main (24)").click();
  await settled();

  expect(rowOf("test2").textContent).toContain(
    "Close or move Main (24)'s tabs first.",
  );
  expect(changed).not.toHaveBeenCalled();
});

test("an import refused for another reason offers nothing", async () => {
  mount({
    add_account: () => {
      throw new Error("Already added as Work.");
    },
    same_login_account: () => null,
  });

  button(rowOf("spare"), "Import").click();
  await settled();
  await settled();

  expect(rowOf("spare").textContent).toContain("Already added as Work.");
  expect(rowOf("spare").textContent).not.toContain("Use this folder");
});
