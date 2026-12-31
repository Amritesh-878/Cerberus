import { field, ptyCore } from "./harness";
import type { Decided } from "./messaging";
import type { SavedTab, SavedTree } from "./saved";

const CODE = String.raw`C:\code\alpha`;
export const HANDOFF = String.raw`C:\plans\completed\task-026.md`;
export const LINE = `TASK-026 handoff is ready: ${HANDOFF}. PR: https://github.com/o/r/pull/64`;
export const PASTED = `\x1b[200~${LINE}\x1b[201~`;

export function tree(
  options: { plannerAccount?: number; handoff?: boolean } = {},
): SavedTree {
  const coder: SavedTab = {
    id: 4,
    projectId: 1,
    parentId: 3,
    title: "TASK-026 · Handoff back",
    program: "claude",
    cwd: CODE,
    account: 1,
    ...(options.handoff === false
      ? {}
      : {
          handoff: {
            taskId: "TASK-026",
            file: HANDOFF,
            since: 1_800_000_000_000,
            state: "working" as const,
          },
        }),
  };
  return {
    projects: [{ id: 1, name: "alpha", folder: CODE }],
    tabs: [
      {
        id: 3,
        projectId: 1,
        parentId: null,
        title: "planner",
        program: "claude",
        cwd: CODE,
        account: options.plannerAccount ?? 1,
      },
      coder,
    ],
    nextId: 5,
  };
}

export function handoffCore(
  options: {
    tree?: SavedTree;
    /** What the core says about the handoff file, in order; the last answer repeats. */
    written?: boolean[];
    offerFails?: string;
    pick?: string | null;
    /** What the user's approval comes to, or the core's refusal to act on it. */
    decided?: Decided | Error;
    /** The update command the core names for an Antigravity CLI too old to follow. */
    agyUpdate?: string;
    /** Holds the message until it resolves, as a slow `gh` would. */
    holdMessage?: Promise<void>;
  } = {},
) {
  const pty = ptyCore();
  const calls: { cmd: string; args: unknown }[] = [];
  const writes: { id: unknown; data: string }[] = [];
  const saves: SavedTree[] = [];
  const written = [...(options.written ?? [false])];
  const record = (cmd: string, answer: (args: unknown) => unknown) => ({
    [cmd]: (args: unknown) => {
      calls.push({ cmd, args });
      return answer(args);
    },
  });
  return {
    pty,
    calls,
    writes,
    saves,
    called: (cmd: string) => calls.filter((c) => c.cmd === cmd),
    core: {
      ...pty.core,
      tree_load: () => ({ tree: options.tree ?? tree(), notice: null }),
      tree_save: (args: unknown) => {
        saves.push(field(args, "tree") as SavedTree);
      },
      pty_write: (args: unknown) => {
        writes.push({
          id: field(args, "id"),
          data: String(field(args, "data")),
        });
      },
      ...record("handoff_written", () =>
        written.length > 1 ? written.shift() : written[0],
      ),
      ...record("handoff_message", async (args) => {
        await options.holdMessage;
        const taskId = field(args, "taskId") as string | null;
        const id = taskId ?? "TASK-027";
        const file = String(field(args, "file"));
        return {
          taskId: id,
          text: `${id} handoff is ready: ${file}. PR: https://github.com/o/r/pull/64`,
        };
      }),
      ...record("handoff_offer", () => {
        if (options.offerFails) throw new Error(options.offerFails);
        return 1;
      }),
      ...record("bridge_decide", () => {
        if (options.decided instanceof Error) throw options.decided;
        return options.decided ?? { how: "rejected" };
      }),
      ...record("bridge_type_in", () => ({ how: "prefilled", from: 1, to: 2 })),
      ...record("bridge_discard", () => null),
      agy_update: () => options.agyUpdate ?? null,
      ...record("plugin:dialog|open", () => options.pick ?? null),
    },
  };
}

export function line(root: HTMLElement): string | undefined {
  return root.querySelector(".handoff-line")?.textContent ?? undefined;
}

export function savedHandoff(env: ReturnType<typeof handoffCore>) {
  return env.saves.at(-1)?.tabs.find((t) => t.id === 4)?.handoff;
}

export const views = (root: HTMLElement) =>
  [...root.querySelectorAll<HTMLElement>(".tab-view")].map((v) =>
    [...v.classList].filter((c) => c !== "tab-view").join(" "),
  );
