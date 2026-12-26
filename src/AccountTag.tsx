import { createContext, Show, useContext } from "solid-js";

import { type AccountId, accountColor } from "./accounts";
import { graphemes } from "./sidebarLayout";

/** Whether more than one account is set up; with one, a tag tells nothing and none shows. */
export const SeveralAccounts = createContext<() => boolean>(() => true);

/** The first letter of an account's name in capitals, or its first emoji or symbol, whole. */
export function tagLetter(name: string): string {
  return graphemes(name.trim().toUpperCase())[0] ?? "?";
}

/** An account's mark: its letter in its colour on a square, since a round dot reads as a state. */
export function AccountTag(props: {
  id: AccountId;
  name: string;
  color: string | undefined;
  /** For a tab that only a `claude` typed into it would use the account of. */
  faint?: boolean;
  /** Shows even with one account, where the tag is itself a button's face. */
  always?: boolean;
}) {
  const several = useContext(SeveralAccounts);
  return (
    <Show when={props.always === true || several()}>
      <span
        class="account-tag"
        classList={{ faint: props.faint }}
        // Drawn by the stylesheet, so the letter never joins the name in the text beside it.
        data-letter={tagLetter(props.name)}
        style={{ "--account": accountColor(props.id, props.color) }}
        aria-hidden="true"
      />
    </Show>
  );
}
