import { Show } from "solid-js";

import { crossesOrganization, type Profiles } from "./accounts";
import type { AppModel } from "./appModel";
import { markOf } from "./board";
import { newTabLabel } from "./newTabs";
import { placeProject, placeTab } from "./reorder";
import {
  act as actOnService,
  foldServices,
  moveService,
  openServiceUrl,
  shrinkService,
} from "./services";
import { ServicesRailIcon, ServicesSection } from "./ServicesSection";
import { Sidebar } from "./Sidebar";
import { SidebarEdge } from "./SidebarEdge";
import { SidebarRail } from "./SidebarRail";
import { renameProject, renameTab } from "./tree";

/** The sidebar with its services, or its rail of project icons, wired to the window's state. */
export function AppSidebar(props: { app: AppModel; profiles: Profiles }) {
  const app = () => props.app;
  const tabs = () => props.app.tabs;
  const layout = () => props.app.sidebar;
  const stage = () => props.app.stage;
  const services = () => props.app.stage.services;
  return (
    <>
      <Show when={!layout().railShown()}>
        <SidebarEdge
          width={layout().sidebarWidth.value()}
          onWidth={layout().sidebarWidth.drag}
          onDone={layout().sidebarWidth.save}
        />
      </Show>
      <Sidebar
        locked={app().setup.inSetup()}
        opened={layout().revealed()}
        folds={{ folded: layout().folded, set: layout().setFolded }}
        number={app().tabNumber}
        onCollapse={layout().toggleSidebar}
        tree={tabs().tree()}
        profiles={props.profiles}
        statuses={app().setup.statuses}
        active={tabs().shown()}
        mark={(id) => markOf(tabs().board(), id)}
        running={tabs().isRunning}
        movingTo={(id) => app().limits.moving().get(id)}
        comingBack={(id) => tabs().comingBack().has(id)}
        ended={(id) => tabs().ended().has(id)}
        removed={tabs().onRemoved}
        onContinue={(id, account) => {
          void app().limits.continueOn(id, account);
        }}
        handoffAction={app().tasks.handoffAction}
        handoffWaiting={app().tasks.handoffWaiting}
        startTask={(id) =>
          tabs().tabById(id)?.launch.program === "agy"
            ? app().startTaskFrom(id)
            : undefined
        }
        onResume={app().closing.resume}
        canStartAgain={tabs().programDown}
        onStartAgain={(id) => {
          tabs().startAgain(id);
        }}
        onSelect={tabs().select}
        onClose={app().closing.tab}
        onRename={(id, title) =>
          tabs().setTree(renameTab(tabs().tree(), id, title))
        }
        newTabLabel={newTabLabel(props.profiles, app().setup.programList())}
        onNewTab={(projectId) => {
          app().launch.openDefault(projectId);
        }}
        onPickTab={(projectId, anchor) => {
          layout().setDrawer(false);
          tabs().setOpening({ projectId, anchor, side: "beside" });
        }}
        onRenameProject={(id, name) =>
          tabs().setTree(renameProject(tabs().tree(), id, name))
        }
        onRemoveProject={app().closing.project}
        onNewProject={app().launch.newProject}
        onDragTab={stage().dragTab}
        onPlaceTab={(id, spot) =>
          tabs().setTree(placeTab(tabs().tree(), id, spot))
        }
        onPlaceProject={(id, before) =>
          tabs().setTree(placeProject(tabs().tree(), id, before))
        }
        onAccounts={() => {
          app().setup.showPage("accounts");
          layout().setDrawer(false);
        }}
        settingsActions={app().settingsActions}
        onMenuOpen={app().setSidebarMenu}
        crosses={(from, to) =>
          crossesOrganization(tabs().logins(), from, to.id)
        }
        onSearch={() => {
          app().setFinding(true);
          layout().setDrawer(false);
        }}
        services={
          <ServicesSection
            view={services().view()}
            byChat={services().byChat}
            onFold={(folded) => {
              foldServices(folded).then(services().set, stage().onServiceError);
            }}
            onAdd={() => stage().setServiceForm({})}
            onAct={(id, action) => {
              if (action === "remove" && stage().viewing() === id)
                stage().setViewing(undefined);
              actOnService(action, id).then(
                services().set,
                stage().onServiceError,
              );
            }}
            onOutput={(id) => {
              tabs().split.close();
              stage().setViewing(id);
              layout().setDrawer(false);
            }}
            onEdit={(service) => stage().setServiceForm({ editing: service })}
            onMove={(id, before) => {
              moveService(id, before).then(
                services().set,
                stage().onServiceError,
              );
            }}
            onShrink={(id, small) => {
              shrinkService(id, small).then(
                services().set,
                stage().onServiceError,
              );
            }}
            onOpenUrl={(id) => {
              openServiceUrl(id).catch(stage().onServiceError);
            }}
          />
        }
      />
      <Show when={layout().railShown()}>
        <SidebarRail
          projects={tabs().tree().projects}
          active={tabs().shownTab()?.projectId ?? undefined}
          waiting={(project) =>
            tabs()
              .tree()
              .tabs.some(
                (t) =>
                  t.projectId === project &&
                  markOf(tabs().board(), t.id)?.kind === "waiting",
              )
          }
          onExpand={layout().toggleSidebar}
          onOpenProject={layout().openProject}
          extra={
            <ServicesRailIcon
              view={services().view()}
              onOpen={() => {
                layout().setCollapsed(false);
                if (services().view().folded) {
                  foldServices(false).then(
                    services().set,
                    stage().onServiceError,
                  );
                }
              }}
            />
          }
        />
      </Show>
      <Show when={layout().drawer()}>
        {/* A pointer shortcut only, since the Show tabs button and the sidebar key close it too. */}
        <div
          class="scrim"
          aria-hidden="true"
          onClick={() => layout().setDrawer(false)}
        />
      </Show>
    </>
  );
}
