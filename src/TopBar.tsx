import { shownTitle } from "./tree";
import { For, Show } from "solid-js";

import { type Profiles, savedColor, statusText } from "./accounts";
import { AccountTag } from "./AccountTag";
import type { AppModel } from "./appModel";
import { MenuIcon, PanelIcon } from "./icons";
import { noteText } from "./messaging";

/** The bar over the stage: where the shown tab sits, what failed to save, its account and the panel button. */
export function TopBar(props: { app: AppModel; profiles: Profiles }) {
  const app = () => props.app;
  const tabs = () => props.app.tabs;
  const layout = () => props.app.sidebar;
  const accountName = () => {
    const launched = tabs().shownTab()?.launch.account;
    const saved = props.profiles.accounts.find((a) => a.id === launched?.id);
    return saved?.name ?? launched?.name ?? "";
  };
  // Each saved setting that failed, with the words its badge shows.
  const saveErrors = () => [
    { error: tabs().saveError(), label: "Tabs not saved" },
    { error: layout().sidebarWidth.error(), label: "Sidebar width not saved" },
    { error: layout().splitShare.error(), label: "Split not saved" },
    { error: app().setup.panel.error(), label: "Panel not saved" },
    {
      error: app().setup.alertsSetting.error(),
      label: "Alerts setting not saved",
    },
  ];
  return (
    <header class="bar">
      <button
        type="button"
        class="icon-button menu-button"
        aria-label="Show tabs"
        aria-expanded={layout().drawer()}
        onClick={() => layout().setDrawer((open) => !open)}
      >
        <MenuIcon />
      </button>
      <Show
        when={tabs().shownTab()}
        fallback={
          <span class="crumb-title">
            {app().setup.page() === "accounts"
              ? "Accounts"
              : app().setup.page() === "walkthrough"
                ? "Setup"
                : "Cerberus"}
          </span>
        }
      >
        {(tab) => (
          <>
            <span class="crumb">
              {tabs()
                .tree()
                .projects.find((p) => p.id === tab().projectId)?.name ??
                "Setup"}
              {" / "}
              <Show when={tab().parentId}>
                {(parentId) => <>{tabs().titleOf(parentId())} / </>}
              </Show>
            </span>
            <span class="crumb-title">{shownTitle(tab())}</span>
          </>
        )}
      </Show>
      <span class="spacer" />
      <For each={saveErrors()}>
        {(failed) => (
          <Show when={failed.error}>
            {(error) => (
              <span class="save-error" role="status" title={error()}>
                {failed.label}
              </span>
            )}
          </Show>
        )}
      </For>
      <Show when={app().updates.note()}>
        {(note) => (
          <button
            type="button"
            class="update-note"
            title="Show the update in Accounts"
            onClick={app().updates.review}
          >
            {note()}
          </button>
        )}
      </Show>
      <Show when={app().tasks.readyHandoff()}>
        {(id) => (
          <button
            type="button"
            class="handoff-ready"
            title="Tells the planner where the handoff is. You send it."
            onClick={() => {
              const file = tabs().tabById(id())?.handoff?.file;
              if (file !== undefined) app().tasks.sendHandoff(id(), file);
            }}
          >
            <span class="handoff-ready-state">Handoff ready · </span>
            Send to planner
          </button>
        )}
      </Show>
      <Show when={app().messaging.readBy(tabs().shown())}>
        {(line) => (
          <span class="messages-note" role="status">
            {line()}
          </span>
        )}
      </Show>
      <Show when={app().messaging.note(tabs().shown())}>
        {(note) => (
          <span
            class="messages-note"
            role="status"
            title={noteText(note()).title}
          >
            {noteText(note()).label}
          </span>
        )}
      </Show>
      <Show when={tabs().shownTab()?.launch.account}>
        {(account) => (
          <button
            type="button"
            class="account-pill"
            title={statusText(app().setup.statuses.get(account().id))}
            aria-haspopup="menu"
            aria-expanded={app().pillMenu() !== undefined}
            onClick={(event) => {
              const box = event.currentTarget.getBoundingClientRect();
              const id = tabs().shown();
              if (id !== undefined)
                app().setPillMenu({
                  at: { x: box.left, y: box.bottom },
                  tab: id,
                });
            }}
          >
            <AccountTag
              name={accountName()}
              id={account().id}
              color={savedColor(props.profiles, account().id)}
            />
            {accountName()}
          </button>
        )}
      </Show>
      <Show when={!app().setup.inSetup()}>
        <button
          type="button"
          class="icon-button"
          aria-label="Right panel"
          aria-pressed={app().setup.panel.open()}
          title="Right panel"
          onClick={() => {
            app().setup.panel.toggle();
          }}
        >
          <PanelIcon />
        </button>
      </Show>
    </header>
  );
}
