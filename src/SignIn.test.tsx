import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { createSignal } from "solid-js";
import { render } from "solid-js/web";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { SignIn } from "./accounts";
import { SignInBar } from "./SignIn";

// What the account's folder holds now, as the core reads it.
let login: SignIn | null = null;
let dispose: (() => void) | undefined;

beforeEach(() => {
  vi.useFakeTimers();
  login = null;
  mockIPC((cmd) => (cmd === "account_sign_in" ? login : null));
});

afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.innerHTML = "";
  vi.useRealTimers();
  clearMocks();
});

async function checks(times = 1): Promise<void> {
  for (let i = 0; i < times; i++) await vi.advanceTimersByTimeAsync(1500);
}

function mount(shownAtFirst = true) {
  const done = vi.fn();
  const [shown, setShown] = createSignal(shownAtFirst);
  dispose = render(
    () => (
      <SignInBar
        account={{ id: 3, name: "Work" }}
        shown={shown()}
        onDone={done}
      />
    ),
    document.body,
  );
  return { done, setShown };
}

const popup = () => document.querySelector('[role="alertdialog"]');

function button(text: string): HTMLButtonElement {
  const found = [...document.querySelectorAll("button")].find(
    (b) => b.textContent.trim() === text,
  );
  if (!found) throw new Error(`no ${text} button`);
  return found;
}

test("the bar says to sign in and press Done, which closes the tab", async () => {
  const { done } = mount();
  await checks();

  expect(document.querySelector(".sign-in-bar")?.textContent).toContain(
    "Sign in, then press Done. Claude Code's own welcome screens can be skipped.",
  );
  button("Done").click();
  expect(done).toHaveBeenCalledExactlyOnceWith(undefined);
  expect(popup()).toBeNull();
});

test("a login that appears opens the popup with the account, email and plan", async () => {
  const { done } = mount();
  await checks();
  login = {
    mark: "m1",
    shown: "user@example.com · Team",
    email: "user@example.com",
  };
  await checks();

  expect(popup()?.textContent).toContain(
    "Signed in to Work as user@example.com · Team",
  );
  button("Done").click();
  // The login it saw goes with Done, so the app takes it as the one asked for.
  expect(done).toHaveBeenCalledExactlyOnceWith(login);
});

test("Keep the tab open closes the popup for good", async () => {
  mount();
  await checks();
  login = { mark: "m1", shown: null, email: null };
  await checks();
  expect(popup()?.textContent).toContain("Signed in to Work");

  button("Keep the tab open").click();
  login = { mark: "m2", shown: null, email: null };
  await checks(3);

  expect(popup()).toBeNull();
});

test("Escape keeps the tab open", async () => {
  const { done } = mount();
  await checks();
  login = { mark: "m1", shown: null, email: null };
  await checks();

  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
  await checks();

  expect(popup()).toBeNull();
  expect(done).not.toHaveBeenCalled();
});

test("a folder signed in before the tab opened asks nothing until its login changes", async () => {
  login = { mark: "m1", shown: "old@example.com", email: "old@example.com" };
  mount();
  await checks(3);
  expect(popup()).toBeNull();

  login = {
    mark: "m2",
    shown: "new@example.com · Pro",
    email: "new@example.com",
  };
  await checks();

  expect(popup()?.textContent).toContain("as new@example.com · Pro");
});

test("a tab closed before the login appears stops watching and asks nothing", async () => {
  let reads = 0;
  mockIPC((cmd) => {
    if (cmd !== "account_sign_in") return null;
    reads += 1;
    return login;
  });
  mount();
  await checks();
  dispose?.();
  dispose = undefined;
  const before = reads;

  login = { mark: "m1", shown: null, email: null };
  await checks(3);

  expect(reads).toBe(before);
  expect(popup()).toBeNull();
});

test("a login that appears while the tab is hidden shows when the tab comes back", async () => {
  const { setShown } = mount(false);
  await checks();
  login = { mark: "m1", shown: null, email: null };
  await checks();
  expect(document.querySelector(".sign-in-bar")).toBeNull();

  setShown(true);

  expect(popup()).not.toBeNull();
});
