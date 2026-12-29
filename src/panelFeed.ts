import {
  createEffect,
  createMemo,
  createSignal,
  on,
  onCleanup,
  untrack,
} from "solid-js";

import type { AccountId } from "./accounts";
import { createLooking, type Place } from "./looking";
import {
  type Changes,
  type Connectors,
  panelChanges,
  panelConnectors,
  panelPrs,
  panelSkills,
  panelWritten,
  type PrRow,
  type Skill,
} from "./panelData";

/** What the panel reads for: the shown tab's folder and account. */
export interface Target {
  /** Only marks a tab switch, so two tabs on one folder still reload its files. */
  tab: number;
  folder: string | null;
  account: AccountId | null;
  /** Extra folders, each read like the main one. */
  dirs: readonly string[];
  /** Antigravity CLI or Codex CLI, which read no Claude skills or connectors. */
  otherCli?: boolean;
}

/** One folder's changes, or why they could not be read. */
export interface FolderChanges {
  folder: string;
  changes: Changes | undefined;
  error: string | undefined;
  /** A repo the chat wrote into, shown for this session only. */
  written?: boolean;
}

/** A repo's PRs, read through the first of its folders. */
export interface RepoPrs {
  root: string;
  folder: string;
  /** `owner/name`, the repo the rows were listed from. */
  repo: string;
  /** What each PR row shows before its number. */
  name: string;
  prs: PrRow[];
}

/** `undefined` while loading. */
export type Loaded<T> = { value: T } | { error: string } | undefined;

/** Measured at 0.2 to 0.7 s of git per poll on Windows; the core holds `gh` to once a minute per repo. */
export const POLL_MS = 10_000;
/** The same while another window has the focus. */
export const BEHIND_MS = 60_000;

/** Focus can flicker as windows switch, so a reload waits until it has stayed this long. */
export const FOCUS_SETTLE_MS = 300;

interface Slot<T> {
  get: () => Loaded<T>;
  /** Resolves to the value only if it was the newest ask and is still for the tab on screen. */
  load: (key: string, ask: () => Promise<T>) => Promise<T | undefined>;
  clear: () => void;
}

// A reply counts only if it is the newest ask and still for the tab on screen.
function slot<T>(current: () => string | undefined): Slot<T> {
  const [state, setState] = createSignal<{ key: string; loaded: Loaded<T> }>();
  let asked = 0;
  return {
    get: () => {
      const now = state();
      return now?.key === current() ? now?.loaded : undefined;
    },
    load: (key, ask) => {
      const n = ++asked;
      const fresh = () => n === asked && key === untrack(current);
      return ask().then(
        (value) => {
          if (!fresh()) return undefined;
          setState({ key, loaded: { value } });
          return value;
        },
        (error: unknown) => {
          if (fresh()) setState({ key, loaded: { error: String(error) } });
          return undefined;
        },
      );
    },
    clear: () => {
      asked += 1;
      setState(undefined);
    },
  };
}

export interface PanelFeed {
  /** The main folder first, then each extra folder. */
  folders: () => Loaded<FolderChanges[]>;
  prs: () => Loaded<RepoPrs[]>;
  /** Reads the PR lists again, as after Ready for review; the core still asks GitHub once a minute. */
  rereadPrs: () => void;
  connectors: () => Loaded<Connectors>;
  skills: () => Loaded<Skill[]>;
}

