import { pickFolder, preselectedAccount } from "./accounts";
import { searchArgs } from "./agy";
import type { AppSetup } from "./appSetup";
import { type FoundChat, projectFor, resumeFound, tabWith } from "./chatSearch";
import { tabMoveFolder } from "./environment";
import type { Launch } from "./NewTab";
import { defaultEntry } from "./newTabs";
import { createPrCommand } from "./panelData";
import { onScreen } from "./place";
import type { ProgramChoice } from "./pty";
import type { SidebarState } from "./sidebarState";
import { shellChoice, type Tab, tabFor } from "./tab";
import type { Tabs } from "./tabsState";
import {
  addProject,
  addTab,
  folderName,
  type Project,
  type ProjectId,
  removeProject,
  renameTab,
  setFolders,
} from "./tree";

/** Every way a tab or a project is added: the New tab picker, setup, Find chat and the panel. */
export function createTabLaunch(
  setup: AppSetup,
  sidebar: SidebarState,
  tabs: Tabs,
) {
  const { tree, setTree, select } = tabs;
  const programList = () => setup.programList();

  const openSetupTab = (launch: Tab) => {
    const [next, id] = addTab(
      tree(),
      { projectId: null, parentId: null },
      launch,
    );
    setTree(next);
    tabs.setActive(id);
    setup.setOverPage(setup.page() !== undefined);
    sidebar.setDrawer(false);
  };

  const launch = (projectId: ProjectId, chosen: Launch) => {
    const project = tree().projects.find((p) => p.id === projectId);
    const account =
      setup.profiles()?.accounts.find((a) => a.id === chosen.accountId) ?? null;
    const tab =
      project && tabFor(chosen.choice, { account, cwd: project.folder });
    if (!tab) return;
    const [next, id] = addTab(
      tree(),
      { projectId, parentId: chosen.parentId },
      tab,
    );
    setTree(next);
    tabs.setOpening(undefined);
    select(id);
  };

  // The opens of found chats under way. By chat alone, since the core finds a chat's tab whatever account its copy is on.
  const keyOf = (chat: FoundChat) => `${chat.cli}/${chat.id}`;
  const opens = new Map<string, Promise<void>>();
  /** Settles once no open of this chat is under way: a cancelled one has its tab until it takes it away. */
  const foundSettled = async (chat: FoundChat) => {
    const key = keyOf(chat);
    for (let now = opens.get(key); now; now = opens.get(key)) await now;
  };

  const openNow = async (
    chat: FoundChat,
    folder: string | undefined,
    wanted: () => boolean,
  ) => {
    const has = await tabWith(chat);
    if (!wanted()) return;
    if (has !== null && tabs.tabById(has)) {
      select(has);
      return;
    }
    const program = programList()?.find((p) => p.id === chat.cli);
    const account =
      chat.account === null
        ? null
        : (setup.profiles()?.accounts.find((a) => a.id === chat.account) ??
          null);
    if (chat.account !== null && account === null) {
      throw new Error("its account is no longer set up");
    }
    // It starts out in the chat's own folder, where the core finds its file; a chosen folder comes after the move.
    const own = chat.folder ?? folder;
    const tab = program && tabFor(program, { account, cwd: own ?? null });
    if (!tab || own === undefined)
      throw new Error(
        `${chat.cli === "agy" ? "Antigravity CLI" : "Claude Code"} is not installed`,
      );
    const [withProject, projectId] = projectFor(tree(), folder ?? own);
    const madeProject = !tree().projects.some((p) => p.id === projectId);
    const [added, id] = addTab(withProject, { projectId, parentId: null }, tab);
    tabs.setRun(id, 0);
    // The default name, since a tab's name is saved to disk and the chat's title is transcript text.
    setTree(added);
    const takeAway = () => {
      tabs.discard(id);
      // A project made for this chat goes with it, unless another tab joined it while this one waited.
      const empty = !tree().tabs.some((t) => t.projectId === projectId);
      if (madeProject && empty) setTree(removeProject(tree(), projectId));
    };
    try {
      // The core resumes only a tab it has saved, so the save this change queued goes first.
      await tabs.saved();
      await resumeFound(id, chat.id);
      if (
        chat.cli === "claude" &&
        folder !== undefined &&
        folder !== chat.folder
      ) {
        await tabMoveFolder(id, folder);
        setTree(setFolders(tree(), id, folder, []));
      }
    } catch (error) {
      takeAway();
      throw error;
    }
    if (!wanted()) {
      takeAway();
      return;
    }
    tabs.setRun(id, 1);
    select(id);
  };

  /** Shows a found chat's tab, else resumes it in a new one; `folder` is the project picked for an Antigravity chat, and once `wanted` says no nothing opens. */
  const openFound = async (
    chat: FoundChat,
    folder: string | undefined,
    wanted: () => boolean,
  ) => {
    await foundSettled(chat);
    if (!wanted()) return;
    const key = keyOf(chat);
    const opening = openNow(chat, folder, wanted);
    const over = () => {
      opens.delete(key);
    };
    opens.set(key, opening.then(over, over));
    await opening;
  };

  /** A new Antigravity tab on its own search; a chat picked there becomes the tab's. */
  const searchAgy = (words: string, project: Project) => {
    const program = programList()?.find((p) => p.id === "agy");
    const tab =
      program && tabFor(program, { account: null, cwd: project.folder });
    if (!tab) throw new Error("Antigravity CLI is not installed");
    const place = { projectId: project.id, parentId: null };
    const [next, id] = addTab(tree(), place, tab);
    tabs.askFirstStart(id, searchArgs(words));
    setTree(next);
    select(id);
  };

  // Beside the project's +, else beside the shown tab's row, else centred when the sidebar is a closed drawer.
  const newTabIn = (projectId: ProjectId) => {
    const view = { width: innerWidth, height: innerHeight };
    const anchor = [
      document.querySelector(`[data-new-tab="${String(projectId)}"]`),
      document.querySelector(".tab-row.active"),
    ]
      .map((el) => el?.getBoundingClientRect())
      .find((rect) => rect !== undefined && onScreen(rect, view));
    sidebar.setDrawer(false);
    tabs.setOpening({ projectId, anchor, side: "beside" });
  };

  /** One click: the default program, on the default account, on its own; else the picker, under `button` if given. */
  const openDefault = (projectId: ProjectId, button?: DOMRect) => {
    const profiles = setup.profiles();
    const entry = profiles && defaultEntry(profiles, programList());
    if (!entry) {
      // New tabs ask, or programs are still loading or none is installed, which the picker says.
      if (button) tabs.setOpening({ projectId, anchor: button, side: "below" });
      else newTabIn(projectId);
      return;
    }
    launch(projectId, {
      choice: entry.choice,
      accountId: preselectedAccount(profiles),
      parentId: null,
    });
  };

  const newProject = () => {
    pickFolder(setup.profiles()?.startFolder ?? undefined).then(
      (folder) => {
        if (folder === null) return;
        const [next, id] = addProject(tree(), folder);
        setTree(next);
        setup.showPage(undefined);
        newTabIn(id);
      },
      (error: unknown) => {
        console.error("could not open the folder picker:", error);
      },
    );
  };

  // A new tab in `folder` under the shown tab, on its account; only from a project tab.
  const openBeside = (
    choose: (programs: ProgramChoice[]) => ProgramChoice | undefined,
    folder: string,
    title: string,
    input?: string,
  ) => {
    const from = tabs.shownTab();
    const current = setup.profiles();
    const program = choose(programList() ?? []);
    if (from?.projectId == null || !current || !program) return;
    // An Antigravity or Codex tab has no account to pass on.
    const accountId = from.launch.account?.id ?? preselectedAccount(current);
    const account = current.accounts.find((a) => a.id === accountId) ?? null;
    const tab = tabFor(program, { account, cwd: folder, input });
    if (!tab) return;
    const place = {
      projectId: from.projectId,
      parentId: from.parentId ?? from.id,
    };
    const [next, id] = addTab(tree(), place, tab);
    setTree(renameTab(next, id, title));
    select(id);
  };
  const shellOf = (programs: ProgramChoice[]) => {
    const current = setup.profiles();
    return current && shellChoice(current, programs);
  };

  return {
    openSetupTab,
    launch,
    openFound,
    foundSettled,
    searchAgy,
    // The last shown tab's project, else the last project: where the start page opens a new tab.
    homeProject: () => {
      const id = tabs.active();
      const projectId =
        id === undefined ? undefined : tabs.tabById(id)?.projectId;
      const projects = tree().projects;
      return projects.find((p) => p.id === projectId) ?? projects.at(-1);
    },
    newTabIn,
    openDefault,
    newProject,
    // Typed into a new shell beside the tab, never run: the user reads it and presses Enter.
    createPr: (folder: string, repo: string) => {
      openBeside(shellOf, folder, "Create PR", createPrCommand(repo));
    },
    // A worktree's own tab, named after its folder.
    openTabIn: (folder: string, kind: "shell" | "claude") => {
      openBeside(
        kind === "shell"
          ? shellOf
          : (programs) => programs.find((p) => p.id === "claude"),
        folder,
        folderName(folder),
      );
    },
  };
}

export type TabLaunch = ReturnType<typeof createTabLaunch>;
