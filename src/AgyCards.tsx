import {
  createEffect,
  createMemo,
  createResource,
  createSignal,
  For,
  on,
  onCleanup,
  Show,
  untrack,
} from "solid-js";

import { AGY_WINDOWS, type AgyPlugin, agyPlugins, agyServers } from "./agy";
import { Card, Row } from "./Cards";
import { AntigravityIcon, PlugIcon, SkillIcon } from "./icons";
import type { Pool } from "./live";
import { FOCUS_SETTLE_MS } from "./panelFeed";
import type { PanelState } from "./panelPrefs";
import { createClock, PoolBar, UsageLine, UsageHead } from "./UsageCard";
import { readingsNote } from "./usageRows";
import { Note } from "./ui/Form";

const NAME = "Antigravity";
const COLOR = "var(--agy)";

/** Antigravity's two limits, in the bars and row a Claude account has; one Google login per machine, so there is one row. */
export function AgyUsageCard(props: {
  pool: Pool;
  liveOn: boolean;
  warnAt: number;
  state: PanelState;
}) {
  const now = createClock();
  const bar = { nameOf: () => NAME, colorOf: () => COLOR };
  return (
    <Card
      id="usage"
      title="Usage"
      hint="Antigravity's Gemini limits from the latest reply in a Cerberus tab; use elsewhere shows after the next reply here"
      state={props.state}
    >
      <Show
        when={props.liveOn}
        fallback={<Note>Live cards are off in Settings</Note>}
      >
        <div class="usage-pool">
          <PoolBar
            label="5-hour"
            segments={props.pool.fiveHour}
            warnAt={props.warnAt}
            nowS={now()}
            {...bar}
          />
          <PoolBar
            label="Weekly"
            segments={props.pool.sevenDay}
            warnAt={props.warnAt}
            nowS={now()}
            {...bar}
          />
          <div class="usage-rows" role="list" aria-label="Use">
            <UsageHead />
            <UsageLine
              name={NAME}
              icon={<AntigravityIcon size={8} />}
              fiveHour={props.pool.fiveHour[0]}
              weekly={props.pool.sevenDay[0]}
              nowS={now()}
              warnAt={props.warnAt}
            />
          </div>
          <Show when={readingsNote(AGY_WINDOWS, props.pool, now())}>
            {(note) => <p class="usage-kept">{note()}</p>}
          </Show>
        </div>
      </Show>
    </Card>
  );
}

/** What `agy` lists for a folder, asked for only while the card is open, and again when the window comes back. */
function createAgyList<T>(
  ask: (folder: string | null) => Promise<T[]>,
  props: { folder: string | null; focused: boolean; state: PanelState },
  card: "skills" | "connectors",
) {
  const [visits, setVisits] = createSignal(0);
  createEffect(
    on(
      () => props.focused,
      (focused) => {
        if (!focused) return;
        const timer = setTimeout(
          () => setVisits((n) => n + 1),
          FOCUS_SETTLE_MS,
        );
        onCleanup(() => {
          clearTimeout(timer);
        });
      },
      { defer: true },
    ),
  );
  // Text, so a change to anything else in the panel's settings is the same key and asks nothing.
  const asked = createMemo(() =>
    props.state.collapsed(card)
      ? undefined
      : JSON.stringify([props.folder, visits()]),
  );
  const [list] = createResource(asked, () => {
    const folder = untrack(() => props.folder);
    return ask(folder).then(
      (items) => ({ folder, items, error: undefined }),
      (error: unknown) => ({ folder, items: undefined, error: String(error) }),
    );
  });
  // A resource keeps its last answer while it asks again, and another folder's is not this one's.
  return () => {
    const last = list();
    return last?.folder === props.folder ? last : undefined;
  };
}

function onOff(enabled: boolean): string {
  return enabled ? "on" : "off";
}

function pluginDetail(plugin: AgyPlugin): string | null {
  return plugin.skills.length === 0 ? null : plugin.skills.join(", ");
}

/** Antigravity's plugins, which bring its skills, and whether each is on. */
export function AgySkillsCard(props: {
  folder: string | null;
  focused: boolean;
  state: PanelState;
}) {
  const list = createAgyList(agyPlugins, props, "skills");
  return (
    <Card
      id="skills"
      title="Skills"
      subtitle="Antigravity's plugins and the skills they bring"
      state={props.state}
    >
      <Show
        when={list()?.items}
        fallback={<Note>{list()?.error ?? "Reading…"}</Note>}
      >
        {(found) => (
          <For each={found()} fallback={<Note>No plugins</Note>}>
            {(plugin) => (
              <Row
                icon={<SkillIcon />}
                text={plugin.name}
                detail={pluginDetail(plugin)}
                title={pluginDetail(plugin) ?? undefined}
                meta={onOff(plugin.enabled)}
              />
            )}
          </For>
        )}
      </Show>
    </Card>
  );
}

/** The MCP servers Antigravity is set up with, and whether each is on. */
export function AgyConnectorsCard(props: {
  folder: string | null;
  focused: boolean;
  state: PanelState;
}) {
  const list = createAgyList(agyServers, props, "connectors");
  return (
    <Card
      id="connectors"
      title="Connectors"
      subtitle="MCP servers set up in Antigravity"
      state={props.state}
    >
      <Show
        when={list()?.items}
        fallback={<Note>{list()?.error ?? "Reading…"}</Note>}
      >
        {(found) => (
          <For each={found()} fallback={<Note>None configured</Note>}>
            {(server) => (
              <Row
                icon={<PlugIcon />}
                text={server.name}
                meta={onOff(server.enabled)}
              />
            )}
          </For>
        )}
      </Show>
    </Card>
  );
}
