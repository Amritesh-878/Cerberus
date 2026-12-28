import { createSignal, For, Show, untrack } from "solid-js";

import {
  type Account,
  type AccountId,
  OTHER_ORGANIZATION,
  type Profiles,
  savedColor,
} from "./accounts";
import { AccountTag } from "./AccountTag";
import type { Target } from "./carry";
import { Button } from "./ui/Button";
import { Menu, MenuItem, MenuLine } from "./ui/Menu";
import { Actions } from "./ui/Ask";

export interface MenuPlace {
  x: number;
  y: number;
}

/** The account a tab runs on, shown at the top of its menu. */
export interface MenuAccount {
  id: AccountId;
  name: string;
  status: string;
  color: string | undefined;
}

/** The header a tab's menu shows, or none for a tab with no account. */
export function menuAccount(
  account: { id: AccountId; name: string } | null | undefined,
  profiles: Profiles,
  status: (id: AccountId) => string,
): MenuAccount | undefined {
  return account
    ? {
        id: account.id,
        name: account.name,
        status: status(account.id),
        color: savedColor(profiles, account.id),
      }
    : undefined;
}

/** An ended tab moves only its own saved chat, never one started by hand in its shell, and says so. */
export function continueLabel(ended: boolean, account: string): string {
  return ended ? `Move the ended chat to ${account}…` : `Move to ${account}…`;
}

export function TabMenu(props: {
  title: string;
  /** The tab's own account; the account pill's menu shows it first. */
  account?: MenuAccount;
  targets: Target[];
  running: boolean;
  /** A move of this tab is under way, so nothing more can be picked until it ends. */
  busy: boolean;
  at: MenuPlace;
  /** Set when opened from a limited row's shortcut, which goes straight to that account. */
  chosen?: Account;
  /** The tab's chat ended, so the menu offers to start it again. */
  ended: boolean;
  onContinue: (account: Account) => void;
  onResume: () => void;
  /** A program other than Claude Code is down in the tab, so the menu offers to start it again. */
  startable?: boolean;
  onStartAgain?: () => void;
  /** Set for a coder tab under a planner: send its handoff, or choose the file first. */
  handoff?: { label: string; run: () => void };
  /** Set for a Claude or Antigravity tab in a project, which can open a task's coder tab under its planner. */
  onStartTask?: () => void;
  /** Last in the menu, so a signed-out account can be signed in from there. */
  onAccounts?: () => void;
  /** The move to this account crosses organizations, so Claude rereads the chat. */
  crosses?: (account: Account) => boolean;
  onDismiss: () => void;
}) {
  // Read once: the shortcut opens the menu already at its confirm step.
  const [confirming, setConfirming] = createSignal(untrack(() => props.chosen));
  // An ended tab's shell may be running a claude started by hand, which the move would close.
  // A move to another organization asks too, so its note is read before the move.
  const pick = (account: Account) => {
    if (props.running || props.ended || props.crosses?.(account) === true)
      setConfirming(account);
    else props.onContinue(account);
  };
  return (
    <Menu
      label={`${props.title} menu`}
      anchor={{
        left: props.at.x,
        right: props.at.x,
        top: props.at.y,
        bottom: props.at.y,
      }}
      class="tab-menu"
      busy={props.busy}
      onClose={() => {
        props.onDismiss();
      }}
    >
      <Show
        when={confirming()}
        fallback={
          <>
            <Show when={props.account}>
              {(account) => (
                <>
                  <div class="menu-account">
                    <AccountTag id={account().id} color={account().color} />
                    <span class="menu-text">{account().name}</span>
                    <span class="menu-key">{account().status}</span>
                  </div>
                  <MenuLine />
                </>
              )}
            </Show>
            <Show when={props.startable}>
              <MenuItem
                onClick={() => {
                  props.onStartAgain?.();
                }}
              >
                Start again
              </MenuItem>
              <Show when={props.targets.length > 0}>
                <MenuLine />
              </Show>
            </Show>
            <Show when={props.ended}>
              <MenuItem
                disabled={props.busy}
                onClick={() => {
                  props.onResume();
                }}
              >
                Resume chat
              </MenuItem>
              <Show when={props.targets.length > 0}>
                <MenuLine />
              </Show>
            </Show>
            <For each={props.targets}>
              {(target) => (
                <MenuItem
                  disabled={!target.signedIn || props.busy}
                  title={target.signedIn ? undefined : "Signed out"}
                  onClick={() => {
                    pick(target.account);
                  }}
                  icon={
                    <AccountTag
                      id={target.account.id}
                      color={target.account.color}
                    />
                  }
                  hint={!target.signedIn ? "signed out" : undefined}
                >
                  {continueLabel(props.ended, target.account.name)}
                </MenuItem>
              )}
            </For>
            <Show when={props.handoff}>
              {(handoff) => (
                <>
                  <Show when={props.targets.length > 0 || props.ended}>
                    <MenuLine />
                  </Show>
                  <MenuItem
                    onClick={() => {
                      handoff().run();
                    }}
                  >
                    {handoff().label}
                  </MenuItem>
                </>
              )}
            </Show>
            <Show when={props.onStartTask}>
              <Show
                when={
                  props.targets.length > 0 ||
                  props.ended ||
                  props.handoff !== undefined
                }
              >
                <MenuLine />
              </Show>
              <MenuItem
                disabled={props.busy}
                onClick={() => {
                  props.onStartTask?.();
                }}
              >
                Start a task…
              </MenuItem>
            </Show>
            <Show when={props.onAccounts}>
              <Show
                when={
                  props.targets.length > 0 ||
                  props.ended ||
                  props.handoff !== undefined ||
                  props.onStartTask !== undefined
                }
              >
                <MenuLine />
              </Show>
              <MenuItem
                onClick={() => {
                  props.onAccounts?.();
                }}
              >
                Settings
              </MenuItem>
            </Show>
          </>
        }
      >
        {(account) => (
          <div
            class="menu-confirm"
            role="alertdialog"
            ref={(el) => {
              // The picked item is gone, so focus moves here for Enter and Escape.
              queueMicrotask(() => {
                el.querySelector<HTMLButtonElement>(
                  "button:not(:disabled)",
                )?.focus();
              });
            }}
          >
            <p>
              {props.ended
                ? `Close the shell and move the chat to ${account().name}?`
                : `Move this chat to ${account().name}?`}
            </p>
            <Show when={props.running || props.ended}>
              <p class="menu-confirm-note">
                Stops anything it started. A service keeps a server running.
              </p>
            </Show>
            <Show when={props.crosses?.(account())}>
              <p class="menu-confirm-note">{OTHER_ORGANIZATION}</p>
            </Show>
            <Actions>
              <Button
                kind="primary"
                size="small"
                disabled={props.busy}
                onClick={() => {
                  props.onContinue(account());
                }}
              >
                Move
              </Button>
              <Button
                size="small"
                onClick={() => {
                  props.onDismiss();
                }}
              >
                Cancel
              </Button>
            </Actions>
          </div>
        )}
      </Show>
    </Menu>
  );
}
