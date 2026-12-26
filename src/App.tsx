import { Match, Show, Switch } from "solid-js";

import { SeveralAccounts } from "./AccountTag";
import { createAppModel } from "./appModel";
import { AppSidebar } from "./AppSidebar";
import { Overlays } from "./Overlays";
import { Bindings } from "./shortcutKeys";
import { RAIL_WIDTH } from "./sidebarLayout";
import { Stage } from "./Stage";
import { StageBars } from "./StageBars";
import { TopBar } from "./TopBar";

export function App() {
  const app = createAppModel();
  const { setup, sidebar } = app;
  return (
    <Bindings.Provider value={app.keys.bindings}>
      <Switch>
        <Match when={setup.loadError()}>
          {(error) => (
            <main class="walkthrough">
              <h1>Cerberus</h1>
              <p class="error">{error().reason}</p>
              <p>{error().help}</p>
              <Show
                when={error().startFresh}
                fallback={
                  <button type="button" onClick={setup.readProfiles}>
                    Try again
                  </button>
                }
              >
                <button type="button" onClick={setup.startFresh}>
                  Start fresh
                </button>
              </Show>
            </main>
          )}
        </Match>
        <Match when={app.tabs.restored() && setup.profiles()}>
          {(loaded) => (
            <SeveralAccounts.Provider
              value={() => loaded().accounts.length > 1}
            >
              <div
                class="app"
                classList={{
                  drawer: sidebar.drawer(),
                  "sidebar-rail": sidebar.railShown(),
                  "panel-over": sidebar.panelOver(),
                }}
                style={{
                  "--sidebar-width": `${String(
                    sidebar.railShown()
                      ? RAIL_WIDTH
                      : sidebar.sidebarWidth.value(),
                  )}px`,
                }}
              >
                <AppSidebar app={app} profiles={loaded()} />
                <section class="main">
                  <TopBar app={app} profiles={loaded()} />
                  <StageBars app={app} profiles={loaded()} />
                  <Stage app={app} profiles={loaded()} />
                </section>
                <Overlays app={app} profiles={loaded()} />
              </div>
            </SeveralAccounts.Provider>
          )}
        </Match>
      </Switch>
    </Bindings.Provider>
  );
}
