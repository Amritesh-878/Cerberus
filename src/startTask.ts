import { invoke } from "@tauri-apps/api/core";

import {
  type Account,
  type AccountId,
  preselectedAccount,
  type Profiles,
} from "./accounts";
import type { LiveState } from "./board";
import type { ProgramChoice } from "./pty";
import { tabFor } from "./tab";
import {
  addTab,
  isPlanner,
  setHandoff,
  type ProjectId,
  type ProjectTasks,
  renameTab,
  type TabId,
  type Tree,
  type TreeTab,
} from "./tree";

export interface TaskFile {
  path: string;
  /** `TASK-025` for `task-025.md`, else the file's name without `.md`. */
  id: string;
  heading: string | null;
  modifiedMs: number;
}

export interface TaskPlan {
  title: string;
  prompt: string;
  cwd: string;
  dirs: string[];
  taskId: string;
  handoffFile: string;
}

export interface WorktreeDefaults {
  folder: string;
  branch: string;
}

/** The programs a task's coder tab can run. */
export type TaskProgram = "claude" | "agy";

/** What the dialog hands back: everything the core needs to open the coder tab. */
export interface TaskChoice {
  taskFile: string;
  program: TaskProgram;
  /** Unused on Antigravity CLI, which has no accounts. */
  accountId: AccountId | null;
  worktree: { folder: string; branch: string; base: string } | null;
  /** The project's prompt as the dialog left it; `null` is the default. */
  template: string | null;
}

export function taskFiles(folder: string): Promise<TaskFile[]> {
  return invoke<TaskFile[]>("task_files", { folder });
}

export function guessTaskFolder(folders: string[]): Promise<string | null> {
  return invoke<string | null>("task_folder", { folders });
}

export function defaultPrompt(): Promise<string> {
  return invoke<string>("task_default_prompt");
}

export function worktreeDefaults(
  projectFolder: string,
  taskFile: string,
): Promise<WorktreeDefaults> {
  return invoke<WorktreeDefaults>("task_worktree_defaults", {
    projectFolder,
    taskFile,
  });
}

export interface Branches {
  /** The repo's default branch, the base a new worktree starts from unless changed. */
  default: string | null;
  names: string[];
}

export function taskBranches(folder: string): Promise<Branches> {
  return invoke<Branches>("task_branches", { folder });
}

/** Runs `git worktree add`; a failure rejects with git's own message. */
export function createWorktree(
  repo: string,
  worktree: { folder: string; branch: string; base: string },
): Promise<void> {
  return invoke("task_worktree", { repo, ...worktree });
}

export function planTask(request: {
  taskFile: string;
  projectFolder: string;
  worktree: [string, string] | null;
  template: string | null;
  plannerTab: string;
}): Promise<TaskPlan> {
  return invoke<TaskPlan>("task_plan", { request });
}

/** The tab a task's coder goes under: the tab itself when it is a planner, else the planner it sits under. */
export function plannerFor(tree: Tree, tab: TreeTab): TreeTab | undefined {
  if (isPlanner(tab)) return tab;
  const parent = tree.tabs.find((t) => t.id === tab.parentId);
  return parent && isPlanner(parent) ? parent : undefined;
}

/** New tabs and tasks start on the one default account, unless the dialog picks another. */
export function taskAccount(profiles: Profiles): AccountId | null {
  return preselectedAccount(profiles);
}

export function withProjectTasks(
  tree: Tree,
  projectId: ProjectId,
  change: Partial<ProjectTasks>,
): Tree {
  const empty: ProjectTasks = { folder: null, prompt: null, account: null };
  return {
    ...tree,
    projects: tree.projects.map((p) =>
      p.id === projectId
        ? { ...p, tasks: { ...empty, ...p.tasks, ...change } }
        : p,
    ),
  };
}

