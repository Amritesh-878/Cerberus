import { createSignal, untrack } from "solid-js";

import {
  type AccountId,
  type PanelCard,
  type PanelFold,
  type PanelPrefs,
  type PanelTab,
  type Profiles,
  setPanel,
} from "./accounts";
import { PANEL_DEFAULT } from "./widths";

const CLOSED: PanelPrefs = {
  open: false,
  width: null,
  collapsed: [],
  expanded: [],
  favourites: {},
  dismissed: {},
};

/** Cards and sections that start folded until the user opens them; the core keeps the same list. */
export const FOLDED_AT_FIRST: readonly PanelFold[] = ["connectors", "tokens"];

/** Where each card is until the user moves it. Context isn't here: it stays above the others in both tabs. */
const FIRST_PLACES: Readonly<Record<PanelTab, readonly PanelCard[]>> = {
  project: ["environment", "usage", "changes", "skills", "connectors"],
  session: ["checklist", "notes", "outputs", "tasks"],
};

/** The panel's built-in order, which a dragged order replaces until Reset. */
export const CARD_ORDER: readonly PanelCard[] = [
  ...FIRST_PLACES.project,
  ...FIRST_PLACES.session,
];

export const OTHER_TAB: Readonly<Record<PanelTab, PanelTab>> = {
  project: "session",
  session: "project",
};

/** `saved`, with each card it leaves out in front of the one that follows it in the built-in order. */
export function fullOrder(saved: readonly PanelCard[]): PanelCard[] {
  const order = saved.filter(
    (card, i) => CARD_ORDER.includes(card) && saved.indexOf(card) === i,
  );
  for (const cards of Object.values(FIRST_PLACES)) {
    for (const card of [...cards].reverse()) {
      if (order.includes(card)) continue;
      const next = cards
        .slice(cards.indexOf(card) + 1)
        .map((c) => order.indexOf(c));
      const at = next.length > 0 ? Math.min(...next) : -1;
      order.splice(at < 0 ? order.length : at, 0, card);
    }
  }
  return order;
}

/** The tab a card is in, given the cards the user moved to the other one. */
export function tabOfCard(
  card: PanelCard,
  moved: readonly PanelCard[],
): PanelTab {
  const first = FIRST_PLACES.session.includes(card) ? "session" : "project";
  return moved.includes(card) ? OTHER_TAB[first] : first;
}

/** The order after `card` moves in front of `before`, or to the end. */
export function movedCard(
  order: readonly PanelCard[],
  card: PanelCard,
  before: PanelCard | undefined,
): PanelCard[] {
  const rest = order.filter((c) => c !== card);
  const at = before === undefined ? -1 : rest.indexOf(before);
  return at < 0
    ? [...rest, card]
    : [...rest.slice(0, at), card, ...rest.slice(at)];
}

function toggled<T>(list: readonly T[], item: T): T[] {
  return list.includes(item) ? list.filter((i) => i !== item) : [...list, item];
}

export interface PanelState {
  open: () => boolean;
  width: () => number;
  collapsed: (card: PanelFold) => boolean;
  /** The account's starred skill names. */
  favourites: (account: AccountId) => readonly string[];
  /** Hidden until the PR changes after it was dismissed. */
  isDismissed: (key: string, updated: string) => boolean;
  dismiss: (key: string, updated: string) => void;
  error: () => string | undefined;
  toggle: () => void;
  toggleCard: (card: PanelFold) => void;
  toggleFavourite: (account: AccountId, skill: string) => void;
  /** The card's place in the panel, for its CSS order. */
  orderOf: (card: PanelCard) => number;
  /** The user moved cards out of their first places. */
  reordered: () => boolean;
  moveCard: (card: PanelCard, before: PanelCard | undefined) => void;
  /** Back to each card's first tab and place. */
  resetOrder: () => void;
  tab: () => PanelTab;
  showTab: (tab: PanelTab) => void;
  tabOf: (card: PanelCard) => PanelTab;
  /** To the other tab, which opens with `follow`. */
  sendCard: (card: PanelCard, to: PanelTab, follow?: boolean) => void;
  /** While dragging; `save` when the drag ends. */
  drag: (width: number) => void;
  save: () => void;
}

