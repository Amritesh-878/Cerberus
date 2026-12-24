import { createResource, For, Show } from "solid-js";

import type { Profiles } from "./accounts";
import type { AppModel } from "./appModel";
import { markOf } from "./board";
import { tabHasChat } from "./carry";
import { newChat } from "./chatFile";
import { ExitBar } from "./ExitBar";
import { HandNote } from "./HandNote";
import { AgyBanner, LiveBanner } from "./LiveBanner";
import { SignInBar } from "./SignIn";
import type { TabId } from "./tree";

/** The notes over the shown tab: a stopped program, a sign-in, an alert, the cache hint, warnings, a split. */
export function StageBars(props: { app: AppModel; profiles: Profiles }) {
  const app = () => props.app;
  const tabs = () => props.app.tabs;
  const limits = () => props.app.limits;
  const alert = () => {
    const id = tabs().shown();
    return id === undefined ? undefined : tabs().alerts().get(id);
  };
  // Only a tab with no chat of its own, such as one from before chats were saved: the folder's newest may be another tab's.
  const [noAgyChat] = createResource(
    () => {
      const tab = tabs().stoppedTab();
      return tab?.launch.program === "agy" && !tabs().ended().has(tab.id)
        ? tab.id
        : undefined;
    },
    (id) =>
      tabHasChat(id).then(
        (has) => (has ? undefined : id),
        () => undefined,
      ),
  );
  // A lookup under way still holds the last answer, which may be about another stop.
  const mayContinue = (id: TabId) =>
    !tabs().ended().has(id) &&
    noAgyChat.state === "ready" &&
    noAgyChat() === id;
  const loginChange = () => {
    const account = tabs().shownTab()?.launch.account;
    if (!account) return undefined;
    const text = app().logins.changes().get(account.id);
    return text === undefined ? undefined : { account: account.id, text };
  };
  const cacheHint = () => {
    const id = tabs().shown();
    const shownLive = app()
      .live()
      .tabs.find((t) => t.tab === id);
    return app().cacheHints.hint(
      id,
      shownLive?.contextTokens,
      shownLive?.cacheExpiresAt,
    );
  };
  return (
    <>
      <Show when={tabs().stoppedTab()}>
        {(tab) => (
          <ExitBar
            label={tabs().restartLabelOf(tab())}
            lost={tabs().programLost(tab().id)}
            unstarted={tabs().neverStarted(tab().id)}
            canContinue={mayContinue(tab().id)}
            failed={tabs().resumeFailure(tab().id)}
            agy={tab().launch.program === "agy"}
            onNewChat={() => {
              const id = tab().id;
              newChat(id).then(
                () => {
                  tabs().startAgain(id);
                },
                (error: unknown) => {
                  tabs().setAlert(
                    id,
                    `Could not start a new chat: ${String(error)}`,
                  );
                },
              );
            }}
            onStart={(args) => {
              tabs().startAgain(tab().id, args);
            }}
          />
        )}
      </Show>
      <For each={tabs().signInTabs()}>
        {(tab) => (
          <Show when={tab.launch.account}>
            {(account) => (
              <SignInBar
                account={account()}
                shown={tabs().shown() === tab.id}
                onDone={(login) => {
                  // Before the close, so the watcher never reads a later login as this one.
                  if (login) app().logins.confirmed(account().id, login);
                  tabs().close(tab.id);
                }}
              />
            )}
          </Show>
        )}
      </For>
      <Show when={alert()}>
        {(shownAlert) => (
          <div class="tab-alert" role="alert">
            <span>{shownAlert().text}</span>
            <span class="spacer" />
            <Show when={shownAlert().action}>
              {(action) => (
                <button
                  type="button"
                  class="go"
                  onClick={() => {
                    action().run();
                  }}
                >
                  {action().label}
                </button>
              )}
            </Show>
            <button
              type="button"
              onClick={() => {
                const id = tabs().shown();
                if (id !== undefined) tabs().setAlert(id, undefined);
              }}
            >
              Dismiss
            </button>
          </div>
        )}
      </Show>
      <Show when={loginChange()}>
        {(change) => (
          <div class="tab-alert login-change" role="alert">
            <span>{change().text}</span>
            <span class="spacer" />
            <button
              type="button"
              onClick={() => {
                app().logins.dismiss(change().account);
              }}
            >
              Dismiss
            </button>
          </div>
        )}
      </Show>
      <Show when={cacheHint()}>
        {(hint) => (
          <div class="tab-alert cache-hint" role="status">
            <span>{hint()}</span>
            <span class="spacer" />
            <button
              type="button"
              title="Types /compact into the chat's input. You press Enter."
              onClick={() => {
                const id = tabs().shown();
                if (id !== undefined) app().typeCompact(id);
              }}
            >
              Type /compact
            </button>
          </div>
        )}
      </Show>
      <LiveBanner
        warnings={app()
          .live()
          .warnings.filter((w) => w.account !== limits().warnShown()?.account)}
        profiles={props.profiles}
        showable={(warning) => {
          // A full window's popup is the limit popup, told once; a moved tab no longer uses the account.
          const tab = tabs().tabById(warning.tab);
          return warning.used < 100 &&
            tab?.launch.account?.id === warning.account
            ? tab.title
            : undefined;
        }}
        onShow={(warning) => {
          limits().waitWarning(warning);
          tabs().select(warning.tab);
        }}
        onDismiss={limits().endWarning}
      />
      <AgyBanner warning={app().live().agyWarning} />
      <Show when={tabs().handBarShown()} keyed>
        {(id) => (
          <HandNote
            working={markOf(tabs().board(), id)?.kind === "working"}
            onReopen={() => {
              tabs().hands.reopen(id);
            }}
          />
        )}
      </Show>
      <Show when={tabs().split.showing()}>
        {(pair) => (
          <div class="split-bar">
            <span class="split-title">
              {tabs().tabName(pair()[0]).place} and{" "}
              {tabs().tabName(pair()[1]).place}
            </span>
            <span class="spacer" />
            <button
              type="button"
              class="secondary icon-only"
              aria-label="Swap sides"
              title="Swap sides"
              onClick={() => {
                tabs().split.swap();
              }}
            >
              ⇄
            </button>
            <button
              type="button"
              class="secondary"
              onClick={() => {
                tabs().split.close();
              }}
            >
              Close split
            </button>
          </div>
        )}
      </Show>
    </>
  );
}
