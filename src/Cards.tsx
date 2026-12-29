import {
  createContext,
  createSignal,
  type JSX,
  onCleanup,
  Show,
  untrack,
  useContext,
} from "solid-js";

import type { PanelCard } from "./accounts";
import { dropMark, headerDrag, isDragged, stepOf } from "./cardDrag";
import { ChevronIcon } from "./icons";
import { cardKeys, moveStep, sideStep } from "./keys";
import { OTHER_TAB, type PanelState } from "./panelPrefs";
import type { Anchor } from "./place";
import { Note } from "./ui/Form";
import { Menu, MenuItem, MenuLine } from "./ui/Menu";

/** Which cards the panel shows now, and whether it has its two tabs. */
export const PanelTabs = createContext<{
  has: (card: PanelCard) => boolean;
  shown: () => boolean;
}>({ has: () => true, shown: () => false });

/** Whether a card's own menu is open, over which no shortcut acts. */
export const [cardMenuOpen, setCardMenuOpen] = createSignal(false);

const TO_TAB = { project: "Move to Project", session: "Move to Session" };

/** What the header's drag does, for the keyboard and for a mouse that would rather not drag. */
function CardMenu(props: {
  id: PanelCard;
  title: string;
  head: HTMLElement;
  anchor: Anchor;
  /** The panel shows its two tabs, so there is another one to go to. */
  tabs: boolean;
  state: PanelState;
  onClose: () => void;
}) {
  setCardMenuOpen(true);
  onCleanup(() => setCardMenuOpen(false));
  const step = (by: 1 | -1) => stepOf(props.head, props.id, by, props.state);
  const move = (by: 1 | -1) => {
    const before = step(by);
    if (before !== undefined)
      props.state.moveCard(props.id, before ?? undefined);
    props.onClose();
  };
  const keys = cardKeys();
  const other = () => OTHER_TAB[props.state.tabOf(props.id)];
  return (
    <Menu
      label={`Move ${props.title}`}
      anchor={props.anchor}
      onClose={() => {
        props.onClose();
      }}
    >
      <MenuItem
        hint={keys.up}
        disabled={step(-1) === undefined}
        onClick={() => {
          move(-1);
        }}
      >
        Move up
      </MenuItem>
      <MenuItem
        hint={keys.down}
        disabled={step(1) === undefined}
        onClick={() => {
          move(1);
        }}
      >
        Move down
      </MenuItem>
      <Show when={props.tabs}>
        <MenuItem
          hint={other() === "session" ? keys.right : keys.left}
          onClick={() => {
            props.state.sendCard(props.id, other(), true);
            props.onClose();
          }}
        >
          {TO_TAB[other()]}
        </MenuItem>
      </Show>
      <Show when={props.state.reordered()}>
        <MenuLine />
        <MenuItem
          onClick={() => {
            props.state.resetOrder();
            props.onClose();
          }}
        >
          Reset card order
        </MenuItem>
      </Show>
    </Menu>
  );
}