/** The panel's saved state, changed at once on screen and saved one write at a time, the latest last. */
export function createPanelState(
  profiles: () => Profiles | undefined,
  changed: (fresh: Profiles) => void,
): PanelState {
  // Ahead of the saved profiles while a change is on its way, so the panel follows the click at once.
  const [local, setLocal] = createSignal<PanelPrefs>();
  const [error, setError] = createSignal<string>();
  const prefs = () => local() ?? profiles()?.panel ?? CLOSED;
  let saving = false;
  let waiting = false;
  // Raised on every local change, so a reply never drops a change made after its save was sent.
  let edits = 0;
  const edit = (next: PanelPrefs) => {
    edits += 1;
    setLocal(next);
  };
  const send = () => {
    const next = untrack(prefs);
    const sent = edits;
    saving = true;
    setPanel(next)
      .then(
        (saved) => {
          setError(undefined);
          changed(saved);
          if (edits === sent) setLocal(undefined);
        },
        (failure: unknown) => {
          setError(String(failure));
          // A newer change gets its own try; with none, show what is saved.
          if (edits === sent) setLocal(undefined);
        },
      )
      .finally(() => {
        saving = false;
        if (waiting) {
          waiting = false;
          send();
        }
      });
  };
  const save = () => {
    if (saving) waiting = true;
    else send();
  };
  const change = (next: PanelPrefs) => {
    edit(next);
    save();
  };

  return {
    open: () => prefs().open,
    width: () => prefs().width ?? PANEL_DEFAULT,
    collapsed: (card) =>
      FOLDED_AT_FIRST.includes(card)
        ? !prefs().expanded.includes(card)
        : prefs().collapsed.includes(card),
    favourites: (account) => prefs().favourites[String(account)] ?? [],
    isDismissed: (key, updated) => prefs().dismissed?.[key] === updated,
    dismiss: (key, updated) => {
      const now = untrack(prefs);
      change({ ...now, dismissed: { ...now.dismissed, [key]: updated } });
    },
    error,
    toggle: () => {
      const now = untrack(prefs);
      change({ ...now, open: !now.open });
    },
    toggleCard: (card) => {
      const now = untrack(prefs);
      change(
        FOLDED_AT_FIRST.includes(card)
          ? { ...now, expanded: toggled(now.expanded, card) }
          : { ...now, collapsed: toggled(now.collapsed, card) },
      );
    },
    toggleFavourite: (account, skill) => {
      const now = untrack(prefs);
      const key = String(account);
      const favourites = {
        ...now.favourites,
        [key]: toggled(now.favourites[key] ?? [], skill),
      };
      change({ ...now, favourites });
    },
    orderOf: (card) => fullOrder(prefs().order ?? []).indexOf(card),
    reordered: () =>
      (prefs().order ?? []).length > 0 || (prefs().moved ?? []).length > 0,
    moveCard: (card, before) => {
      const now = untrack(prefs);
      const next = movedCard(fullOrder(now.order ?? []), card, before);
      const same = next.every((c, i) => c === CARD_ORDER[i]);
      change({ ...now, order: same ? [] : next });
    },
    resetOrder: () => {
      change({ ...untrack(prefs), order: [], moved: [] });
    },
    tab: () => prefs().tab ?? "project",
    showTab: (tab) => {
      const now = untrack(prefs);
      if (now.open && (now.tab ?? "project") === tab) return;
      change({ ...now, open: true, tab });
    },
    tabOf: (card) => tabOfCard(card, prefs().moved ?? []),
    sendCard: (card, to, follow = false) => {
      const now = untrack(prefs);
      const moved = now.moved ?? [];
      if (tabOfCard(card, moved) === to) return;
      change({
        ...now,
        moved: toggled(moved, card),
        ...(follow ? { tab: to } : {}),
      });
    },
    drag: (width) => {
      edit({ ...untrack(prefs), width });
    },
    save,
  };
}
