import { Match, Switch } from "solid-js";

import { createAppModel } from "./appModel";
import { AppSidebar } from "./AppSidebar";
import { Overlays } from "./Overlays";
import { RAIL_WIDTH } from "./sidebarLayout";
import { Stage } from "./Stage";
import { StageBars } from "./StageBars";
import { TopBar } from "./TopBar";

export function App() {
  const app = createAppModel();
  const { setup, sidebar } = app;
  return (
    <Switch>
      <Match when={setup.loadError()}>
        <main class="walkthrough">
          <h1>Cerberus</h1>
          <p class="error">{setup.loadError()}</p>
          <p>
            Start fresh to set up your accounts again. The old file is kept as{" "}
            <code>profiles.json.bad</code>.
          </p>
          <button type="button" onClick={setup.startFresh}>
            Start fresh
          </button>
        </main>
      </Match>
      <Match when={app.tabs.restored() && setup.profiles()}>
        {(loaded) => (
          <div
            class="app"
            classList={{
              drawer: sidebar.drawer(),
              "sidebar-rail": sidebar.railShown(),
              "panel-over": sidebar.panelOver(),
            }}
            style={{
              "--sidebar-width": `${String(
                sidebar.railShown() ? RAIL_WIDTH : sidebar.sidebarWidth.value(),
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
        )}
      </Match>
    </Switch>
  );
}
