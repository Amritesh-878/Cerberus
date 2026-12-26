import { createSignal, For, onCleanup, onMount, Show } from "solid-js";

import { type Profiles, savedColor } from "./accounts";
import { AccountTag } from "./AccountTag";
import { Note } from "./Cards";
import { ChevronIcon } from "./icons";
import { readingTime } from "./live";
import type { PanelState } from "./panelPrefs";
import {
  type AccountTokens,
  cacheText,
  costText,
  type Range,
  RANGES,
  rowsCostText,
  type Tokens,
  tokensText,
  usageTokens,
} from "./tokens";

/** Read again this often while shown, since chats keep writing. */
export const TOKENS_EVERY_MS = 5 * 60_000;

function TokensLine(props: { tokens: Tokens }) {
  return (
    <div class="token-detail" title={cacheText(props.tokens)}>
      {tokensText(props.tokens)}
    </div>
  );
}

/** Tokens per account and model for today, 7 or 30 days, with an API price estimate; folded to its total at first. */
export function TokenUsage(props: { profiles: Profiles; state: PanelState }) {
  const [counts, setCounts] = createSignal<AccountTokens[]>();
  const [countedAt, setCountedAt] = createSignal<number>();
  const [error, setError] = createSignal<string>();
  const [range, setRange] = createSignal<Range>("today");
  const load = () => {
    usageTokens().then(
      (found) => {
        setCounts(found);
        setCountedAt(Date.now());
        setError(undefined);
      },
      (failed: unknown) => setError(String(failed)),
    );
  };
  onMount(() => {
    load();
    const timer = setInterval(load, TOKENS_EVERY_MS);
    onCleanup(() => {
      clearInterval(timer);
    });
  });
  const nameOf = (id: number) =>
    props.profiles.accounts.find((a) => a.id === id)?.name ?? "An account";
  const used = () =>
    (counts() ?? []).filter((account) => account[range()].length > 0);

  const open = () => !props.state.collapsed("tokens");
  // The folded line: the range and every account's total for it, once counted.
  const summary = () => {
    const found = counts();
    if (!found) return undefined;
    const picked = range();
    const label = RANGES.find((choice) => choice.id === picked)?.label;
    const rows = found.flatMap((account) => account[picked]);
    const cost = rows.length === 0 ? "no replies" : rowsCostText(rows);
    return `${label ?? ""} ${cost}`;
  };

  const counted = () => {
    const at = countedAt();
    return open() || at === undefined
      ? undefined
      : `counted ${readingTime(at)}`;
  };

  return (
    <section
      class="token-usage"
      classList={{ folded: !open() }}
      aria-label="Tokens"
    >
      <div class="token-head">
        <button
          type="button"
          class="token-fold"
          aria-expanded={open()}
          title={counted()}
          onClick={() => {
            props.state.toggleCard("tokens");
          }}
        >
          Tokens
          <ChevronIcon />
          <Show when={!open() && summary()}>
            {(text) => <span class="token-summary">{text()}</span>}
          </Show>
        </button>
        <Show when={open()}>
          <span class="token-ranges" role="group" aria-label="Range">
            <For each={RANGES}>
              {(choice) => (
                <button
                  type="button"
                  class="token-range"
                  aria-pressed={range() === choice.id}
                  onClick={() => setRange(choice.id)}
                >
                  {choice.label}
                </button>
              )}
            </For>
          </span>
        </Show>
      </div>
      <Show when={error()}>{(message) => <Note>{message()}</Note>}</Show>
      <Show when={open()}>
        <Show
          when={counts()}
          fallback={
            <Show when={error() === undefined}>
              <Note>Counting tokens…</Note>
            </Show>
          }
        >
          <For each={used()} fallback={<Note>No replies in this range</Note>}>
            {(account) => {
              const rows = () => account[range()];
              const only = () => (rows().length === 1 ? rows()[0] : undefined);
              return (
                <div class="token-account">
                  <div class="token-account-head">
                    <AccountTag
                      name={nameOf(account.account)}
                      id={account.account}
                      color={savedColor(props.profiles, account.account)}
                    />
                    <span class="token-name">{nameOf(account.account)}</span>
                    <Show when={only()}>
                      {(row) => <span class="token-model">{row().model}</span>}
                    </Show>
                    <span class="token-cost">{rowsCostText(rows())}</span>
                  </div>
                  <Show
                    when={only()}
                    fallback={
                      <For each={rows()}>
                        {(row) => (
                          <>
                            <div class="token-row">
                              <span class="token-model">{row.model}</span>
                              <span class="token-cost">
                                {costText(row.cost)}
                              </span>
                            </div>
                            <TokensLine tokens={row.tokens} />
                          </>
                        )}
                      </For>
                    }
                  >
                    {(row) => <TokensLine tokens={row().tokens} />}
                  </Show>
                </div>
              );
            }}
          </For>
          <p class="token-note">API price estimate, not your bill</p>
        </Show>
      </Show>
    </section>
  );
}