/** Reads on mount, on each tab change and at each poll while the window isn't minimized; nothing once disposed. */
export function createPanelFeed(
  target: () => Target | undefined,
  /** Changes whenever a chat links to the bridge or leaves it, which is when Cerberus's own server comes or goes. */
  links: () => unknown = () => undefined,
  /** Gaining the focus reloads the connectors and skills once, and git at once. */
  place: Place = { focused: () => true, minimized: () => false },
): PanelFeed {
  const keyOf = (t: Target) =>
    JSON.stringify([t.tab, t.folder, t.account, t.dirs]);
  // A memo, so a rename or any other change to the tab object reads nothing again.
  const current = createMemo(() => {
    const t = target();
    return t === undefined ? undefined : keyOf(t);
  });
  const folders = slot<FolderChanges[]>(current);
  const prs = slot<RepoPrs[]>(current);
  const connectors = slot<Connectors>(current);
  const skills = slot<Skill[]>(current);

  // `live` turns false once the tab changes or the panel closes, so a late reply starts no more reads.
  const readPrs = (
    key: string,
    found: readonly FolderChanges[],
  ): Promise<unknown> => {
    const repos = new Map<
      string,
      { folder: string; repo: string; name: string }
    >();
    for (const f of found) {
      if (
        f.changes?.kind === "repo" &&
        f.changes.gh &&
        f.changes.pulls.kind === "github" &&
        !repos.has(f.changes.root)
      ) {
        repos.set(f.changes.root, {
          folder: f.folder,
          repo: f.changes.pulls.repo,
          name: f.changes.pulls.label,
        });
      }
    }
    return prs.load(key, () =>
      Promise.all(
        [...repos].map(([root, repo]) =>
          panelPrs(repo).then(
            (list): RepoPrs => ({ root, ...repo, prs: list }),
            (): RepoPrs => ({ root, ...repo, prs: [] }),
          ),
        ),
      ),
    );
  };
  const readRepos = (
    key: string,
    tab: number,
    paths: readonly string[],
    written: boolean,
    live: () => boolean,
  ): Promise<unknown> =>
    folders
      .load(key, () =>
        Promise.all([
          ...paths.map((folder) =>
            panelChanges(folder).then(
              (changes): FolderChanges[] => [
                { folder, changes, error: undefined },
              ],
              (error: unknown): FolderChanges[] => [
                { folder, changes: undefined, error: String(error) },
              ],
            ),
          ),
          // After the tab's own folders, so a repo the tab already has keeps its own row; Antigravity and Codex tabs report no writes.
          (written ? panelWritten(tab) : Promise.resolve([])).then(
            (written): FolderChanges[] =>
              written.map((w) => ({
                folder: w.folder,
                changes: w.changes,
                error: undefined,
                written: true,
              })),
            (): FolderChanges[] => [],
          ),
        ]).then((all) => all.flat()),
      )
      .then((found) =>
        live() && found !== undefined ? readPrs(key, found) : undefined,
      );

  createEffect(
    on(current, (key) => {
      const t = untrack(target);
      if (key === undefined || t === undefined) return;
      const folder = t.folder;
      const paths = folder === null ? [] : [folder, ...t.dirs];
      let live = true;
      let reading = false;
      const read = () => {
        reading = true;
        void readRepos(
          key,
          t.tab,
          paths,
          t.otherCli !== true,
          () => live,
        ).finally(() => {
          reading = false;
        });
      };
      onCleanup(() => {
        live = false;
      });
      if (folder === null) {
        folders.clear();
        prs.clear();
      } else {
        read();
      }
      if (t.otherCli !== true) {
        void connectors.load(key, () =>
          panelConnectors(t.account, folder, t.tab),
        );
        void skills.load(key, () => panelSkills(t.account, folder));
      }
      if (folder === null) return;
      // Only git can change under a running chat often enough to poll; config and skills reload on a tab change or window focus.
      // A read slower than the poll is not stacked on, since each one holds a core thread until git or gh answers.
      createLooking(
        () => {
          if (!reading) read();
        },
        { front: POLL_MS, behind: BEHIND_MS },
        place,
      );
    }),
  );

  // The link is made inside the chat's start, which can finish after the tab-change read above.
  createEffect(
    on(
      links,
      () => {
        const key = untrack(current);
        const t = untrack(target);
        if (key === undefined || t === undefined || t.otherCli === true) {
          return;
        }
        void connectors.load(key, () =>
          panelConnectors(t.account, t.folder, t.tab),
        );
      },
      { defer: true },
    ),
  );

  // Connectors and skills are often added in another window while this tab stays shown.
  createEffect(
    on(
      () => place.focused(),
      (focused) => {
        if (!focused) return;
        const timer = setTimeout(() => {
          const key = untrack(current);
          const t = untrack(target);
          if (key === undefined || t === undefined || t.otherCli === true) {
            return;
          }
          void connectors.load(key, () =>
            panelConnectors(t.account, t.folder, t.tab),
          );
          void skills.load(key, () => panelSkills(t.account, t.folder));
        }, FOCUS_SETTLE_MS);
        onCleanup(() => {
          clearTimeout(timer);
        });
      },
      { defer: true },
    ),
  );

  return {
    folders: folders.get,
    prs: prs.get,
    rereadPrs: () => {
      const key = untrack(current);
      const found = untrack(folders.get);
      if (key !== undefined && found !== undefined && "value" in found) {
        void readPrs(key, found.value);
      }
    },
    connectors: connectors.get,
    skills: skills.get,
  };
}
