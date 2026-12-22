import {
  createSignal,
  For,
  Index,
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
import { Card, Note } from "./Cards";
import { AccountDot } from "./icons";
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

/** Seconds since the epoch, ticking once a minute so a window that resets leaves the meter. */
function createClock() {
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
function PoolBar(props: {
  label: string;
  segments: Segment[];
  profiles: Profiles;
  nowS: number;
  linked: Linked;
}) {
  const nameOf = (id: number) =>
    props.profiles.accounts.find((a) => a.id === id)?.name ?? "An account";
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
              segmentText(nameOf(segment().account), segment(), props.nowS);
            const level = () => {
              const now = used();
              return now === null
                ? "ok"
                : meterLevel(now, props.profiles.warnAt);
            };
            return (
              <span
                class="pool-seg"
                classList={{
                  unread: used() === null,
                  kept: staleReading(segment(), props.nowS),
                  linked: props.linked.account() === segment().account,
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
                {...linkHandlers(props.linked, () => segment().account)}
              >
                <span class="pool-track">
                  <span
                    class="pool-fill"
                    style={{
                      width: `${String(Math.min(100, used() ?? 0))}%`,
                      background:
                        level() === "ok"
                          ? accountColor(
                              segment().account,
                              savedColor(props.profiles, segment().account),
                            )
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

function UseText(props: { cell: UseCell | null; empty: string }) {
  return (
    <span
      class="usage-use"
      classList={{
        none: props.cell === null,
        warn: props.cell?.level === "warn",
        full: props.cell?.level === "full",
      }}
    >
      {props.cell?.text ?? props.empty}
    </span>
  );
}

/** One row per account under the bars: both percents and the sooner reset, or why there are none. */
function UsageRows(props: {
  profiles: Profiles;
  pool: Pool;
  nowS: number;
  linked: Linked;
}) {
  return (
    <>
      <div class="usage-rows" role="list" aria-label="Use by account">
        <div class="usage-row usage-row-head" aria-hidden="true">
          <span />
          <span />
          <span>5-hour</span>
          <span>Weekly</span>
          <span title="When the 5-hour window resets; each row's tooltip has the weekly reset">
            Resets
          </span>
        </div>
        <For each={props.profiles.accounts}>
          {(account) => {
            const segments = () => segmentsOf(props.pool, account.id);
            const row = () =>
              usageRow(
                segments().fiveHour,
                segments().weekly,
                props.nowS,
                props.profiles.warnAt,
              );
            const read = () => {
              const now = row();
              return now.kind === "read" ? now : undefined;
            };
            const unread = () => {
              const now = row();
              return now.kind === "unread" ? now.text : undefined;
            };
            const title = () =>
              usageRowTitle(
                account.name,
                segments().fiveHour,
                segments().weekly,
                props.nowS,
              );
            return (
              <div
                class="usage-row"
                classList={{
                  linked: props.linked.account() === account.id,
                  kept: read()?.stale === true,
                }}
                role="listitem"
                tabIndex={0}
                title={title()}
                aria-label={title()}
                {...linkHandlers(props.linked, () => account.id)}
              >
                <AccountDot id={account.id} color={account.color} />
                <span class="usage-account">{account.name}</span>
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
                          cell={now().fiveHour}
                          empty={FIVE_HOUR_EMPTY}
                        />
                        <UseText cell={now().weekly} empty="none" />
                        <span class="usage-reset">{now().resets}</span>
                      </>
                    )}
                  </Match>
                </Switch>
              </div>
            );
          }}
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
        fallback={<Note>Live cards are off in Accounts</Note>}
      >
        <Show
          when={props.profiles.accounts.length > 0}
          fallback={<Note>No accounts</Note>}
        >
          <div class="usage-pool">
            <PoolBar
              label="5-hour"
              segments={props.pool.fiveHour}
              profiles={props.profiles}
              nowS={now()}
              linked={linked}
            />
            <PoolBar
              label="Weekly"
              segments={props.pool.sevenDay}
              profiles={props.profiles}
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
