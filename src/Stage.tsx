import { For, lazy, Match, Show, Switch } from "solid-js";

import { crossesOrganization, type Profiles, savedColor } from "./accounts";
import { AccountsScreen } from "./AccountsScreen";
import { TabIcon } from "./AccountTag";
import type { AppModel } from "./appModel";
import { exited } from "./board";
import { chatSize, resumeFailedText } from "./chatFile";
import { createFileDrop } from "./dropListener";
import { Home } from "./Home";
import { ProgramIcon } from "./icons";
import { RemovedNote } from "./RemovedNote";
import { ServiceOutput } from "./ServiceOutput";
import { act, isOn } from "./services";
import { SplitEdge } from "./SidebarEdge";
import { newTabLabel } from "./newTabs";
import { setupGaps, stepFor } from "./steps";
import { shellAccount, tabKind } from "./tab";
import type { TabAlert } from "./tabsState";
import { TerminalView } from "./Terminal";
import type { TabId, TreeTab } from "./tree";
import { AGY_TRUST_HINT, trustHint } from "./trustPrompt";
import { Walkthrough } from "./Walkthrough";
import { Button } from "./ui/Button";
import { NoteBar } from "./ui/NoteBar";

// CodeMirror loads with the first file opened, so startup stays as small as before.
const FilePane = lazy(() => import("./FilePane"));

// Says why the pane runs nothing while its account is removed or its chat moves.
function TabPane(props: {
  app: AppModel;
  profiles: Profiles;
  id: TabId;
  tab: TreeTab;
}) {
  const tabs = () => props.app.tabs;
  const limits = () => props.app.limits;
  const id = () => props.id;
  const moving = () => limits().moving().get(props.id);
  // Once per folder, so a dismissed hint stays gone while its question is still on screen.
  const hinted = new Set<string>();
  let hint: TabAlert | undefined;
  const hintTrust = (folder: string) => {
    // A start can ask about several folders in turn: the newest question's hint replaces the last, but no other note.
    const showing = tabs().alerts().get(id());
    if (hinted.has(folder) || (showing !== undefined && showing !== hint))
      return;
    hinted.add(folder);
    const open = {
      label: "Open a tab there",
      run: () => {
        tabs().setAlert(id(), undefined);
        props.app.launch.openTabIn(folder, "claude");
      },
    };
    hint = {
      text: trustHint(props.tab.launch.account?.name ?? "This account"),
      // A tab outside every project has nowhere to put a tab beside it.
      action: props.tab.projectId === null ? undefined : open,
    };
    tabs().setAlert(id(), hint);
  };
  // Kept while its question is on screen, so a dismissed hint stays gone.
  let agyHint: TabAlert | undefined;
  const agyTrustAnswered = () => {
    if (agyHint && tabs().alerts().get(id()) === agyHint)
      tabs().setAlert(id(), undefined);
  };
  const hintAgyTrust = (asks: boolean) => {
    if (!asks) {
      agyTrustAnswered();
      agyHint = undefined;
      return;
    }
    if (props.tab.launch.program !== "agy" || agyHint) return;
    if (tabs().alerts().has(id())) return;
    agyHint = { text: AGY_TRUST_HINT };
    tabs().setAlert(id(), agyHint);
  };
  return (
    <Show
      when={!tabs().onRemoved(id()) && tabs().runOf(id()) !== 0}
      fallback={
        <Show
          when={moving()}
          fallback={
            <Show when={tabs().onRemoved(id())}>
              <RemovedNote
                name={shellAccount(props.tab.launch)?.name ?? "This account"}
                chat={props.tab.launch.program === "claude"}
                to={tabs().defaultTarget()}
                accounts={props.profiles.accounts}
                crosses={(to) =>
                  crossesOrganization(
                    tabs().logins(),
                    props.tab.launch.account?.id,
                    to.id,
                  )
                }
                onMove={(to) => {
                  limits().moveRemoved(id(), to);
                }}
              />
            </Show>
          }
        >
          {(to) => <p class="pane-note">Moving to {to()}…</p>}
        </Show>
      }
    >
      <TerminalView
        tab={id()}
        spec={tabs().specOf(props.tab)}
        run={tabs().runOf(id())}
        // A call, not a ternary, because the pane reads it from its exit callback, which has no owner.
        restartLabel={tabs().restartLabelOf(props.tab)}
        onRestart={() => {
          tabs().startAgain(id());
        }}
        paused={limits().moving().has(id())}
        note={`Moving to ${moving() ?? ""}…`}
        kind={tabKind(props.tab.launch.program, tabs().ended().has(id()))}
        imagePasteKey={
          tabs().ended().has(id()) ? null : props.tab.launch.imagePasteKey
        }
        input={props.tab.launch.input}
        active={tabs().shown() === id() || tabs().split.has(id())}
        focused={tabs().shown() === id()}
        onState={(state) => {
          agyTrustAnswered();
          props.app.reportState(id(), state);
        }}
        onExit={() => {
          const at = id();
          tabs().hands.handBack(at);
          tabs().setBoard((b) => exited(b, at));
        }}
        onStartFailed={() => {
          const at = id();
          tabs().markUnstarted(at);
          tabs().setBoard((b) => exited(b, at));
        }}
        onLost={() => {
          const at = id();
          tabs().hands.handBack(at);
          tabs().markLost(at);
          tabs().setBoard((b) => exited(b, at));
        }}
        onResumeFailed={() => {
          const at = id();
          const program = props.tab.launch.label;
          tabs().markResumeFailed(at, resumeFailedText(null, program));
          // The size only adds to the text, so a failed read leaves it without.
          chatSize(at).then(
            (size) => {
              if (tabs().resumeFailure(at) !== undefined)
                tabs().markResumeFailed(at, resumeFailedText(size, program));
            },
            (error: unknown) => {
              console.error("chat size not read:", error);
            },
          );
        }}
        onChatMissing={() => {
          tabs().otherChat(id());
        }}
        onEnded={() => {
          tabs().chatEnded(id());
        }}
        onChat={(chat) => {
          tabs().hands.heard(id(), chat);
        }}
        onAgy={(chat) => {
          tabs().heardAgy(id(), chat);
        }}
        dirs={props.tab.launch.spec.dirs}
        trustHeld={tabs().alerts().has(id())}
        onTrustPrompt={hintTrust}
        onAgyTrustPrompt={hintAgyTrust}
        onTyper={(type) => props.app.inputs.bindTyper(id(), type)}
        onDropper={(drop) => props.app.inputs.bindDropper(id(), drop)}
        onTyping={() => {
          props.app.cacheHints.typed(id());
        }}
        onFocuser={(focus) => props.app.inputs.bindFocuser(id(), focus)}
        onLink={(link) => {
          const tab = id();
          props.app.setLinkMenu({
            ...link,
            focus: () => {
              if (tab === tabs().shown())
                props.app.inputs.focusers.get(tab)?.();
            },
          });
        }}
        onSender={(sender) => props.app.inputs.bindSender(id(), sender)}
      />
    </Show>
  );
}

