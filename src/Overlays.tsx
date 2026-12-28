import { createMemo, createSignal, Show, untrack } from "solid-js";

import { accountState, crossesOrganization, type Profiles } from "./accounts";
import type { AppModel } from "./appModel";
import { Approvals } from "./Approvals";
import { continueTargets } from "./carry";
import { ChecklistDialog } from "./ChecklistDialog";
import { CloseAsk } from "./CloseAsk";
import { EnvironmentDialog } from "./EnvironmentDialog";
import { FindChat } from "./FindChat";
import { LinkMenu } from "./LinkMenu";
import { LimitLayer } from "./LimitLayer";
import { decideService } from "./messaging";
import { NewTab } from "./NewTab";
import { NoticePopup } from "./NoticePopup";
import { Panel } from "./Panel";
import { cleanMergedNow } from "./panelData";
import { addService, updateService } from "./services";
import { ServiceApproval } from "./ServiceApproval";
import { ServiceForm } from "./ServiceForm";
import { ShortcutsSheet } from "./ShortcutsSheet";
import { openTask, withProjectTasks } from "./startTask";
import { installed } from "./tab";
import { menuAccount, TabMenu } from "./TabMenu";
import { TaskDialog } from "./TaskDialog";
import { planners, shownFirst, shownTitle } from "./tree";
import { UpdateCard } from "./UpdateCard";
import { openLink } from "./updates";

// The shown tab's account menu, kept open on the tab it opened for.
function PillMenu(props: { app: AppModel; profiles: Profiles }) {
  const app = () => props.app;
  const tabs = () => props.app.tabs;
  const open = () => {
    const menu = app().pillMenu();
    return menu !== undefined && tabs().tabById(menu.tab) !== undefined
      ? menu
      : undefined;
  };
  return (
    <Show when={open()} keyed>
      {(menu) => {
        const first = untrack(() => tabs().tabById(menu.tab));
        if (first === undefined) return undefined;
        // Never throws, because a read left over from the update that closes the menu sees the tab as it last was.
        let last = first;
        const tab = () => (last = tabs().tabById(menu.tab) ?? last);
        const closed = () => {
          app().setPillMenu(undefined);
        };
        return (
          <TabMenu
            title={shownTitle(tab())}
            chosen={menu.chosen}
            account={menuAccount(
              props.profiles.accounts.find(
                (a) => a.id === tab().launch.account?.id,
              ) ?? tab().launch.account,
              props.profiles,
              (id) =>
                accountState(props.profiles, app().setup.statuses.get(id), id),
            )}
            targets={continueTargets(
              tab(),
              props.profiles.accounts,
              app().setup.statuses.get,
            )}
            running={tabs().isRunning(menu.tab)}
            busy={
              app().limits.moving().has(menu.tab) ||
              tabs().comingBack().has(menu.tab)
            }
            // A call, not `a && b`, because Solid wraps a logical prop in a memo and one read from a click handler has no owner.
            ended={tabs().endedHere(menu.tab)}
            at={menu.at}
            onContinue={(account) => {
              closed();
              void app().limits.continueOn(menu.tab, account);
            }}
            onResume={() => {
              closed();
              app().closing.resume(menu.tab);
            }}
            startable={tabs().programDown(menu.tab)}
            onStartAgain={() => {
              closed();
              tabs().startAgain(menu.tab);
            }}
            handoff={app().tasks.handoffAction(menu.tab)}
            onStartTask={app().startTaskFrom(menu.tab)}
            onAccounts={() => {
              closed();
              app().setup.showPage("accounts");
            }}
            crosses={(account) =>
              crossesOrganization(
                tabs().logins(),
                tab().launch.account?.id,
                account.id,
              )
            }
            onDismiss={closed}
          />
        );
      }}
    </Show>
  );
}

// Closed first, so the tab has the keyboard back before the link opens.
function TerminalLinkMenu(props: { app: AppModel }) {
  const closed = () => {
    const tab = props.app.linkMenu()?.tab;
    props.app.setLinkMenu(undefined);
    if (tab !== undefined && tab === props.app.tabs.shown())
      props.app.inputs.focusers.get(tab)?.();
  };
  return (
    <Show when={props.app.linkMenu()}>
      {(link) => (
        <LinkMenu
          link={link()}
          onCopy={(url) => {
            closed();
            navigator.clipboard.writeText(url).catch((error: unknown) => {
              console.error("copy failed:", error);
            });
          }}
          onOpen={(url) => {
            closed();
            openLink(url).catch((error: unknown) => {
              console.error("link not opened:", error);
            });
          }}
          onDismiss={closed}
        />
      )}
    </Show>
  );
}

