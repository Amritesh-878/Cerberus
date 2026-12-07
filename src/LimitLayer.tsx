import { Show } from "solid-js";

import { crossesOrganization, type Profiles } from "./accounts";
import type { AppModel } from "./appModel";
import { LimitPopup } from "./LimitPopup";

/** The limit popup and the low-limit popup, each offering to move the chat to another account. */
export function LimitLayer(props: { app: AppModel; profiles: Profiles }) {
  const limits = () => props.app.limits;
  const tabs = () => props.app.tabs;
  const crosses = (from: number, to: number) =>
    crossesOrganization(tabs().logins(), from, to);
  // Another dialog's keys would also take Escape and Tab, so the popups wait for it to close.
  const limitOpen = () => {
    if (props.app.otherDialog()) return undefined;
    const hit = limits().limitShown();
    const title = hit && tabs().tabById(hit.tab)?.title;
    return hit && title !== undefined ? { hit, title } : undefined;
  };
  const warningOpen = () => {
    if (props.app.otherDialog()) return undefined;
    const warning = limits().warnShown();
    const title = warning && tabs().tabById(warning.tab)?.title;
    return warning && title !== undefined ? { warning, title } : undefined;
  };
  return (
    <>
      <Show when={limitOpen()}>
        {(open) => (
          <LimitPopup
            hit={open().hit}
            title={open().title}
            profiles={props.profiles}
            statuses={props.app.setup.statuses}
            onContinue={(account) => {
              const id = open().hit.tab;
              limits().limitDone();
              void limits().continueOn(id, account, true);
            }}
            onNotNow={limits().limitDone}
            crosses={(account) => crosses(open().hit.account, account.id)}
          />
        )}
      </Show>
      <Show when={warningOpen()}>
        {(open) => (
          <LimitPopup
            hit={{ ...open().warning, source: "meter" }}
            used={open().warning.used}
            title={open().title}
            profiles={props.profiles}
            statuses={props.app.setup.statuses}
            onContinue={(account) => {
              const { tab, account: from } = open().warning;
              limits().endWarning(from);
              void limits().continueOn(tab, account, true);
            }}
            onNotNow={() => {
              limits().warnDone(open().warning.account);
            }}
            crosses={(account) => crosses(open().warning.account, account.id)}
          />
        )}
      </Show>
    </>
  );
}