function StagePage(props: { app: AppModel; profiles: Profiles }) {
  const setup = () => props.app.setup;
  const launch = () => props.app.launch;
  return (
    <Switch
      fallback={
        <Home
          project={launch().homeProject()?.name}
          newTabLabel={newTabLabel(props.profiles, setup().programList())}
          hasProjects={props.app.tabs.tree().projects.length > 0}
          gaps={setupGaps(props.profiles, setup().programList())}
          treeError={props.app.tabs.treeError()}
          treeNotice={props.app.tabs.treeNotice()}
          onNewTab={(button) => {
            const project = launch().homeProject();
            if (project) launch().openDefault(project.id, button);
          }}
          onPickTab={(anchor) => {
            const project = launch().homeProject();
            if (project)
              props.app.tabs.setOpening({
                projectId: project.id,
                anchor,
                side: "below",
              });
          }}
          onNewProject={launch().newProject}
          onSetup={(gap) => {
            setup().setSetupFrom(stepFor(gap));
            setup().showPage("walkthrough");
          }}
        />
      }
    >
      <Match when={setup().page() === "walkthrough"}>
        <Walkthrough
          profiles={props.profiles}
          programs={setup().programList() ?? []}
          programsError={setup().programsError()}
          statuses={setup().statuses}
          start={setup().setupFrom()}
          onProfiles={setup().changed}
          onOpen={launch().openSetupTab}
          onRecheckPrograms={setup().recheckPrograms}
          onFinish={setup().endSetup}
        />
      </Match>
      <Match when={setup().page() === "accounts"}>
        <AccountsScreen
          profiles={props.profiles}
          programs={setup().programList() ?? []}
          statuses={setup().statuses}
          alerts={setup().alertsSetting.on()}
          onAlerts={setup().alertsSetting.save}
          onProfiles={setup().changed}
          onOpen={launch().openSetupTab}
          onMoveTabs={props.app.limits.moveTabsOff}
          updates={props.app.updates}
          onShortcuts={props.app.settingsActions.shortcuts}
          onClose={() => {
            setup().showPage(undefined);
          }}
        />
      </Match>
    </Switch>
  );
}

