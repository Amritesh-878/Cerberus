import { createSignal, For, onCleanup, Show } from "solid-js";

import { ChevronIcon, MoreIcon, PlusIcon, ServicesIcon } from "./icons";
import {
  type Action,
  isOn,
  overallPhase,
  type Phase,
  phaseText,
  type ServiceRow,
  type ServicesView,
  servicesSummary,
} from "./services";
import { moveStep } from "./keys";
import { createListDrag, type Mark, nudge } from "./listDrag";
import { type TabDragEvents, tabDrag } from "./tabDrag";
import { Button, IconButton } from "./ui/Button";
import { Menu, MenuItem } from "./ui/Menu";
import { Actions } from "./ui/Ask";
import { Chip } from "./ui/Chip";

/** The host and port, which is what tells two addresses apart in a narrow row. */
export function shortUrl(url: string): string {
  return url.replace(/^https?:\/\//, "").replace(/\/$/, "");
}

/** The menu's items for a service in `phase`, in order. */
export function menuItems(phase: Phase): (Action | "output" | "edit")[] {
  const run: Action[] = isOn(phase) ? ["stop", "restart"] : ["start"];
  return [...run, "output", "edit", "remove"];
}

const LABELS = {
  start: "Start",
  stop: "Stop",
  restart: "Restart",
  output: "Show output",
  edit: "Edit…",
  remove: "Remove…",
};

function ServiceMenu(props: {
  service: ServiceRow;
  at: DOMRect;
  onPick: (item: Action | "output" | "edit") => void;
  onDismiss: () => void;
}) {
  const [confirming, setConfirming] = createSignal(false);
  return (
    <Menu
      label={`${props.service.name} menu`}
      anchor={props.at}
      class="service-menu"
      onClose={() => {
        props.onDismiss();
      }}
    >
      <Show
        when={confirming()}
        fallback={
          <For each={menuItems(props.service.phase)}>
            {(item) => (
              <MenuItem
                onClick={() => {
                  if (item === "remove") setConfirming(true);
                  else props.onPick(item);
                }}
              >
                {LABELS[item]}
              </MenuItem>
            )}
          </For>
        }
      >
        <div
          class="menu-confirm"
          role="alertdialog"
          ref={(el) => {
            queueMicrotask(() => el.querySelector("button")?.focus());
          }}
        >
          <p>
            Remove {props.service.name}?
            {isOn(props.service.phase) ? " It stops first." : ""}
          </p>
          <Actions>
            <Button
              kind="danger"
              size="small"
              onClick={() => {
                props.onPick("remove");
              }}
            >
              Remove
            </Button>
            <Button
              size="small"
              onClick={() => {
                props.onDismiss();
              }}
            >
              Cancel
            </Button>
          </Actions>
        </div>
      </Show>
    </Menu>
  );
}

function ServiceItem(props: {
  service: ServiceRow;
  /** What a chat just did to it, and from which tab. */
  byChat: string | undefined;
  mark: Mark | undefined;
  dragging: boolean;
  drag: TabDragEvents;
  onAct: (action: Action) => void;
  onOutput: () => void;
  onEdit: () => void;
  onOpenUrl: () => void;
  onShrink: (small: boolean) => void;
}) {
  const drag = tabDrag();
  const [menu, setMenu] = createSignal<DOMRect>();
  const [copied, setCopied] = createSignal(false);
  let copiedTimer: ReturnType<typeof setTimeout> | undefined;
  onCleanup(() => {
    clearTimeout(copiedTimer);
  });
  const copy = (url: string) => {
    navigator.clipboard.writeText(url).then(
      () => {
        setCopied(true);
        clearTimeout(copiedTimer);
        copiedTimer = setTimeout(() => setCopied(false), 1200);
      },
      (error: unknown) => {
        console.error("copy failed:", error);
      },
    );
  };
  const title = () =>
    [
      phaseText(props.service.phase),
      props.service.folder ?? "Home folder",
      props.service.problem,
    ]
      .filter(Boolean)
      .join("\n");

  return (
    <li
      class="service-row"
      classList={{
        small: props.service.small,
        dragging: props.dragging,
        "drop-before": props.mark === "before",
        "drop-after": props.mark === "after",
      }}
      data-phase={props.service.phase}
      data-item={props.service.id}
    >
      <span
        class={`dot service-dot ${props.service.phase}`}
        role="img"
        aria-label={phaseText(props.service.phase)}
      />
      <button
        type="button"
        class="service-name"
        title={title()}
        onPointerDown={drag.onPointerDown}
        onPointerMove={(event) => {
          drag.onPointerMove(event, props.drag);
        }}
        onPointerUp={(event) => {
          drag.onPointerUp(event, props.drag);
        }}
        onPointerCancel={(event) => {
          drag.onPointerCancel(event, props.drag);
        }}
        onClick={() => {
          if (!drag.swallowClick()) props.onOutput();
        }}
      >
        {props.service.name}
      </button>
      <Show when={props.service.phase === "crashed"}>
        <Chip
          class="service-chip"
          title="It stopped five times in two minutes"
          onClick={() => {
            props.onAct("restart");
          }}
        >
          Restart
        </Chip>
      </Show>
      <IconButton
        class="service-shrink"
        label={`${props.service.small ? "Expand" : "Minimize"} ${props.service.name}`}
        title={props.service.small ? "Expand" : "Minimize"}
        aria-expanded={!props.service.small}
        onClick={() => {
          props.onShrink(!props.service.small);
        }}
      >
        <ChevronIcon />
      </IconButton>
      <IconButton
        class="service-more"
        label={`${props.service.name} menu`}
        aria-haspopup="menu"
        aria-expanded={menu() !== undefined}
        onClick={(event) => {
          setMenu(event.currentTarget.getBoundingClientRect());
        }}
      >
        <MoreIcon />
      </IconButton>
      <Show when={!props.service.small && props.service.url}>
        {(url) => (
          <span class="service-url">
            <Chip
              class="service-chip link"
              title={`Open ${url()} in the browser`}
              onClick={() => {
                props.onOpenUrl();
              }}
            >
              {shortUrl(url())}
            </Chip>
            <Chip
              class="service-chip"
              aria-label={`Copy ${url()}`}
              title="Copy the address"
              onClick={() => {
                copy(url());
              }}
            >
              {copied() ? "Copied" : "Copy"}
            </Chip>
          </span>
        )}
      </Show>
      <Show when={!props.service.small && props.byChat}>
        {(words) => (
          <span class="service-by" role="status">
            {words()}
          </span>
        )}
      </Show>
      <Show when={menu()}>
        {(at) => (
          <ServiceMenu
            service={props.service}
            at={at()}
            onDismiss={() => {
              setMenu(undefined);
            }}
            onPick={(item) => {
              setMenu(undefined);
              if (item === "output") props.onOutput();
              else if (item === "edit") props.onEdit();
              else props.onAct(item);
            }}
          />
        )}
      </Show>
    </li>
  );
}

/** The collapsed sidebar's one icon for every service, with the dot of the state that most needs a look. */
export function ServicesRailIcon(props: {
  view: ServicesView;
  onOpen: () => void;
}) {
  return (
    <Show when={overallPhase(props.view.services)}>
      {(phase) => (
        <button
          type="button"
          class="rail-project rail-services"
          aria-label={`Services, ${servicesSummary(props.view.services)}`}
          title={`Services: ${servicesSummary(props.view.services)}`}
          onClick={() => {
            props.onOpen();
          }}
        >
          <ServicesIcon />
          <span class={`dot service-dot rail-dot ${phase()}`} />
        </button>
      )}
    </Show>
  );
}

/** The sidebar's Services: one row per service, folded to its title when asked. */
export function ServicesSection(props: {
  view: ServicesView;
  byChat: (id: number) => string | undefined;
  onFold: (folded: boolean) => void;
  onAdd: () => void;
  onAct: (id: number, action: Action) => void;
  onOutput: (id: number) => void;
  onEdit: (service: ServiceRow) => void;
  onOpenUrl: (id: number) => void;
  /** Puts a service in front of `before`; `null` is the end. */
  onMove: (id: number, before: number | null) => void;
  onShrink: (id: number, small: boolean) => void;
}) {
  let list: HTMLUListElement | undefined;
  const order = createListDrag({
    rows: () => props.view.services,
    list: () => list,
    move: (id, before) => {
      props.onMove(id, before);
    },
  });
  const running = () =>
    props.view.services.filter((s) => s.phase === "running").length;
  return (
    <section class="services" classList={{ folded: props.view.folded }}>
      <div class="services-head">
        <button
          type="button"
          class="services-title"
          aria-expanded={!props.view.folded}
          onClick={() => {
            props.onFold(!props.view.folded);
          }}
        >
          <ChevronIcon />
          Services
          <Show when={props.view.folded && props.view.services.length > 0}>
            <span class="services-count">
              {running()}/{props.view.services.length}
            </span>
          </Show>
        </button>
        <IconButton
          label="New service"
          title="New service"
          onClick={() => {
            props.onAdd();
          }}
        >
          <PlusIcon />
        </IconButton>
      </div>
      <Show when={!props.view.folded}>
        <ul
          class="services-list"
          ref={(el) => {
            list = el;
          }}
          onKeyDown={(event) => {
            const step = moveStep(event);
            const row = event.target.closest<HTMLElement>("[data-item]");
            if (step === undefined || !row) return;
            event.preventDefault();
            const id = Number(row.dataset.item);
            const before = nudge(props.view.services, id, step);
            if (before !== undefined) props.onMove(id, before);
          }}
        >
          <For
            each={props.view.services}
            fallback={
              <li class="services-empty">
                Tunnels and dev servers that keep running without a tab.
              </li>
            }
          >
            {(service) => (
              <ServiceItem
                service={service}
                byChat={props.byChat(service.id)}
                mark={order.markOf(service.id)}
                dragging={order.dragged() === service.id}
                drag={order.eventsOf(service.id)}
                onShrink={(small) => {
                  props.onShrink(service.id, small);
                }}
                onAct={(action) => {
                  props.onAct(service.id, action);
                }}
                onOutput={() => {
                  props.onOutput(service.id);
                }}
                onEdit={() => {
                  props.onEdit(service);
                }}
                onOpenUrl={() => {
                  props.onOpenUrl(service.id);
                }}
              />
            )}
          </For>
        </ul>
      </Show>
    </section>
  );
}
