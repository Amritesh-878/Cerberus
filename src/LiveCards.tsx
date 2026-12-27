import { Show } from "solid-js";

import { Card } from "./Cards";
import { percentText, type TabLive } from "./live";
import type { PanelState } from "./panelPrefs";
import { Button } from "./ui/Button";

function Bar(props: {
  used: number;
  label: string;
  title?: string;
  /** The fill's colour; a `warn` or `full` level overrides it. */
  color?: string;
  level?: "ok" | "warn" | "full";
}) {
  return (
    <div
      class="meter"
      title={props.title}
      classList={{
        warn: props.level === "warn",
        full: props.level === "full",
      }}
      role="meter"
      aria-label={props.label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(props.used)}
    >
      <span
        style={{
          width: `${String(Math.min(100, props.used))}%`,
          background: props.level === "ok" ? props.color : undefined,
        }}
      />
    </div>
  );
}

/** The shown chat's context use in one row, and a Compact that types `/compact` for the user to send. */
export function ContextCard(props: {
  live: TabLive | undefined;
  liveOn: boolean;
  canType: boolean;
  state: PanelState;
  onCompact: () => void;
}) {
  const context = () => props.live?.context ?? null;
  // Why there is no meter yet, or nothing when there is one.
  const why = () => {
    if (!props.liveOn) return "Live cards are off in Settings";
    const live = props.live;
    if (!live) return "Restart the chat to show context";
    if (live.keptTheirs) {
      return "Your status line runs in PowerShell, so this chat can't report";
    }
    return context() === null
      ? "Shows after the chat's first reply"
      : undefined;
  };
  return (
    <Card
      id="context"
      title="Context"
      fixed
      meta={(() => {
        const used = context();
        return used === null || why() !== undefined
          ? undefined
          : percentText(used);
      })()}
      inline={
        <Show
          // Wrapped, since a bare 0% would read as false and hide the bar.
          when={(() => {
            const used = context();
            return used === null || why() !== undefined ? undefined : { used };
          })()}
        >
          {(found) => (
            <Bar
              used={found().used}
              label="Context used"
              title={props.live?.model ?? undefined}
            />
          )}
        </Show>
      }
      action={
        <Button
          size="small"
          class="card-compact"
          disabled={!props.canType}
          title={
            props.canType
              ? "Types /compact for you to send"
              : "Open the running chat to compact it"
          }
          onClick={() => {
            props.onCompact();
          }}
        >
          Compact
        </Button>
      }
      note={why()}
      state={props.state}
    />
  );
}
