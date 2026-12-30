import { For, Show } from "solid-js";

import type { PanelTab } from "./accounts";
import { dropsInto } from "./cardDrag";
import type { PanelState } from "./panelPrefs";
import { useKeys } from "./shortcutKeys";
import { Button } from "./ui/Button";

const TABS = [
  ["project", "Project", "projectCards"],
  ["session", "Session", "sessionCards"],
] as const;

const DOT_SAYS = "This chat has notes or open items";

/** The panel's two tabs, each also where a card is dropped to move there. */
export function PanelTabBar(props: {
  state: PanelState;
  /** The Session tab holds notes or open items of the shown chat. */
  dot: boolean;
}) {
  const keys = useKeys();
  // With Session open its cards say it themselves, and a dot there reads as something unread.
  const dotted = (tab: PanelTab) =>
    tab === "session" && props.dot && props.state.tab() !== tab;
  const about = (tab: PanelTab) => {
    if (tab === "project")
      return "What holds for the project and your accounts";
    return dotted(tab) ? DOT_SAYS : "What belongs to this chat";
  };
  let bar: HTMLDivElement | undefined;
  const show = (tab: PanelTab, focus: boolean) => {
    props.state.showTab(tab);
    if (focus)
      bar?.querySelector<HTMLElement>(`[data-panel-tab="${tab}"]`)?.focus();
  };
  return (
    <div
      class="panel-tabs"
      role="tablist"
      aria-label="Cards"
      ref={(el) => {
        bar = el;
      }}
      onKeyDown={(event) => {
        if (event.altKey || event.ctrlKey || event.metaKey) return;
        if (event.key === "ArrowLeft") show("project", true);
        else if (event.key === "ArrowRight") show("session", true);
        else return;
        event.preventDefault();
      }}
    >
      <For each={TABS}>
        {([tab, name, shortcut]) => (
          <Button
            kind="quiet"
            role="tab"
            class="panel-tab"
            data-panel-tab={tab}
            classList={{ "drop-into": dropsInto(tab, props.state) }}
            aria-selected={props.state.tab() === tab}
            tabIndex={props.state.tab() === tab ? 0 : -1}
            title={keys.hint(about(tab), shortcut)}
            onClick={() => {
              show(tab, false);
            }}
          >
            <span class="panel-tab-name">
              {name}
              <Show when={dotted(tab)}>
                <span class="panel-dot" role="img" aria-label={DOT_SAYS} />
              </Show>
            </span>
          </Button>
        )}
      </For>
    </div>
  );
}