export function Card(props: {
  id: PanelCard;
  title: string;
  meta?: string;
  /** One line under the title while the card is open. */
  subtitle?: string;
  /** What the card shows, as the title's hover hint. */
  hint?: string;
  /** A button at the right of the title, such as Edit environment. */
  action?: JSX.Element;
  /** Shown in the title row between the title and the meta, such as a meter. */
  inline?: JSX.Element;
  /** The whole card fits its title row, so it never folds; `note` shows under it when there is something to say. */
  fixed?: boolean;
  note?: string;
  /** The body stays while the card is folded, for a card that keeps some of its rows in view. */
  keepsRows?: boolean;
  state: PanelState;
  children?: JSX.Element;
}) {
  const open = () => props.fixed === true || !props.state.collapsed(props.id);
  // A card's id and the panel's state never change for it, so they are read once.
  const drag = headerDrag(
    untrack(() => props.id),
    untrack(() => props.state),
  );
  let head: HTMLElement | undefined;
  const [menu, setMenu] = createSignal<Anchor>();
  const inPanel = useContext(PanelTabs);
  const movable = () => props.fixed !== true;
  const refocus = () => {
    const title = head?.querySelector<HTMLElement>("button.card-title");
    // Reset can take the card to the other tab, where nothing can have the focus.
    const open = head
      ?.closest(".panel")
      ?.querySelector<HTMLElement>('[data-panel-tab][aria-selected="true"]');
    (inPanel.has(props.id) ? title : open)?.focus();
  };
  const onKey = (event: KeyboardEvent) => {
    const step = moveStep(event);
    const side = sideStep(event);
    if (!head || (step === undefined && side === undefined)) return;
    if (!(event.target as Element).classList.contains("card-title")) return;
    event.preventDefault();
    if (step !== undefined) {
      const before = stepOf(head, props.id, step, props.state);
      if (before !== undefined)
        props.state.moveCard(props.id, before ?? undefined);
    } else if (inPanel.shown()) {
      props.state.sendCard(props.id, side === 1 ? "session" : "project", true);
    }
    head.scrollIntoView({ block: "nearest" });
    refocus();
  };
  return (
    <section
      class="card"
      data-card={props.id}
      hidden={!inPanel.has(props.id)}
      style={{ order: movable() ? props.state.orderOf(props.id) : undefined }}
      classList={{
        folded: !open(),
        fixed: props.fixed === true,
        dragging: isDragged(props.id),
        "drop-before": dropMark(props.id) === "before",
        "drop-after": dropMark(props.id) === "after",
      }}
    >
      <h2
        class="card-head"
        ref={(el) => {
          head = el;
        }}
        title={
          movable()
            ? "Drag to move the card, or right-click for a menu"
            : undefined
        }
        onPointerDown={(event) => {
          if (movable()) drag.onPointerDown(event);
        }}
        onKeyDown={(event) => {
          if (movable()) onKey(event);
        }}
        onContextMenu={(event) => {
          if (!movable()) return;
          event.preventDefault();
          // The menu key has no place of its own.
          const box = event.currentTarget.getBoundingClientRect();
          const byKey = event.clientX === 0 && event.clientY === 0;
          const [x, y] = byKey
            ? [box.left, box.bottom]
            : [event.clientX, event.clientY];
          setMenu({ left: x, right: x, top: y, bottom: y });
        }}
      >
        <Show
          when={props.fixed !== true}
          fallback={
            <span class="card-title" title={props.hint}>
              {props.title}
            </span>
          }
        >
          <button
            type="button"
            class="card-title"
            title={props.hint}
            aria-expanded={open()}
            onClick={() => {
              if (!drag.swallowClick()) props.state.toggleCard(props.id);
            }}
          >
            {props.title}
            <ChevronIcon />
          </button>
        </Show>
        {props.inline}
        <Show when={props.meta}>
          <span class="card-meta">{props.meta}</span>
        </Show>
        {props.action}
      </h2>
      <Show when={menu()}>
        {(anchor) => (
          <Show when={head}>
            {(at) => (
              <CardMenu
                id={props.id}
                title={props.title}
                head={at()}
                anchor={anchor()}
                tabs={inPanel.shown()}
                state={props.state}
                onClose={() => {
                  setMenu(undefined);
                  refocus();
                }}
              />
            )}
          </Show>
        )}
      </Show>
      <Show when={props.fixed === true ? props.note : undefined}>
        {(note) => (
          <div class="card-body">
            <Note>{note()}</Note>
          </div>
        )}
      </Show>
      <Show when={(open() || props.keepsRows) && props.fixed !== true}>
        <div class="card-body">
          <Show when={props.subtitle}>
            <p class="card-subtitle">{props.subtitle}</p>
          </Show>
          {props.children}
        </div>
      </Show>
    </section>
  );
}

/** A card's line: an icon, its words and what is at the end. With `onClick` the whole line is a button. */
export function Row(props: {
  icon: JSX.Element;
  text: string;
  detail?: string | null;
  meta?: JSX.Element;
  title?: string;
  onClick?: () => void;
}) {
  const line = () => (
    <>
      <span class="row-icon">{props.icon}</span>
      <span class="row-text">
        <span class="row-main">{props.text}</span>
        <Show when={props.detail}>
          <span class="row-detail">{props.detail}</span>
        </Show>
      </span>
      <Show when={props.meta}>
        <span class="row-meta">{props.meta}</span>
      </Show>
    </>
  );
  return (
    <Show
      when={props.onClick}
      fallback={
        <div class="card-row" title={props.title}>
          {line()}
        </div>
      }
    >
      {(click) => (
        <button
          type="button"
          class="card-row"
          title={props.title}
          onClick={() => {
            click()();
          }}
        >
          {line()}
        </button>
      )}
    </Show>
  );
}
