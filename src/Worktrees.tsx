import { createSignal, For, onMount, Show } from "solid-js";

import { BranchIcon, MoreIcon } from "./icons";
import {
  panelWorktrees,
  type Refusal,
  type Removed,
  removeWorktrees,
  type Worktree,
  type WorktreeUsers,
  type WorktreeView,
} from "./panelData";
import { type RowAction, RowActions } from "./RowActions";
import { Button, IconButton } from "./ui/Button";
import { Actions, Ask } from "./ui/Ask";
import { Note } from "./ui/Form";

export type TabKind = "shell" | "claude";

export interface WorktreeActions {
  openVsCode: (path: string) => void;
  openFolder: (path: string) => void;
  /** Opens a new tab there beside the shown one; absent where the shown tab has no project. */
  openTab?: (path: string, kind: TabKind) => void;
  /** The project's "Remove merged worktrees automatically"; absent where the shown tab has no project. */
  cleanMerged?: boolean;
  /** Saves that setting; turning it on also removes the merged ones now. */
  setCleanMerged?: (on: boolean) => Promise<void>;
}

const PR_TEXT: Record<NonNullable<Worktree["pr"]>["state"], string> = {
  draft: "draft",
  open: "open",
  merged: "merged",
  closed: "closed",
};

/** Names for what uses a worktree. */
export interface UserNames {
  tabs: readonly string[];
  services: readonly string[];
  projects: readonly string[];
}

/** Why a worktree stays, in words; `users` names what is in it. */
export function refusalText(refusal: Refusal, users?: UserNames): string {
  const named = (names: readonly string[] = []) =>
    names.length > 0 ? ` (${names.join(", ")})` : "";
  switch (refusal) {
    case "main":
      return "it is the repo's main folder";
    case "locked":
      return "git has it locked";
    case "dirty":
      return "it has uncommitted changes";
    case "unnamed":
      return "it has commits that no branch has";
    case "unread":
      return "git could not tell whether it is clean";
    case "inUse":
      return `a tab runs in it${named(users?.tabs)}`;
    case "service":
      return `a service uses it${named(users?.services)}`;
    case "project":
      return `a project uses it${named(users?.projects)}`;
    case "unknown":
      return "it is not a worktree of this repo";
    case "failed":
      return "git could not remove it";
    case "emptied":
      return "its files were deleted, but the folder could not be removed";
    case "partly":
      return "git stopped half way, so some of its files may be deleted";
    case "moved":
      return "its branch has a commit after its merged PR";
    case "ignored":
      return "it has other ignored files now, so look at the question again";
    case "noTabs":
      return "the saved tabs or services could not be read";
  }
}

/** The row's second line: branch, PR, and anything that keeps it. */
export function worktreeDetail(
  worktree: Worktree,
  tabs: readonly string[],
): string {
  const parts = [
    worktree.branch ?? `detached at ${worktree.commit ?? "HEAD"}`,
    worktree.pr === null
      ? "no PR"
      : `#${String(worktree.pr.number)} ${PR_TEXT[worktree.pr.state]}`,
    worktree.gone ? "remote branch gone" : null,
    worktree.missing ? "folder gone" : null,
    worktree.dirty ? "uncommitted changes" : null,
    worktree.ignored ? "has ignored files" : null,
    worktree.locked ? "locked" : null,
    tabs.length > 0 ? `in ${tabs.join(", ")}` : null,
    worktree.services.length > 0
      ? `used by ${worktree.services.join(", ")}`
      : null,
  ];
  return parts.filter((part) => part !== null).join(" · ");
}

/** ".env.local, data/ and 3 more": the ignored files that go with a worktree. */
export function ignoredText({
  names,
  more,
}: NonNullable<Worktree["ignored"]>): string {
  if (more > 0) return `${names.join(", ")} and ${String(more)} more`;
  const last = names.at(-1) ?? "";
  return names.length > 1
    ? `${names.slice(0, -1).join(", ")} and ${last}`
    : last;
}

