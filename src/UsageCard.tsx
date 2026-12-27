import {
  createSignal,
  For,
  Index,
  type JSX,
  Match,
  onCleanup,
  Show,
  Switch,
} from "solid-js";

import {
  accountColor,
  type AccountId,
  type Profiles,
  savedColor,
} from "./accounts";
import { AccountTag } from "./AccountTag";
import { Card } from "./Cards";
import {
  currentUse,
  meterLevel,
  type Pool,
  type Segment,
  segmentText,
  staleReading,
} from "./live";
import type { PanelState } from "./panelPrefs";
import { TokenUsage } from "./TokenUsage";
import {
  FIVE_HOUR_EMPTY,
  readingsNote,
  segmentsOf,
  type UseCell,
  usageRow,
  usageRowTitle,
} from "./usageRows";
import { Note } from "./ui/Form";

/** Seconds since the epoch, ticking once a minute so a window that resets leaves the meter. */
export function createClock() {
  const read = () => Math.floor(Date.now() / 1000);
  const [now, setNow] = createSignal(read());
  const timer = setInterval(() => setNow(read()), 60_000);
  onCleanup(() => {
    clearInterval(timer);
  });
  return now;
}

/** The account a pointer or focus is on, shared by its segments and its row. */
interface Linked {
  account: () => AccountId | undefined;
  point: (account: AccountId | undefined) => void;
  focus: (account: AccountId | undefined) => void;
}

function linkHandlers(linked: Linked, account: () => AccountId) {
  return {
    onPointerEnter: () => {
      linked.point(account());
    },
    onPointerLeave: () => {
      linked.point(undefined);
    },
    onFocus: () => {
      linked.focus(account());
    },
    onBlur: () => {
      linked.focus(undefined);
    },
  };
}

/** One window's bar: a segment per account in its colour, in the accounts' order, so each keeps its slot. */
export function PoolBar(props: {
  label: string;
  segments: Segment[];
  nameOf: (account: AccountId) => string;
  colorOf: (account: AccountId) => string;
  warnAt: number;
  nowS: number;
  /** Set where each segment has a row of its own to mark. */
  linked?: Linked;
}) {
  return (
    <div class="pool-line">
      <span class="usage-name">{props.label}</span>
      <div
        class="pool-bar"
        role="group"
        aria-label={`${props.label} use by account`}
      >
        {/* By position, so a live update keeps each segment, its focus and its title. */}
        <Index each={props.segments}>
          {(segment) => {
            const used = () => currentUse(segment(), props.nowS);
            const text = () =>
              segmentText(
                props.nameOf(segment().account),
                segment(),
                props.nowS,
              );
            const level = () => {
              const now = used();
              return now === null ? "ok" : meterLevel(now, props.warnAt);
            };
            return (
              <span
                class="pool-seg"
                classList={{
                  unread: used() === null,
                  kept: staleReading(segment(), props.nowS),
                  linked: props.linked?.account() === segment().account,
                  warn: level() === "warn",
                  full: level() === "full",
                }}
                tabIndex={0}
                role="meter"
                title={text()}
                aria-label={`${props.label} · ${text()}`}
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={Math.round(used() ?? 0)}
                {...(props.linked
                  ? linkHandlers(props.linked, () => segment().account)
                  : {})}
              >
                <span class="pool-track">
                  <span
                    class="pool-fill"
                    style={{
                      width: `${String(Math.min(100, used() ?? 0))}%`,
                      background:
                        level() === "ok"
                          ? props.colorOf(segment().account)
                          : undefined,
                    }}
                  />
                </span>
              </span>
            );
          }}
        </Index>
      </div>
    </div>
  );
}

function UseText(props: {
  column: "usage-five" | "usage-week";
  cell: UseCell | null;
  empty: string;
}) {
  return (
    <span
      class="usage-use"
      classList={{
        [props.column]: true,
        none: props.cell === null,
        warn: props.cell?.level === "warn",
        full: props.cell?.level === "full",
      }}
    >
      {props.cell?.text ?? props.empty}
    </span>
  );
}

export function UsageHead() {
  return (
    <div class="usage-row usage-row-head" aria-hidden="true">
      <span class="usage-five">5-hour</span>
      <span class="usage-week">Weekly</span>
      <span
        class="usage-reset"
        title="When the 5-hour window resets; each row's tooltip has the weekly reset"
      >
        Resets
      </span>
    </div>
  );
}

