import {
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  untrack,
} from "solid-js";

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
  // Each notice with the login it is about, so a later login makes it stale.
  const [notices, setNotices] = createSignal<
    ReadonlyMap<AccountId, { mark: string; text: string }>
  >(new Map());
  const changes = createMemo(
    () => new Map([...notices()].map(([id, n]) => [id, n.text])),
  );
  const known = new Map<AccountId, SignIn | null>();
  const drop = (account: AccountId) => {
    if (!notices().has(account)) return;
    setNotices((all) => {
      const next = new Map(all);
      next.delete(account);
      return next;
    });
  };
  // Accounts with a sign-in tab open, and those whose tab just closed while the login it confirmed is read.
  let signingIn = new Set<AccountId>();
  const rebasing = new Set<AccountId>();
  // Logins sign-in tabs saw arrive, handed over as they close, so no read can mistake a later login for them.
  const handed = new Map<AccountId, SignIn>();
  const confirmed = (id: AccountId, login: SignIn) => {
    handed.set(id, login);
  };
  // The login a sign-in tab leaves is the one asked for, so it becomes the baseline; a later change is news.
  // Bumped whenever a sign-in tab sets the baseline, so a read that began before then is dropped, not taken as news or as the baseline.
  const versions = new Map<AccountId, number>();
  const versionOf = (id: AccountId) => versions.get(id) ?? 0;
  const rebase = (id: AccountId) => {
    versions.set(id, versionOf(id) + 1);
    const version = versionOf(id);
    const login = handed.get(id);
    if (login) {
      handed.delete(id);
      known.set(id, login);
      if (notices().get(id)?.mark !== login.mark) drop(id);
      return;
    }
    rebasing.add(id);
    accountSignIn(id)
      .then(
        (now) => {
          if (versionOf(id) !== version) return;
          known.set(id, now);
          if (notices().get(id)?.mark !== now?.mark) drop(id);
        },
        (error: unknown) => {
          console.error("login not read:", error);
        },
      )
      .finally(() => {
        rebasing.delete(id);
      });
  };
  createEffect(() => {
    const open = new Set(
      deps
        .tabs()
        .flatMap((t) =>
          t.launch.signIn && t.launch.account ? [t.launch.account.id] : [],
        ),
    );
    for (const id of signingIn) if (!open.has(id)) rebase(id);
    signingIn = open;
  });
  const checkOne = async (account: Account, inSignIn: boolean) => {
    const version = versionOf(account.id);
    const now = await accountSignIn(account.id);
    if (versionOf(account.id) !== version) return;
    const had = known.has(account.id);
    const before = known.get(account.id) ?? null;
    known.set(account.id, now);
    const text = loginChangeText(account.name, before, now);
    // The first reading is the baseline, and a sign-in tab's own login is the one asked for.
    if (had && !inSignIn && text !== undefined && now !== null) {
      setNotices((all) =>
        new Map(all).set(account.id, { mark: now.mark, text }),
      );
    } else if (notices().get(account.id)?.mark !== now?.mark) {
      drop(account.id);
    }
  };
  let stopped = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const check = () => {
    const tabs = untrack(deps.tabs);
    const used = (untrack(deps.accounts) ?? []).filter((a) =>
      tabs.some((t) => t.launch.account?.id === a.id),
    );
    // An account back in use later starts from a new baseline, with no notice from before.
    for (const id of known.keys())
      if (!used.some((a) => a.id === id)) {
        known.delete(id);
        drop(id);
      }
    void Promise.all(
      used.map((a) =>
        checkOne(a, signingIn.has(a.id) || rebasing.has(a.id)).catch(
          (error: unknown) => {
            console.error("login not checked:", error);
          },
        ),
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
  return { changes, dismiss: drop, check, confirmed };
}

export type LoginWatch = ReturnType<typeof createLoginWatch>;