/** The coder tab under `planner`, named for the task, in the plan's folder with the project folder added; it watches for its handoff from `now`. */
export function addCoderTab(
  tree: Tree,
  planner: TreeTab,
  program: ProgramChoice,
  account: Account | null,
  plan: TaskPlan,
  now = Date.now(),
): [Tree, TabId] | undefined {
  const launch = tabFor(program, { account, cwd: plan.cwd });
  if (!launch) return undefined;
  const withDirs = { ...launch, spec: { ...launch.spec, dirs: plan.dirs } };
  const [added, id] = addTab(
    tree,
    { projectId: planner.projectId, parentId: planner.id },
    withDirs,
  );
  const handoff = {
    taskId: plan.taskId,
    file: plan.handoffFile,
    since: now,
    state: "working" as const,
  };
  return [setHandoff(renameTab(added, id, plan.title), id, handoff), id];
}

export interface TaskDeps {
  tree: () => Tree;
  setTree: (tree: Tree) => void;
  profiles: () => Profiles | undefined;
  program: (id: TaskProgram) => ProgramChoice | undefined;
  prefills: Prefills;
  select: (id: TabId) => void;
}

/** Makes the worktree if asked, then the coder sub-tab with its prompt waiting; a failure rejects and opens nothing. */
export async function openTask(
  deps: TaskDeps,
  from: TabId,
  choice: TaskChoice,
): Promise<void> {
  const tab = deps.tree().tabs.find((t) => t.id === from);
  const planner = tab && plannerFor(deps.tree(), tab);
  const project = deps.tree().projects.find((p) => p.id === planner?.projectId);
  if (!planner || !project) throw new Error("The planner tab is gone.");
  const program = deps.program(choice.program);
  if (!program) {
    const name = choice.program === "agy" ? "Antigravity CLI" : "Claude Code";
    throw new Error(`${name} isn't installed.`);
  }
  if (choice.worktree) await createWorktree(project.folder, choice.worktree);
  const plan = await planTask({
    taskFile: choice.taskFile,
    projectFolder: project.folder,
    worktree: choice.worktree && [
      choice.worktree.folder,
      choice.worktree.branch,
    ],
    template: choice.template,
    plannerTab: planner.title,
  });
  const account =
    deps.profiles()?.accounts.find((a) => a.id === choice.accountId) ?? null;
  // Read again, since the tree may have changed while git ran.
  const now = deps.tree().tabs.find((t) => t.id === planner.id);
  const added = now && addCoderTab(deps.tree(), now, program, account, plan);
  if (!added) throw new Error("The planner tab is gone.");
  const [tree, id] = added;
  deps.setTree(tree);
  deps.prefills.set(id, plan.prompt);
  deps.select(id);
}

/** A text waiting for its chat, and what its sender hears about it. */
export interface WaitingLine {
  text: string;
  /** Asked just before it is typed; `false` leaves it out, as it took another road. */
  due?: () => boolean;
  typed?: () => void;
}

/** Prompts waiting for their chat: one is typed the first time the chat reports it is idle, so after any trust prompt. */
export class Prefills {
  private readonly waiting = new Map<TabId, readonly WaitingLine[]>();

  /** Adds a text after any still waiting, so a handoff and a move's `continue` both arrive. */
  set(id: TabId, text: string): void {
    this.add(id, { text });
  }

  add(id: TabId, line: WaitingLine): void {
    this.waiting.set(id, [...(this.waiting.get(id) ?? []), line]);
  }

  has(id: TabId): boolean {
    return this.waiting.has(id);
  }

  drop(id: TabId, line: WaitingLine): void {
    const left = (this.waiting.get(id) ?? []).filter((l) => l !== line);
    if (left.length > 0) this.waiting.set(id, left);
    else this.waiting.delete(id);
  }

  /** Types what waits, never with Enter, once the chat is ready for it. */
  reported(
    id: TabId,
    state: LiveState,
    type: ((text: string) => void) | undefined,
  ): void {
    const lines = this.waiting.get(id);
    if (!lines || state.state !== "idle" || !type) return;
    this.waiting.delete(id);
    const due = lines.filter((line) => line.due?.() ?? true);
    if (due.length === 0) return;
    // The same text asked for twice is typed once.
    type([...new Set(due.map((line) => line.text))].join("\n"));
    for (const line of due) line.typed?.();
  }

  forget(id: TabId): void {
    this.waiting.delete(id);
  }
}
