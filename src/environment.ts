import { invoke } from "@tauri-apps/api/core";
import { batch } from "solid-js";

import { renameTab, setFolders, type TabId, type Tree } from "./tree";

/** A value sets the variable for the tab's next start; `null` removes it. */
export interface EnvEdit {
  name: string;
  value: string | null;
}

/** The core saves no tab with more extra folders than this. */
const MOST_DIRS = 16;

/** Why another extra folder can't be added to a tab with `dirs`, if it can't. */
export function dirsFull(dirs: readonly string[]): string | undefined {
  return dirs.length < MOST_DIRS
    ? undefined
    : `A tab can have ${String(MOST_DIRS)} extra folders. Remove one first.`;
}

/** What the Edit environment dialog saves. */
export interface EnvironmentChange {
  title: string;
  cwd: string | null;
  dirs: string[];
  env: EnvEdit[];
}

/** The tab's variable names; the values stay in the core. */
export function tabEnv(tab: TabId): Promise<string[]> {
  return invoke<string[]>("tab_env", { tab });
}

/** All edits or none; the core refuses bad and managed names. */
export function tabSetEnv(tab: TabId, edits: EnvEdit[]): Promise<string[]> {
  return invoke<string[]>("tab_set_env", { tab, edits });
}

/** Copies a stopped tab's chat to the folder's project, so the next start resumes it there. */
export function tabMoveFolder(tab: TabId, folder: string): Promise<void> {
  return invoke("tab_move_folder", { tab, folder });
}

/** The `/add-dir` line, control characters dropped, so the only Enter is the one the sender adds. */
export function addDirCommand(folder: string): string {
  return `/add-dir ${folder.replace(/\p{Cc}/gu, "")}`;
}

export interface FolderPlan {
  restart: boolean;
  added: string[];
  removed: string[];
}

export function planFolders(
  before: { cwd: string | null; dirs: readonly string[] },
  after: { cwd: string | null; dirs: readonly string[] },
): FolderPlan {
  return {
    restart: before.cwd !== after.cwd,
    added: after.dirs.filter((d) => !before.dirs.includes(d)),
    removed: before.dirs.filter((d) => !after.dirs.includes(d)),
  };
}

export interface EnvironmentDeps {
  tree: () => Tree;
  setTree: (tree: Tree) => void;
  runOf: (id: TabId) => number;
  setRun: (id: TabId, run: number) => void;
  /** Sends `/add-dir <folder>` to the tab's running Claude Code chat once it is idle with an empty input; nothing for a shell or a stopped chat. */
  addDir: (id: TabId, folder: string) => void;
  /** Makes the tab what it was before a chat typed in it that has nothing to resume, as the restart stops that chat. */
  handBack: (id: TabId) => void;
  setAlert: (id: TabId, alert: string | undefined) => void;
}

/** Saves a dialog's change: variables first, so a refusal changes nothing else; a new main folder restarts the tab there. */
export async function applyEnvironment(
  deps: EnvironmentDeps,
  id: TabId,
  change: EnvironmentChange,
): Promise<void> {
  const tab = deps.tree().tabs.find((t) => t.id === id);
  if (!tab) return;
  if (change.env.length > 0) await tabSetEnv(id, change.env);
  const spec = tab.launch.spec;
  const plan = planFolders({ cwd: spec.cwd, dirs: spec.dirs ?? [] }, change);
  deps.setTree(renameTab(deps.tree(), id, change.title));
  if (!plan.restart) {
    deps.setTree(setFolders(deps.tree(), id, change.cwd, change.dirs));
    const first = plan.added[0];
    if (first !== undefined) deps.addDir(id, first);
    return;
  }
  const run = deps.runOf(id);
  batch(() => {
    deps.handBack(id);
    deps.setRun(id, 0);
    deps.setAlert(id, undefined);
  });
  const folder = change.cwd ?? "";
  try {
    await tabMoveFolder(id, folder);
    deps.setTree(setFolders(deps.tree(), id, change.cwd, change.dirs));
  } catch (error) {
    // The folder stays as it was; the extra folders still apply from the next start.
    const now = deps.tree().tabs.find((t) => t.id === id);
    deps.setTree(
      setFolders(deps.tree(), id, now?.launch.spec.cwd ?? null, change.dirs),
    );
    deps.setAlert(id, `Could not move the chat: ${String(error)}`);
  }
  deps.setRun(id, run + 1);
}