/** The panel, and every dialog, popup and menu over the window. */
export function Overlays(props: { app: AppModel; profiles: Profiles }) {
  const app = () => props.app;
  const tabs = () => props.app.tabs;
  const setup = () => props.app.setup;
  const tasks = () => props.app.tasks;
  const shells = () =>
    (setup().programList() ?? []).filter(
      (p) => p.isShell && p.program !== null,
    );
  // As the core picks it: the first installed one when the setting's is gone.
  const usualShell = () =>
    (shells().find((s) => s.id === props.profiles.shell) ?? shells().at(0))
      ?.label;
  const [serviceShown, setServiceShown] = createSignal(false);
  // By its id, so another change of the bridge leaves the popup and its edits as they are.
  const serviceAsked = createMemo(() => app().messaging.services().at(0)?.id);
  const editingTab = () => {
    const id = app().editing();
    return id === undefined ? undefined : tabs().tabById(id);
  };
  const taskOpen = () => {
    const id = tasks().startingTask();
    const tab = id === undefined ? undefined : tabs().tabById(id);
    const project = tabs()
      .tree()
      .projects.find((p) => p.id === tab?.projectId);
    return tab && project && { tab, project };
  };
  return (
    <>
      <UpdateCard updates={app().updates} />
      <Show when={setup().panel.open() && !setup().inSetup()}>
        <Panel
          tab={tabs().shownTab()}
          overlay={app().sidebar.panelOver()}
          onClose={setup().panel.toggle}
          profiles={props.profiles}
          statuses={setup().statuses}
          state={setup().panel}
          canType={app().chatShown() !== undefined}
          onCreatePr={app().launch.createPr}
          onOpenTab={app().launch.openTabIn}
          onAddFolder={app().addFolder}
          tabTitle={tabs().titleOf}
          cleanMerged={() => {
            const project = tabs().shownProject();
            return project && (project.tasks?.cleanMerged ?? false);
          }}
          onCleanMerged={(on) => {
            const project = tabs().shownProject();
            if (!project) return Promise.resolve();
            tabs().setTree(
              withProjectTasks(tabs().tree(), project.id, { cleanMerged: on }),
            );
            return on ? cleanMergedNow(project.id) : Promise.resolve();
          }}
          onType={app().typeIntoChat}
          links={app().messaging.snapshot()}
          windowFocused={tabs().windowFocused()}
          live={app().live()}
          openedFile={app().stage.fileShown()?.path}
          onOpenFile={app().stage.openFile}
          onEditEnvironment={() => {
            const id = tabs().shown();
            if (id !== undefined && !app().environmentBusy(id))
              app().setEditing(id);
          }}
          checklist={app().checklistRow()}
          onOpenChecklist={() => {
            const id = tabs().shown();
            // An item added before the closed tab's list arrives could leave that one no room.
            if (id !== undefined && !tabs().comingBack().has(id))
              app().setChecklistOpen(id);
          }}
          onStartTask={(() => {
            const id = tabs().shown();
            return id !== undefined && tasks().canStartTask(id)
              ? () => {
                  // Its planner may yet not come back, or turn out to be another tab.
                  if (!tabs().comingBack().has(id)) tasks().setStartingTask(id);
                }
              : undefined;
          })()}
        />
      </Show>
      <Show when={editingTab()}>
        {(tab) => (
          <EnvironmentDialog
            tab={tab()}
            chatRunning={
              tab().launch.program === "claude" && tabs().isRunning(tab().id)
            }
            onSave={(change) => app().saveEnvironment(tab().id, change)}
            onClose={() => {
              app().setEditing(undefined);
            }}
          />
        )}
      </Show>
      <Show when={app().checklistOpen()} keyed>
        {(id) => (
          <ChecklistDialog
            tab={id}
            list={app().checklists.list(id)}
            items={app().checklists.items(id)}
            show={app().checklists.show()}
            onShow={app().checklists.setShow}
            label={app().checklists.label(id)}
            onLabel={(label) => {
              app().checklists.setLabel(id, label);
            }}
            notice={app().checklists.notice()}
            off={app().checklists.off()}
            onClose={() => {
              app().setChecklistOpen(undefined);
            }}
          />
        )}
      </Show>
      <Show when={taskOpen()}>
        {(open) => (
          <TaskDialog
            tab={open().tab}
            project={open().project}
            profiles={props.profiles}
            agy={installed(setup().programList() ?? [], "agy") !== undefined}
            onOpen={(choice) =>
              openTask(
                {
                  tree: tabs().tree,
                  setTree: tabs().setTree,
                  profiles: () => props.profiles,
                  program: (id) => installed(setup().programList() ?? [], id),
                  prefills: app().prefills,
                  select: tabs().select,
                },
                open().tab.id,
                choice,
              )
            }
            onTasks={(change) => {
              tabs().setTree(
                withProjectTasks(tabs().tree(), open().project.id, change),
              );
            }}
            onClose={() => {
              tasks().setStartingTask(undefined);
            }}
          />
        )}
      </Show>
      <LimitLayer app={props.app} profiles={props.profiles} />
      <Show when={tasks().handoffFailed()}>
        {(reason) => (
          <NoticePopup
            title="Could not send the handoff"
            message={`${reason()}.`}
            onClose={() => {
              tasks().setHandoffFailed(undefined);
            }}
          />
        )}
      </Show>
      <Show when={app().limits.moveFailed()}>
        {(failed) => (
          <NoticePopup
            title={`Couldn't move to ${failed().account}`}
            message={`${failed().reason}. The chat stays where it was.`}
            onClose={() => {
              app().limits.setMoveFailed(undefined);
            }}
          />
        )}
      </Show>
      <Show when={app().reopenFailed()}>
        {(why) => (
          <NoticePopup
            title="Couldn't bring the tab back"
            message={why()}
            onClose={() => {
              app().reopening.setFailed(undefined);
            }}
          />
        )}
      </Show>
      <Show when={app().finding()}>
        <FindChat
          profiles={props.profiles}
          onOpen={app().launch.openFound}
          settled={app().launch.foundSettled}
          projects={shownFirst(
            tabs().tree().projects,
            app().launch.homeProject()?.id,
          )}
          tabs={tabs()
            .tree()
            .tabs.map((tab) => ({
              id: tab.id,
              title: shownTitle(tab),
              project:
                tabs()
                  .tree()
                  .projects.find((p) => p.id === tab.projectId)?.name ??
                "Setup",
              folder: tab.launch.spec.cwd,
              account: tab.launch.account
                ? tabs().tabName(tab.id).account
                : null,
              accountId: tab.launch.account?.id ?? null,
              // An ended chat's tab runs the shell, as its sidebar icon shows.
              program: tabs().ended().has(tab.id)
                ? "shell"
                : tab.launch.program,
            }))}
          onSwitch={(id) => {
            app().setFinding(false);
            tabs().select(id);
          }}
          onClose={() => app().setFinding(false)}
        />
      </Show>
      <Show when={app().stage.serviceForm()}>
        {(form) => (
          <ServiceForm
            editing={form().editing}
            shells={shells()}
            onSave={(draft) => {
              const editing = form().editing;
              return (
                editing ? updateService(editing.id, draft) : addService(draft)
              ).then((view) => {
                app().stage.services.set(view);
              });
            }}
            onClose={() => {
              app().stage.setServiceForm(undefined);
            }}
          />
        )}
      </Show>
      <Show when={app().sheet()}>
        <ShortcutsSheet
          keys={app().keys}
          onClose={() => app().setSheet(false)}
        />
      </Show>
      <Approvals
        pending={app().messaging.pending()}
        senderGone={app().messaging.senderGone()}
        name={tabs().tabName}
        decide={tasks().popup.decide}
        typeIn={tasks().popup.typeIn}
        discard={tasks().popup.discard}
        onApproved={(from, to) => {
          // Delivery can take seconds, and either tab may have closed meanwhile.
          if (!tabs().tabById(from) || !tabs().tabById(to)) return;
          tabs().split.open(from, to);
          // The target, since a typed-in message waits there for Enter.
          tabs().select(to);
        }}
        held={serviceShown()}
        next={
          <Show when={serviceAsked()} keyed>
            {(id) => {
              const first = untrack(() => app().messaging.services().at(0));
              return (
                first && (
                  <ServiceApproval
                    ask={first}
                    saving={app().messaging.services().at(0)?.busy ?? false}
                    waiting={app().messaging.services().length}
                    name={tabs().tabName(first.tab)}
                    shells={shells()}
                    usualShell={usualShell()}
                    decide={(verdict) => decideService(id, verdict)}
                    onShown={setServiceShown}
                  />
                )
              );
            }}
          </Show>
        }
      />
      <TerminalLinkMenu app={props.app} />
      <PillMenu app={props.app} profiles={props.profiles} />
      <Show when={tabs().opening()}>
        {(open) => (
          <Show
            when={tabs()
              .tree()
              .projects.find((p) => p.id === open().projectId)}
          >
            {(project) => (
              <NewTab
                project={project()}
                projects={tabs().tree().projects}
                planners={(id) => planners(tabs().tree(), id)}
                profiles={props.profiles}
                programs={setup().programList()}
                programsError={setup().programsError()}
                statuses={setup().statuses}
                anchor={open().anchor}
                side={open().side}
                onLaunch={app().launch.launch}
                onDismiss={() => {
                  tabs().setOpening(undefined);
                }}
              />
            )}
          </Show>
        )}
      </Show>
      <Show when={app().closing.question()} keyed>
        {(asked) => (
          <CloseAsk
            asked={asked}
            project={(() => {
              const { what } = asked;
              return what.kind === "project"
                ? tabs()
                    .tree()
                    .projects.find((p) => p.id === what.id)?.name
                : undefined;
            })()}
            place={(id) => tabs().tabName(id).place}
            onShown={() => {
              const { what } = asked;
              if (what.kind === "window") app().closing.windowAsked(what.check);
            }}
            onEnd={app().closing.end}
            onKeep={app().closing.keep}
          />
        )}
      </Show>
    </>
  );
}
