import { invoke } from "@tauri-apps/api/core";

import type { AccountId } from "./accounts";

/** Where a repo's PRs come from: the GitHub repo of the remote its branch pushes to, or why there is none. */
export type Pulls =
  | {
      kind: "github";
      /** `owner/name`, which every `gh` command names. */
      repo: string;
      /** What each PR row shows before its number: the folder's name, or `owner/name` when that differs. */
      label: string;
    }
  | { kind: "noRemote"; remote: string }
  | { kind: "notGitHub"; remote: string }
  /** The branch only tracks a remote other than origin, such as a scaffold's `template`. */
  | { kind: "tracks"; remote: string; repo: string | null };

export type Changes =
  | { kind: "noGit" }
  | { kind: "notRepo" }
  | {
      kind: "repo";
      /** The repo folder's name. */
      name: string;
      /** The repo's top folder, so folders in one repo show it once. */
      root: string;
      /** `null` when HEAD is detached, and `commit` names it. */
      branch: string | null;
      commit: string | null;
      /** What the counts are against, such as `origin/main`; `null` counts uncommitted work only. */
      base: string | null;
      added: number;
      removed: number;
      /** Whether `gh` is installed for Create PR. */
      gh: boolean;
      pulls: Pulls;
      /** Whether VS Code was found for Open in VS Code. */
      vscode: boolean;
    };

export interface PrRow {
  number: number;
  title: string;
  state: "draft" | "open" | "merged" | "closed";
  /** `owner/repo#n`, which a dismissal is saved under. */
  key: string;
  /** Changes whenever the PR does, so a dismissed one comes back. */
  updated: string;
}

/** A repo the shown chat wrote into, found by the core from its own reports. */
export interface Written {
  /** The repo's folder in the platform's own form, as Add to the tab saves it. */
  folder: string;
  changes: Changes;
}

/** Why the core leaves a worktree in place. */
export type Refusal =
  | "main"
  | "locked"
  | "dirty"
  | "unnamed"
  | "unread"
  | "inUse"
  | "service"
  | "project"
  | "unknown"
  | "failed"
  | "emptied"
  | "partly"
  | "moved"
  | "ignored"
  | "noTabs";

/** What uses a worktree: its folder, or one below it. */
export interface WorktreeUsers {
  /** Tabs whose folder or added folder is inside it. */
  tabs: number[];
  /** Saved services there by name, running or not. */
  services: string[];
  projects: string[];
}

export interface Worktree extends WorktreeUsers {
  path: string;
  name: string;
  /** `null` when detached, and `commit` names it. */
  branch: string | null;
  commit: string | null;
  main: boolean;
  dirty: boolean;
  /** Its folder is gone and only git's record of it is left. */
  missing: boolean;
  locked: boolean;
  pr: { number: number; state: PrRow["state"] } | null;
  /** Its branch tracked a remote branch that is gone. */
  gone: boolean;
  stale: boolean;
  refusal: Refusal | null;
  /** Files git ignores that a removal deletes and no build makes again. */
  ignored: {
    names: string[];
    /** How many more there are than `names`. */
    more: number;
    /** Stands for the whole list; sent back so only what was shown is deleted. */
    list: string;
  } | null;
}

export interface Removed extends WorktreeUsers {
  path: string;
  name: string;
  /** Why it is still there; `null` once removed. */
  refusal: Refusal | null;
  branch: string | null;
  /** Only a merged branch is deleted, and only locally. */
  branchDeleted: boolean;
}

export interface Connector {
  name: string;
  kind: "stdio" | "http" | "sse" | "ws" | "other";
  /** `app` is Cerberus's own server for checklists and messages, and plugin servers are named `<plugin>:<server>`. */
  scope: "plugin" | "user" | "project" | "local" | "app";
}

export interface Connectors {
  servers: Connector[];
  /** Config files that exist but could not be read. */
  unreadable: string[];
}

export interface Skill {
  name: string;
  description: string | null;
  /** `synced` comes from claude.ai, and plugin and synced skills are named `<plugin>:<skill>`. */
  scope: "project" | "account" | "synced" | "plugin";
  /** How often the account has used it; the core lists the most used first. */
  uses: number;
}

export function panelChanges(folder: string): Promise<Changes> {
  return invoke<Changes>("panel_changes", { folder });
}

/** The repos the tab's chat wrote into this session; the core finds them from its own reports, so nothing is named here. */
export function panelWritten(tab: number): Promise<Written[]> {
  return invoke<Written[]>("panel_written", { tab });
}

