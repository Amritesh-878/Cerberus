import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { render } from "solid-js/web";
import { afterEach, expect, test } from "vitest";

import {
  button,
  cleanup,
  click,
  renderApp,
  SAVED,
  sendOn,
  settle,
} from "./harness";
import { UpdateSetting } from "./UpdateSetting";

let dispose: (() => void) | undefined;

afterEach(async () => {
  dispose?.();
  dispose = undefined;
  await cleanup();
  clearMocks();
});

const ABOUT = { version: "1.1.2", packageManaged: false };

type Answer = (args: unknown) => unknown;

/** A fake updater: `about`, `check` and `install` answer as the core would, and every call is recorded. */
function core(answers: Record<string, Answer> = {}): string[] {
  const calls: string[] = [];
  mockIPC((cmd, args) => {
    calls.push(cmd);
    const answer = answers[cmd];
    if (answer) return answer(args);
    return cmd === "update_about" ? ABOUT : null;
  });
  return calls;
}

/** The core's errors reach the webview as their message string. */
function refuse(reason: string): Promise<never> {
  // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- the core rejects with a string, not an Error
  return Promise.reject(reason);
}

async function mount(tabsRunning = false): Promise<HTMLElement> {
  const root = document.createElement("div");
  document.body.append(root);
  dispose = render(() => <UpdateSetting tabsRunning={tabsRunning} />, root);
  await settle();
  return root;
}

const AVAILABLE = {
  kind: "available",
  version: "1.1.3",
  notes: "* fix(live): count tokens\n* feat(panel): a card",
};

test("the version shows and nothing asks GitHub until the button is pressed", async () => {
  const calls = core({ update_check: () => ({ kind: "upToDate" }) });
  const root = await mount();

  expect(root.textContent).toContain("Cerberus 1.1.2");
  expect(calls).toEqual(["update_about"]);

  click(root, "Check for updates");
  await settle();

  expect(calls).toEqual(["update_about", "update_check"]);
  expect(root.querySelector("[role=status]")?.textContent).toBe(
    "Cerberus is up to date",
  );
  expect(button(root, "Check for updates").disabled).toBe(false);
});

test("checking says so until GitHub answers", async () => {
  let answer: (checked: unknown) => void = () => undefined;
  core({
    update_check: () =>
      new Promise((resolve) => {
        answer = resolve;
      }),
  });
  const root = await mount();

  click(root, "Check for updates");
  await settle();

  expect(root.querySelector("[role=status]")?.textContent).toBe("Checking…");
  expect(() => button(root, "Check for updates")).toThrow();

  answer({ kind: "upToDate" });
  await settle();

  expect(root.textContent).toContain("Cerberus is up to date");
});

test("an update shows its version and notes, and installing shows the progress lines", async () => {
  let progress: unknown;
  const calls = core({
    update_check: () => AVAILABLE,
    update_install: (args) => {
      progress = args;
      return new Promise(() => undefined);
    },
  });
  const root = await mount();

  click(root, "Check for updates");
  await settle();

  expect(root.textContent).toContain("1.1.3 is available");
  expect(root.querySelector(".update-notes")?.textContent).toBe(
    AVAILABLE.notes,
  );
  expect(() => button(root, "Check for updates")).toThrow();

  click(root, "Update and restart");
  await settle();

  expect(calls).toContain("update_install");
  expect(root.querySelector("[role=status]")?.textContent).toBe("Downloading…");

  sendOn(progress, "progress", "Downloading: 4.2 of 9.8 MB");
  await settle();
  expect(root.querySelector("[role=status]")?.textContent).toBe(
    "Downloading: 4.2 of 9.8 MB",
  );

  sendOn(progress, "progress", "Installing…");
  await settle();
  expect(root.querySelector("[role=status]")?.textContent).toBe("Installing…");
});

test("with tabs running, the restart is explained first and Cancel keeps the update offered", async () => {
  const calls = core({
    update_check: () => AVAILABLE,
    update_install: () => new Promise(() => undefined),
  });
  const root = await mount(true);
  click(root, "Check for updates");
  await settle();

  click(root, "Update and restart");
  await settle();

  expect(root.querySelector("[role=status]")?.textContent).toBe(
    "Cerberus will restart. Your tabs come back and resume their chats.",
  );
  expect(calls).not.toContain("update_install");

  click(root, "Cancel");
  await settle();

  expect(root.textContent).toContain("1.1.3 is available");
  expect(calls).not.toContain("update_install");

  click(root, "Update and restart");
  await settle();
  click(root, "Update and restart");
  await settle();

  expect(calls).toContain("update_install");
});

test("a failed check gives its reason and the button to try again", async () => {
  core({
    update_check: () => refuse("couldn't reach GitHub (dns error)"),
  });
  const root = await mount();

  click(root, "Check for updates");
  await settle();

  expect(root.querySelector(".error")?.textContent).toBe(
    "Couldn't check for updates: couldn't reach GitHub (dns error).",
  );
  expect(button(root, "Check for updates").disabled).toBe(false);
});

test("a failed install gives its reason", async () => {
  core({
    update_check: () => AVAILABLE,
    update_install: () =>
      refuse(
        "the download failed its signature check, so nothing was installed. The update was signed for version 1.1.3 but the update endpoint announced version 1.1.4.",
      ),
  });
  const root = await mount();
  click(root, "Check for updates");
  await settle();

  click(root, "Update and restart");
  await settle();

  expect(root.querySelector(".error")?.textContent).toBe(
    "Couldn't update: the download failed its signature check, so nothing was installed. The update was signed for version 1.1.3 but the update endpoint announced version 1.1.4.",
  );
});

test("a package manager's install says to update there and offers no button", async () => {
  const calls = core({
    update_about: () => ({ version: "1.1.2", packageManaged: true }),
  });
  const root = await mount();

  expect(root.textContent).toContain(
    "Installed by your package manager. Update it there.",
  );
  expect(root.querySelector("button")).toBeNull();
  expect(calls).toEqual(["update_about"]);
});

test("starting Cerberus and opening Accounts never checks for updates", async () => {
  const calls: string[] = [];
  const recorded = (cmd: string, answer: unknown): Answer => {
    return () => {
      calls.push(cmd);
      return answer;
    };
  };
  const root = await renderApp(() => SAVED, {
    update_about: recorded("update_about", ABOUT),
    update_check: recorded("update_check", { kind: "upToDate" }),
    update_install: recorded("update_install", null),
  });

  click(root, "Accounts");
  await settle();

  expect(root.querySelector(".update-setting")?.textContent).toContain(
    "Cerberus 1.1.2",
  );
  expect(calls).toEqual(["update_about"]);
});