export function removedText(removed: Removed, users?: UserNames): string {
  if (removed.refusal !== null) {
    const why = refusalText(removed.refusal, users);
    const lost = removed.refusal === "emptied" || removed.refusal === "partly";
    return `${removed.name}: ${lost ? "" : "kept, "}${why}`;
  }
  if (removed.branch === null) return `${removed.name}: removed`;
  return removed.branchDeleted
    ? `${removed.name}: removed, merged branch ${removed.branch} deleted here`
    : `${removed.name}: removed, branch ${removed.branch} kept`;
}

/** A repo's worktrees, read when shown; Remove asks first, and the core decides what may go. */
export function WorktreeList(props: {
  tab: number;
  folder: string;
  vscode: boolean;
  tabTitle: (id: number) => string | undefined;
  actions: WorktreeActions;
}) {
  const [view, setView] = createSignal<WorktreeView>();
  const rows = () => view()?.rows;
  const [error, setError] = createSignal<string>();
  const [menuFor, setMenuFor] = createSignal<string>();
  // The list the user is asked about, or the one worktree that cannot go.
  const [asking, setAsking] = createSignal<Worktree[]>();
  const [results, setResults] = createSignal<Removed[]>();
  const [busy, setBusy] = createSignal(false);
  const load = () =>
    panelWorktrees(props.tab, props.folder).then(
      (found) => {
        setView(found);
        setError(undefined);
      },
      (failed: unknown) => setError(String(failed)),
    );
  onMount(() => void load());
  const names = (used: WorktreeUsers): UserNames => ({
    tabs: used.tabs.map((id) => props.tabTitle(id) ?? `tab ${String(id)}`),
    services: used.services,
    projects: used.projects,
  });
  const stale = () => (rows() ?? []).filter((w) => w.stale);
  // Keyed by path, so a reload keeps each row and an open menu in place.
  const paths = () => (rows() ?? []).map((w) => w.path);
  const ask = (list: Worktree[]) => {
    setResults(undefined);
    setAsking(list);
  };
  const confirm = (list: Worktree[]) => {
    setBusy(true);
    removeWorktrees(props.tab, props.folder, list)
      .then(
        (done) => {
          setResults(done);
          setAsking(undefined);
          return load();
        },
        (failed: unknown) => setError(String(failed)),
      )
      .finally(() => setBusy(false));
  };
  const menuItems = (worktree: Worktree): RowAction[] => {
    const items: RowAction[] = [];
    if (!worktree.missing) {
      if (props.vscode) {
        items.push({
          label: "Open in VS Code",
          pick: () => {
            props.actions.openVsCode(worktree.path);
          },
        });
      }
      items.push({
        label: "Show in file manager",
        pick: () => {
          props.actions.openFolder(worktree.path);
        },
      });
      const openTab = props.actions.openTab;
      if (openTab) {
        items.push(
          {
            label: "New shell tab here",
            pick: () => {
              openTab(worktree.path, "shell");
            },
          },
          {
            label: "New Claude tab here",
            pick: () => {
              openTab(worktree.path, "claude");
            },
          },
        );
      }
    }
    if (!worktree.main) {
      items.push({
        label: "Remove…",
        pick: () => {
          ask([worktree]);
        },
      });
    }
    return items;
  };
  return (
    <div class="worktrees">
      <div class="worktrees-head">
        <span>Worktrees</span>
        <Show when={rows()}>
          {(found) => <span class="faint">{found().length}</span>}
        </Show>
        <Show when={stale().length > 0 && asking() === undefined}>
          <Button
            size="small"
            onClick={() => {
              ask(stale());
            }}
          >
            Remove stale ({stale().length})
          </Button>
        </Show>
      </div>
      <Show
        when={
          view()?.projectRepo === true &&
          props.actions.cleanMerged !== undefined
        }
      >
        <label class="worktrees-auto">
          <input
            type="checkbox"
            checked={props.actions.cleanMerged === true}
            disabled={busy()}
            onChange={(event) => {
              const save = props.actions.setCleanMerged;
              if (!save) return;
              setBusy(true);
              save(event.currentTarget.checked)
                .then(load, (failed: unknown) => setError(String(failed)))
                .finally(() => setBusy(false));
            }}
          />
          Remove merged worktrees automatically
        </label>
      </Show>
      <Show when={error()}>{(message) => <Note>{message()}</Note>}</Show>
      <For each={view()?.cleaned ?? []}>{(line) => <Note>{line}</Note>}</For>
      <Show when={asking()}>
        {(list) => (
          <Ask role="alertdialog" class="worktree-confirm">
            <Show
              when={
                list().length === 1 && list()[0]?.refusal != null
                  ? list()[0]
                  : undefined
              }
              fallback={
                <>
                  <p>
                    Remove {list().length === 1 ? "this worktree" : "these"}? A
                    branch is deleted only if merged. GitHub is untouched.
                  </p>
                  <ul>
                    <For each={list()}>
                      {(w) => (
                        <li title={w.path}>
                          {w.name}
                          <span class="faint"> {w.branch ?? "detached"}</span>
                          <Show when={w.ignored}>
                            {(ignored) => (
                              <span class="worktree-lost">
                                Also deletes {ignoredText(ignored())}
                              </span>
                            )}
                          </Show>
                        </li>
                      )}
                    </For>
                  </ul>
                  <Show when={list().some((w) => w.ignored !== null)}>
                    <p>
                      Git ignores these files, so it has no copy of them. They
                      can't be brought back.
                    </p>
                  </Show>
                  <Actions>
                    <Button
                      size="small"
                      disabled={busy()}
                      onClick={() => {
                        confirm(list());
                      }}
                    >
                      Remove
                    </Button>
                    <Button
                      size="small"
                      disabled={busy()}
                      onClick={() => {
                        setAsking(undefined);
                      }}
                    >
                      Cancel
                    </Button>
                  </Actions>
                </>
              }
            >
              {(refused) => (
                <>
                  <p>
                    {refused().name} can't be removed:{" "}
                    {refusalText(
                      refused().refusal ?? "unknown",
                      names(refused()),
                    )}
                    .
                  </p>
                  <Actions>
                    <Button
                      size="small"
                      onClick={() => {
                        setAsking(undefined);
                      }}
                    >
                      Close
                    </Button>
                  </Actions>
                </>
              )}
            </Show>
          </Ask>
        )}
      </Show>
      <Show when={results()}>
        {(done) => (
          <For each={done()}>
            {(removed) => <Note>{removedText(removed, names(removed))}</Note>}
          </For>
        )}
      </Show>
      <For each={paths()}>
        {(path) => (
          <Show when={rows()?.find((w) => w.path === path)}>
            {(worktree) => (
              <div
                class="card-row worktree-row"
                classList={{ stale: worktree().stale }}
              >
                <span class="row-icon">
                  <BranchIcon />
                </span>
                <span class="row-text">
                  <span class="row-main" title={worktree().path}>
                    <span class="worktree-name">{worktree().name}</span>
                    <Show when={worktree().main}>
                      <span class="worktree-tag">main</span>
                    </Show>
                    <Show when={worktree().stale}>
                      <span class="worktree-tag stale">stale</span>
                    </Show>
                  </span>
                  <span class="row-detail">
                    {worktreeDetail(worktree(), names(worktree()).tabs)}
                  </span>
                </span>
                <IconButton
                  boxed
                  label={`More for ${worktree().name}`}
                  aria-haspopup="menu"
                  aria-expanded={menuFor() === path}
                  onClick={() =>
                    setMenuFor((open) => (open === path ? undefined : path))
                  }
                >
                  <MoreIcon />
                </IconButton>
                <Show when={menuFor() === path}>
                  <RowActions
                    items={menuItems(worktree())}
                    onClose={() => {
                      setMenuFor(undefined);
                    }}
                  />
                </Show>
              </div>
            )}
          </Show>
        )}
      </For>
    </div>
  );
}