/** The worktrees of the repo of one of the tab's folders, or of a repo its chat wrote into. */
/** A repo's Worktrees list as the core drew it. */
export interface WorktreeView {
  rows: Worktree[];
  /** What automatic removals did or could not finish, a line each, oldest first. */
  cleaned: string[];
  /** The repo is the tab's project's, which its automatic removal setting covers. */
  projectRepo: boolean;
}

export function panelWorktrees(
  tab: number,
  folder: string,
): Promise<WorktreeView> {
  return invoke<WorktreeView>("panel_worktrees", { tab, folder });
}

/** Removes the project's merged worktrees now, as a setting just turned on. */
export function cleanMergedNow(project: number): Promise<void> {
  return invoke("panel_clean_merged", { project });
}

/** Call only after the user confirmed the list; the core checks each one again and never forces. */
export function removeWorktrees(
  tab: number,
  folder: string,
  list: readonly Worktree[],
): Promise<Removed[]> {
  return invoke<Removed[]>("panel_remove_worktrees", {
    tab,
    folder,
    agreed: list.map((w) => ({
      path: w.path,
      ignored: w.ignored?.list ?? null,
    })),
  });
}

/** Where a PR row came from: the folder it was read through and the repo the card showed for it. */
export interface PrSource {
  folder: string;
  /** `owner/name`, which the core checks against the folder's repo. */
  repo: string;
}

/** Every PR of the repo the card shows, newest first; none once the folder's repo is another. The core asks GitHub at most once a minute per repo. */
export function panelPrs(source: PrSource): Promise<PrRow[]> {
  return invoke<PrRow[]>("panel_prs", {
    folder: source.folder,
    repo: source.repo,
  });
}

/** The core opens the link `gh` gave, so the webview never names a URL to open. */
export function openPr(source: PrSource, number: number): Promise<void> {
  return invoke("panel_open_pr", {
    folder: source.folder,
    repo: source.repo,
    number,
  });
}

export function prLink(source: PrSource, number: number): Promise<string> {
  return invoke<string>("panel_pr_link", {
    folder: source.folder,
    repo: source.repo,
    number,
  });
}

/** Runs `gh pr ready` for a draft; call only after the user confirmed. */
export function prReady(source: PrSource, number: number): Promise<void> {
  return invoke("panel_pr_ready", {
    folder: source.folder,
    repo: source.repo,
    number,
  });
}

export function openFolder(folder: string): Promise<void> {
  return invoke("panel_open_folder", { folder });
}

export function openVsCode(folder: string): Promise<void> {
  return invoke("panel_open_vscode", { folder });
}

/** `tab` lets the core say whether that tab's running chat was given Cerberus's own server. */
export function panelConnectors(
  account: AccountId | null,
  folder: string | null,
  tab: number,
): Promise<Connectors> {
  return invoke<Connectors>("panel_connectors", { account, folder, tab });
}

export function panelSkills(
  account: AccountId | null,
  folder: string | null,
): Promise<Skill[]> {
  return invoke<Skill[]>("panel_skills", { account, folder });
}

/** How a connector's origin is shown, with Cerberus's own server under the app's name. */
export function connectorScope(scope: Connector["scope"]): string {
  return scope === "app" ? "Cerberus" : scope;
}

/** The mark a skill row shows for where it comes from, with none for the project's and the account's own. */
export function skillSource(scope: Skill["scope"]): string | null {
  if (scope === "plugin") return "plugin";
  if (scope === "synced") return "claude.ai";
  return null;
}

/** The command Create PR types into a new shell tab, for the user to send; the core checked `repo` is a plain `owner/name`. */
export function createPrCommand(repo: string): string {
  // The host too, so a `GH_HOST` in the shell cannot send it to another server.
  return `gh pr create --fill --repo github.com/${repo}`;
}

/** Why a repo lists no PRs, or `null` when it has a GitHub repo to list them from. */
export function noPullsText(pulls: Pulls): string | null {
  if (pulls.kind === "noRemote") {
    return `No ${pulls.remote} remote, so no pull requests`;
  }
  if (pulls.kind === "notGitHub") {
    return `${pulls.remote} is not on GitHub, so no pull requests`;
  }
  if (pulls.kind === "tracks") {
    const where = pulls.repo === null ? "" : ` (${pulls.repo})`;
    return `This branch tracks ${pulls.remote}${where}, not origin. No pull requests shown.`;
  }
  return null;
}

/** What a shift-click types into a chat: control characters dropped, so a name can never carry an Enter. */
export function skillCommand(name: string): string {
  return `/${name.replace(/\p{Cc}/gu, "")}`;
}
