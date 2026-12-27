import { createMemo, For, Show } from "solid-js";

import {
  type Account,
  OTHER_ORGANIZATION,
  type Profiles,
  savedColor,
} from "./accounts";
import { AccountTag } from "./AccountTag";
import { type LimitHit, limitText, signedInOffers } from "./limits";
import { percentText, readingTime, warningText } from "./live";
import type { Statuses } from "./statuses";
import { Button } from "./ui/Button";
import { Dialog, DialogActions } from "./ui/Dialog";

/** A chat hit its limit, or nears it: one click moves it to an account below the line, and nothing moves without that click. */
export function LimitPopup(props: {
  hit: LimitHit;
  /** Set for the low-limit warning: the share of the 5-hour window used, still under the limit. */
  used?: number;
  /** The chat's tab title, named in the question. */
  title: string;
  profiles: Profiles;
  statuses: Statuses;
  onContinue: (account: Account) => void;
  onNotNow: () => void;
  /** The move to this account crosses organizations, so Claude rereads the chat. */
  crosses: (account: Account) => boolean;
}) {
  const offered = createMemo(() =>
    signedInOffers(props.hit.offers, props.profiles, props.statuses),
  );
  const name = () =>
    props.profiles.accounts.find((a) => a.id === props.hit.account)?.name ??
    "This account";

  return (
    <Dialog
      alert
      titleId="limit-title"
      title={
        <>
          <AccountTag
            id={props.hit.account}
            color={savedColor(props.profiles, props.hit.account)}
          />
          {props.used === undefined
            ? limitText(name(), props.hit.resetsAt)
            : warningText(name(), {
                used: props.used,
                resetsAt: props.hit.resetsAt ?? 0,
              })}
        </>
      }
      describedBy={
        offered().length > 0 ? "limit-text limit-fine" : "limit-text"
      }
      class="limit-popup"
      onDismiss={() => {
        props.onNotNow();
      }}
      focus={(sheet) => sheet.querySelector("button")}
    >
      <p class="limit-fine limit-as-of">As of {readingTime(props.hit.asOf)}</p>
      <p id="limit-text" class="limit-text">
        <Show
          when={offered().length > 0}
          fallback={`No other signed-in account is under ${percentText(props.profiles.warnAt)}.`}
        >
          Move {props.title} to:
        </Show>
      </p>
      <DialogActions class="limit-actions">
        <For each={offered()}>
          {(account) => (
            // Neutral, not accent-filled: the account's tag is its colour, and terracotta behind it clashes.
            <Button
              aria-label={`Move to ${account.name}`}
              onClick={() => {
                props.onContinue(account);
              }}
            >
              <AccountTag id={account.id} color={account.color} />
              {account.name}
            </Button>
          )}
        </For>
        <Button
          onClick={() => {
            props.onNotNow();
          }}
        >
          Not now
        </Button>
      </DialogActions>
      <Show when={offered().length > 0}>
        <p id="limit-fine" class="limit-fine">
          Stops anything it started. Types <code>continue</code> for you to
          send.
        </p>
      </Show>
      <Show
        when={offered()
          .filter((a) => props.crosses(a))
          .map((a) => a.name)
          .join(", ")}
      >
        {(names) => (
          <p class="limit-fine">
            {OTHER_ORGANIZATION.replace(
              "Other organization:",
              `Other organization (${names()}):`,
            )}
          </p>
        )}
      </Show>
    </Dialog>
  );
}
