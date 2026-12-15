import { createSignal, onCleanup } from "solid-js";

import {
  type Account,
  type AccountId,
  accountSignIn,
  type SignIn,
} from "./accounts";
import type { TreeTab } from "./tree";

const CHECK_MS = 10_000;

/** What the bar says when an account's folder signed in to another login; `undefined` when it did not. */
export function loginChangeText(
  name: string,
  before: SignIn | null,
  now: SignIn | null,
): string | undefined {
  // Signing out is not a new login, and the marks compare the ids alone.
  if (now === null || now.mark === before?.mark) return undefined;
  const to = now.shown ?? "another login";
  const was = before?.email ? ` (was ${before.email})` : "";
  return `${name} is now signed in to ${to}${was}. All ${name} tabs use this login. To use another account for a chat, use Move to.`;
}

/** Watches the logins of the accounts open tabs use, and notes a change made outside a sign-in tab. */
export function createLoginWatch(deps: {
  tabs: () => readonly TreeTab[];
  accounts: () => readonly Account[] | undefined;
}) {
  const [changes, setChanges] = createSignal<ReadonlyMap<AccountId, string>>(
    new Map(),
  );
  const known = new Map<AccountId, SignIn | null>();
  const dismiss = (account: AccountId) => {
    setChanges((all) => {
      const next = new Map(all);
      next.delete(account);
      return next;
    });
  };
  const checkOne = async (account: Account, signingIn: boolean) => {
    const now = await accountSignIn(account.id);
    const had = known.has(account.id);
    const before = known.get(account.id) ?? null;
    known.set(account.id, now);
    // The first reading is the baseline, and a sign-in tab's own login is the one asked for.
    if (!had || signingIn) return;
    const text = loginChangeText(account.name, before, now);
    if (text !== undefined)
      setChanges((all) => new Map(all).set(account.id, text));
  };
  let stopped = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const check = () => {
    const tabs = deps.tabs();
    const used = (deps.accounts() ?? []).filter((a) =>
      tabs.some((t) => t.launch.account?.id === a.id),
    );
    // An account back in use later starts from a new baseline.
    for (const id of known.keys())
      if (!used.some((a) => a.id === id)) known.delete(id);
    const signingIn = (id: AccountId) =>
      tabs.some((t) => t.launch.signIn && t.launch.account?.id === id);
    void Promise.all(
      used.map((a) =>
        checkOne(a, signingIn(a.id)).catch((error: unknown) => {
          console.error("login not checked:", error);
        }),
      ),
    ).then(() => {
      if (!stopped) timer = setTimeout(check, CHECK_MS);
    });
  };
  check();
  onCleanup(() => {
    stopped = true;
    clearTimeout(timer);
  });
  return { changes, dismiss, check };
}

export type LoginWatch = ReturnType<typeof createLoginWatch>;