/** Both percents and the 5-hour reset in one row, or why there are none. */
export function UsageLine(props: {
  name: string;
  icon: JSX.Element;
  fiveHour: Segment | undefined;
  weekly: Segment | undefined;
  nowS: number;
  warnAt: number;
  marked?: boolean;
  handlers?: ReturnType<typeof linkHandlers>;
}) {
  const row = () =>
    usageRow(props.fiveHour, props.weekly, props.nowS, props.warnAt);
  const read = () => {
    const now = row();
    return now.kind === "read" ? now : undefined;
  };
  const unread = () => {
    const now = row();
    return now.kind === "unread" ? now.text : undefined;
  };
  const title = () =>
    usageRowTitle(props.name, props.fiveHour, props.weekly, props.nowS);
  return (
    <div
      class="usage-row"
      classList={{
        linked: props.marked === true,
        kept: read()?.stale === true,
      }}
      role="listitem"
      tabIndex={0}
      title={title()}
      aria-label={title()}
      {...props.handlers}
    >
      <span class="usage-account">
        {props.icon}
        <span class="usage-account-name">{props.name}</span>
      </span>
      <Switch>
        <Match when={row().kind === "silent"}>
          <span class="usage-why">doesn't report usage</span>
        </Match>
        <Match when={unread()}>
          {(text) => <span class="usage-why">{text()}</span>}
        </Match>
        <Match when={read()}>
          {(now) => (
            <>
              <UseText
                column="usage-five"
                cell={now().fiveHour}
                empty={FIVE_HOUR_EMPTY}
              />
              <UseText column="usage-week" cell={now().weekly} empty="none" />
              <span class="usage-reset">{now().resets}</span>
            </>
          )}
        </Match>
      </Switch>
    </div>
  );
}

/** One row per account under the bars. */
function UsageRows(props: {
  profiles: Profiles;
  pool: Pool;
  nowS: number;
  linked: Linked;
}) {
  return (
    <>
      <div class="usage-rows" role="list" aria-label="Use by account">
        <UsageHead />
        <For each={props.profiles.accounts}>
          {(account) => (
            <UsageLine
              name={account.name}
              icon={<AccountTag id={account.id} color={account.color} />}
              fiveHour={segmentsOf(props.pool, account.id).fiveHour}
              weekly={segmentsOf(props.pool, account.id).weekly}
              nowS={props.nowS}
              warnAt={props.profiles.warnAt}
              marked={props.linked.account() === account.id}
              handlers={linkHandlers(props.linked, () => account.id)}
            />
          )}
        </For>
      </div>
      <Show
        when={readingsNote(props.profiles.accounts, props.pool, props.nowS)}
      >
        {(note) => <p class="usage-kept">{note()}</p>}
      </Show>
    </>
  );
}

/** Each window as one bar with a segment per account, then a row per account with its use and reset. */
export function UsageCard(props: {
  profiles: Profiles;
  pool: Pool;
  state: PanelState;
}) {
  const now = createClock();
  // Kept apart, so the pointer leaving a focused segment still leaves its row marked.
  const [pointed, setPointed] = createSignal<AccountId>();
  const [focused, setFocused] = createSignal<AccountId>();
  const nameOf = (id: AccountId) =>
    props.profiles.accounts.find((a) => a.id === id)?.name ?? "An account";
  const colorOf = (id: AccountId) =>
    accountColor(id, savedColor(props.profiles, id));
  const linked: Linked = {
    account: () => pointed() ?? focused(),
    point: setPointed,
    focus: setFocused,
  };
  return (
    <Card
      id="usage"
      title="Usage"
      hint="Plan limits from each account's latest reply in a Cerberus tab; use in another app or on claude.ai shows after the next reply here"
      state={props.state}
    >
      <Show
        when={props.profiles.live}
        fallback={<Note>Live cards are off in Settings</Note>}
      >
        <Show
          when={props.profiles.accounts.length > 0}
          fallback={<Note>No accounts</Note>}
        >
          <div class="usage-pool">
            <PoolBar
              label="5-hour"
              segments={props.pool.fiveHour}
              nameOf={nameOf}
              colorOf={colorOf}
              warnAt={props.profiles.warnAt}
              nowS={now()}
              linked={linked}
            />
            <PoolBar
              label="Weekly"
              segments={props.pool.sevenDay}
              nameOf={nameOf}
              colorOf={colorOf}
              warnAt={props.profiles.warnAt}
              nowS={now()}
              linked={linked}
            />
            <UsageRows
              profiles={props.profiles}
              pool={props.pool}
              nowS={now()}
              linked={linked}
            />
          </div>
        </Show>
      </Show>
      <Show when={props.profiles.accounts.length > 0}>
        <TokenUsage profiles={props.profiles} state={props.state} />
      </Show>
    </Card>
  );
}