/** The started tabs' panes, what shows beside them, and the page over them. */
export function Stage(props: { app: AppModel; profiles: Profiles }) {
  const tabs = () => props.app.tabs;
  const stage = () => props.app.stage;
  const splitShare = () => props.app.sidebar.splitShare;
  const inputs = () => props.app.inputs;
  const fileOver = createFileDrop({
    // A pane paused for a move has no program to type into until it lands.
    accepts: (id) =>
      inputs().droppers.has(id) && !props.app.limits.moving().has(id),
    drop: (id, paths) => {
      // The other half of a split takes the keyboard, as a click on it does.
      if (tabs().shown() !== id) tabs().select(id);
      if (props.app.heldByQuestion(id)) return;
      inputs().droppers.get(id)?.(paths);
    },
  });
  return (
    <div
      class="stage"
      ref={(el) => {
        props.app.stage.setStage(el);
      }}
      style={{ "--split-share": `${String(splitShare().value() / 10)}%` }}
    >
      <For each={tabs().startedIds()}>
        {(id) => (
          <Show when={tabs().tabById(id)}>
            {(tab) => (
              <div
                class="tab-view"
                data-tab={id}
                classList={{
                  "file-over": fileOver() === id,
                  shown: tabs().shown() === id || tabs().split.has(id),
                  "split-left":
                    tabs().split.side(id) === "left" ||
                    (stage().beside() && tabs().shown() === id),
                  "split-right": tabs().split.side(id) === "right",
                }}
                onPointerDown={() => {
                  if (tabs().split.has(id) && tabs().shown() !== id)
                    tabs().select(id);
                }}
              >
                <TabPane
                  app={props.app}
                  profiles={props.profiles}
                  id={id}
                  tab={tab()}
                />
              </div>
            )}
          </Show>
        )}
      </For>
      <Show when={stage().viewedKey()} keyed>
        {(key) => (
          <div
            class="tab-view shown service-view"
            classList={{ "split-right": stage().beside() }}
          >
            <NoteBar
              class="service-bar"
              cut
              text={<>{stage().viewed()?.name} output</>}
            >
              <Button
                size="small"
                onClick={() => {
                  stage().setViewing(undefined);
                }}
              >
                Close
              </Button>
            </NoteBar>
            <ServiceOutput
              service={Number(key)}
              name={stage().viewed()?.name ?? ""}
              on={isOn(stage().viewed()?.phase ?? "stopped")}
              problem={stage().viewed()?.problem ?? null}
              onLink={props.app.setLinkMenu}
              onStart={() => {
                act("start", Number(key)).then(
                  stage().services.set,
                  stage().onServiceError,
                );
              }}
            />
          </div>
        )}
      </Show>
      <Show when={stage().fileShown()}>
        {(file) => (
          <div
            class="tab-view shown service-view file-view"
            classList={{ "split-right": stage().beside() }}
          >
            <FilePane
              tab={file().tab}
              path={file().path}
              windowPlace={tabs().windowPlace}
              outputs={
                props.app.live().tabs.find((t) => t.tab === file().tab)
                  ?.outputs ?? []
              }
              onOpen={(path) => {
                stage().setFileOpen({ tab: file().tab, path });
              }}
              onClose={() => {
                stage().setFileOpen(undefined);
              }}
            />
          </div>
        )}
      </Show>
      <Show when={tabs().split.showing() || stage().beside()}>
        <SplitEdge
          width={splitShare().value()}
          area={stage().stageArea}
          onWidth={splitShare().drag}
          onDone={splitShare().save}
        />
      </Show>
      <Show when={stage().ghost()}>
        {(at) => {
          const launch = () => tabs().tabById(at().id)?.launch;
          const program = () =>
            tabs().ended().has(at().id) ? "shell" : (launch()?.program ?? "");
          const account = () => {
            const id = launch()?.account?.id;
            return id === undefined
              ? undefined
              : { id, color: savedColor(props.profiles, id) };
          };
          return (
            <div
              class="drag-ghost"
              aria-hidden="true"
              style={{
                transform: `translate(${String(at().x + 14)}px, ${String(at().y + 10)}px)`,
              }}
            >
              <TabIcon account={account()} faint={program() !== "claude"}>
                <ProgramIcon program={program()} size={13} />
              </TabIcon>
              <span>{tabs().titleOf(at().id)}</span>
            </div>
          );
        }}
      </Show>
      <Show when={stage().dropping()}>
        {(over) => (
          <div
            class="split-drop"
            classList={{
              over: over().side !== undefined,
              left: over().side === "left",
            }}
          >
            <span>Show side by side</span>
          </div>
        )}
      </Show>
      <Show
        when={
          props.app.setup.page() !== undefined || tabs().shown() === undefined
        }
      >
        <div class="page" hidden={tabs().shown() !== undefined}>
          <StagePage app={props.app} profiles={props.profiles} />
        </div>
      </Show>
    </div>
  );
}
