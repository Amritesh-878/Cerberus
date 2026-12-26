import { createContext, type JSX, Show, useContext } from "solid-js";

import { type AccountId, accountColor } from "./accounts";
import { ClaudeIcon } from "./icons";

/** Whether more than one account is set up; with one, its colour tells nothing and none shows. */
export const SeveralAccounts = createContext<() => boolean>(() => true);

/** An account's mark beside its name: the Claude icon in the account's colour. */
export function AccountTag(props: {
  id: AccountId;
  color: string | undefined;
}) {
  const several = useContext(SeveralAccounts);
  return (
    <Show when={several()}>
      <span
        class="account-tag"
        style={{ "--account": accountColor(props.id, props.color) }}
        aria-hidden="true"
      >
        <ClaudeIcon size={13} />
      </span>
    </Show>
  );
}

/** Holds a tab's program icon and gives it the account's colour; without an account the icon keeps its own. */
export function TabIcon(props: {
  account: { id: AccountId; color: string | undefined } | undefined;
  /** For a tab that only a `claude` typed into it would use the account of. */
  faint: boolean;
  /** Read out in place of the icon, with the longer hover text; left out where the account is named nearby. */
  label?: string;
  title?: string;
  children: JSX.Element;
}) {
  const several = useContext(SeveralAccounts);
  const account = () => (several() ? props.account : undefined);
  const label = () => (account() ? props.label : undefined);
  return (
    <span
      class="tab-icon"
      classList={{ tinted: account() !== undefined, faint: props.faint }}
      style={{
        "--account":
          account() && accountColor(account()?.id ?? 0, account()?.color),
      }}
      role={label() === undefined ? undefined : "img"}
      aria-label={label()}
      title={account() ? props.title : undefined}
    >
      {props.children}
    </span>
  );
}
