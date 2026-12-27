import { createSignal, For, Show } from "solid-js";

import { ExternalIcon, MoreIcon, PrIcon } from "./icons";
import type { PrRow, PrSource } from "./panelData";
import type { RepoPrs } from "./panelFeed";
import { Button, IconButton } from "./ui/Button";
import { MenuItem, RowMenu } from "./ui/Menu";

/** Rows shown at first and added by each Show more. */
export const PR_PAGE = 5;

const STATE_TEXT: Record<PrRow["state"], string> = {
  draft: "Draft",
  open: "Open",
  merged: "Merged",
  closed: "Closed",
};

export interface PrActions {
  open: (source: PrSource, pr: PrRow) => void;
  copy: (source: PrSource, pr: PrRow) => void;
  dismiss: (pr: PrRow) => void;
  /** Called only after the user confirmed in the menu. */
  ready: (source: PrSource, pr: PrRow) => void;
}

function PrMenu(props: {
  pr: PrRow;
  source: PrSource;
  actions: PrActions;
  onClose: () => void;
}) {
  const [confirming, setConfirming] = createSignal(false);
  const run = (action: "copy" | "dismiss" | "ready") => {
    props.onClose();
    if (action === "dismiss") props.actions.dismiss(props.pr);
    else props.actions[action](props.source, props.pr);
  };
  return (
    <RowMenu
      onClose={() => {
        props.onClose();
      }}
    >
      <Show
        when={confirming()}
        fallback={
          <>
            <MenuItem
              onClick={() => {
                run("copy");
              }}
            >
              Copy link
            </MenuItem>
            <Show when={props.pr.state === "draft"}>
              <MenuItem onClick={() => setConfirming(true)}>
                Ready for review…
              </MenuItem>
            </Show>
            <MenuItem
              title="Hidden until the PR changes"
              onClick={() => {
                run("dismiss");
              }}
            >
              Dismiss
            </MenuItem>
          </>
        }
      >
        <p class="pr-confirm">
          Mark #{props.pr.number} ready for review on GitHub?
        </p>
        <MenuItem
          onClick={() => {
            run("ready");
          }}
        >
          Mark ready
        </MenuItem>
        <MenuItem
          onClick={() => {
            props.onClose();
          }}
        >
          Cancel
        </MenuItem>
      </Show>
    </RowMenu>
  );
}

/** A repo's PRs, newest first, five at a time; dismissed ones stay hidden until they change. */
export function PrList(props: {
  repo: RepoPrs;
  isDismissed: (pr: PrRow) => boolean;
  actions: PrActions;
}) {
  const [shown, setShown] = createSignal(PR_PAGE);
  const [menuFor, setMenuFor] = createSignal<number>();
  const visible = () => props.repo.prs.filter((pr) => !props.isDismissed(pr));
  // Keyed by number, so a poll's fresh objects keep each row, and an open menu or confirm, in place.
  const numbers = () =>
    visible()
      .slice(0, shown())
      .map((pr) => pr.number);
  return (
    <>
      <For each={numbers()}>
        {(number) => (
          <Show when={props.repo.prs.find((pr) => pr.number === number)}>
            {(pr) => (
              <div class={`card-row pr-row ${pr().state}`}>
                <span class="row-icon pr">
                  <PrIcon />
                </span>
                <span class="row-text">
                  <span class="row-main" title={pr().title}>
                    {pr().title}
                  </span>
                  <span class="row-detail">
                    {props.repo.name} #{number}
                  </span>
                </span>
                <span class={`pr-state ${pr().state}`}>
                  {STATE_TEXT[pr().state]}
                </span>
                <IconButton
                  boxed
                  label={`Open #${String(number)} on GitHub`}
                  title="Open on GitHub"
                  onClick={() => {
                    props.actions.open(props.repo, pr());
                  }}
                >
                  <ExternalIcon />
                </IconButton>
                <IconButton
                  boxed
                  label={`More for #${String(number)}`}
                  aria-haspopup="menu"
                  aria-expanded={menuFor() === number}
                  onClick={() =>
                    setMenuFor((open) => (open === number ? undefined : number))
                  }
                >
                  <MoreIcon />
                </IconButton>
                <Show when={menuFor() === number}>
                  <PrMenu
                    pr={pr()}
                    source={props.repo}
                    actions={props.actions}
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
      <Show when={visible().length > shown()}>
        <Button
          kind="quiet"
          size="small"
          class="show-more"
          onClick={() => setShown((n) => n + PR_PAGE)}
        >
          Show more
        </Button>
      </Show>
    </>
  );
}
