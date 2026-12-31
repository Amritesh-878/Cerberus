import { batch, createEffect, createSignal, untrack } from "solid-js";

import type { ChatInputs } from "./chatInput";
import { handoffMessage, handoffOffer, type HandoffWait } from "./handoff";
import {
  type BridgeSnapshot,
  decide,
  type Decided,
  type Decision,
  discard,
  typeIn,
} from "./messaging";
import { agyUpdate } from "./pty";
import type { Prefills, WaitingLine } from "./startTask";
import { runsChat } from "./tab";
import type { Tabs } from "./tabsState";
import {
  type HandoffState,
  setHandoff,
  type TabId,
  type TreeTab,
} from "./tree";

/** What decides the road between two tabs. */
interface End {
  program: string;
  account: number | undefined;
}

interface PlannerWait {
  on: "planner";
  planner: TabId;
  /** The planner's chat the line is for. */
  chat: number;
  /** The coder as it was, for when its tab closes first. */
  from: End;
  line: WaitingLine;
}

interface ApprovalWait {
  on: "approval";
  offer: number | undefined;
  /** `asked` until the popup has it, and `unconfirmed` once it is in an inbox but was not seen there. */
  step: "asked" | "shown" | "deciding" | "unconfirmed";
}

type Wait = { on: "message" } | PlannerWait | ApprovalWait;

const NOT_SENT = "Handoff not sent.";
const SEND_AGAIN = "press Send to planner again";

const endOf = (tab: TreeTab): End => ({
  program: tab.launch.program,
  account: tab.launch.account?.id,
});

// An Antigravity chat has no account to link, so the popup could never deliver from or to it.
const needsApproval = (from: End, to: End) =>
  from.program !== "agy" && to.program !== "agy" && from.account !== to.account;

/** A shell left by a typed chat that saved nothing has no chat to tell; an ended chat can still be resumed. */
export function hasChat(tab: TreeTab | undefined): tab is TreeTab {
  return tab !== undefined && runsChat(tab.launch.program);
}

/** Sends a coder tab's handoff to its planner and follows it there; the tree says `sent` only once it is typed or delivered, and `ready` until then. */
export function createHandoffSend(deps: {
  tabs: Tabs;
  inputs: ChatInputs;
  prefills: Prefills;
  /** Tabs whose chat is on its way to another account. */
  moving: () => ReadonlyMap<TabId, string>;
  messages: () => BridgeSnapshot;
  /** Says at once why a press could not send. */
  failed: (reason: string) => void;
}) {
  const { tabs, inputs, prefills } = deps;
  const { tree, setTree, tabById } = tabs;
  // Only in memory: a handoff still waiting when Cerberus closes is ready again.
  const [waits, setWaits] = createSignal<ReadonlyMap<TabId, Wait>>(new Map());
  const setWait = (id: TabId, wait: Wait | undefined) => {
    setWaits((all) => {
      const next = new Map(all);
      if (wait) next.set(id, wait);
      else next.delete(id);
      return next;
    });
  };
  const mark = (id: TabId, state: HandoffState) => {
    const handoff = tabById(id)?.handoff;
    if (handoff) setTree(setHandoff(tree(), id, { ...handoff, state }));
  };
  const sent = (id: TabId) => {
    batch(() => {
      setWait(id, undefined);
      mark(id, "sent");
    });
  };
  /** Ready again, with the reason on the coder's tab. */
  const giveUp = (id: TabId, why: string) => {
    const wait = untrack(waits).get(id);
    if (wait?.on === "planner") prefills.drop(wait.planner, wait.line);
    setWait(id, undefined);
    if (tabById(id)) tabs.setAlert(id, `${NOT_SENT} ${why}.`);
    else if (wait?.on === "planner" && tabById(wait.planner)) deps.failed(why);
  };

  const offer = (id: TabId, planner: TabId, text: string, late = false) => {
    const wait: ApprovalWait = {
      on: "approval",
      offer: undefined,
      step: "asked",
    };
    setWait(id, wait);
    handoffOffer(id, planner, text).then(
      (number) => {
        if (waits().get(id) === wait) setWait(id, { ...wait, offer: number });
      },
      (error: unknown) => {
        if (waits().get(id) !== wait) return;
        if (late) giveUp(id, String(error));
        else {
          setWait(id, undefined);
          deps.failed(String(error));
        }
      },
    );
  };

  /** Either tab may have changed account or program while the line waited. */
  const due = (id: TabId): boolean => {
    const wait = waits().get(id);
    if (wait?.on !== "planner") return false;
    const coder = tabById(id);
    const planner = tabById(wait.planner);
    if (!planner) return false;
    if (!needsApproval(coder ? endOf(coder) : wait.from, endOf(planner)))
      return true;
    if (coder) offer(id, planner.id, wait.line.text, true);
    else
      giveUp(
        id,
        "The planner is on another account now, and the coder tab that would ask is closed",
      );
    return false;
  };

  // Typed in for the user to send; a planner that isn't ready, has stopped or is moving accounts gets it once its chat is idle.
  const typeForPlanner = (coder: TreeTab, planner: TreeTab, text: string) => {
    const last = inputs.lastState.get(planner.id);
    // Text typed while the chat waits for an answer would land on its question.
    const ready =
      planner.launch.program === "agy"
        ? last === "idle"
        : last !== undefined && last !== "asking";
    // A stopped or moving pane keeps its typer and last state, though nothing there reads them.
    const up =
      ready &&
      inputs.typers.has(planner.id) &&
      tabs.isRunning(planner.id) &&
      !deps.moving().has(planner.id);
    // Behind a line that still waits, so two handoffs keep their order.
    if (up && !prefills.has(planner.id)) {
      inputs.typeLine(planner.id, text);
      sent(coder.id);
      return;
    }
    const wait: PlannerWait = {
      on: "planner",
      planner: planner.id,
      chat: tabs.chatOf(planner.id),
      from: endOf(coder),
      line: {
        text,
        due: () => due(coder.id),
        typed: () => {
          sent(coder.id);
        },
      },
    };
    prefills.add(planner.id, wait.line);
    setWait(coder.id, wait);
    if (planner.launch.program !== "agy" || last !== undefined) return;
    // One too old to be followed says nothing at all, so the line would wait for good.
    agyUpdate().then(
      (update) => {
        if (update === null || waits().get(coder.id) !== wait) return;
        giveUp(
          coder.id,
          `The planner's Antigravity CLI is too old to say when it is free. Update it, start the planner again, then ${SEND_AGAIN}`,
        );
      },
      (error: unknown) => {
        console.error("could not check Antigravity CLI's version:", error);
      },
    );
  };

  /** Why a waiting line can no longer be typed, if it can't. */
  const blocked = (id: TabId, wait: PlannerWait): string | undefined => {
    const coder = tabById(id);
    const planner = tabById(wait.planner);
    if (!planner) return "The planner tab closed first";
    if (coder && coder.parentId !== planner.id)
      return "This tab left its planner first";
    if (!hasChat(planner)) return "The planner's chat ended first";
    if (tabs.chatOf(planner.id) !== wait.chat)
      return `The planner tab is on another chat now. To send it there, ${SEND_AGAIN}`;
    if (tabs.unfollowed(planner.id))
      return `Antigravity CLI was too slow to say when the planner is free. Start the planner again, then ${SEND_AGAIN}`;
    return undefined;
  };
  createEffect(() => {
    for (const [id, wait] of waits()) {
      if (wait.on !== "planner") continue;
      const why = blocked(id, wait);
      if (why !== undefined)
        untrack(() => {
          giveUp(id, why);
        });
    }
  });
  // An offer that leaves the popup with no decision went with one of its two chats.
  createEffect(() => {
    const { pending, senderGone } = deps.messages();
    for (const [id, wait] of waits()) {
      if (wait.on !== "approval" || wait.offer === undefined) continue;
      const { offer: number, step } = wait;
      const inPopup = pending.some((p) => p.id === number);
      untrack(() => {
        if (step === "asked" && inPopup)
          setWait(id, { ...wait, step: "shown" });
        else if (step === "shown" && !inPopup) {
          // The popup itself says it when the coder's own chat closed.
          if (senderGone.includes(number)) setWait(id, undefined);
          else
            giveUp(
              id,
              `The planner's chat closed before you approved it. When it runs again, ${SEND_AGAIN}`,
            );
        }
      });
    }
  });
  tabs.whenClosed((id) => {
    // A line for the planner still goes there; an offer ends with the chat that made it.
    if (waits().get(id)?.on !== "planner") setWait(id, undefined);
  });

  const offered = (number: number): [TabId, ApprovalWait] | undefined => {
    for (const [id, wait] of waits())
      if (wait.on === "approval" && wait.offer === number) return [id, wait];
    return undefined;
  };
  const step = (number: number, to: ApprovalWait["step"]) => {
    const found = offered(number);
    if (found) setWait(found[0], { ...found[1], step: to });
  };
  const settle = (number: number, delivered: boolean) => {
    const found = offered(number);
    if (!found) return;
    if (delivered) sent(found[0]);
    else setWait(found[0], undefined);
  };

  return {
    /** What a coder tab's handoff waits for, if it is on its way. */
    waiting: (id: TabId): HandoffWait | undefined => {
      const wait = waits().get(id);
      if (wait?.on !== "approval") return wait && "planner";
      return wait.step === "unconfirmed" ? "planner" : "approval";
    },
    /** Takes a waiting line back; none once it is in the popup, which has its own Reject. */
    stopWaiting: (id: TabId): (() => void) | undefined => {
      const wait = waits().get(id);
      if (wait?.on !== "planner") return undefined;
      return () => {
        prefills.drop(wait.planner, wait.line);
        setWait(id, undefined);
      };
    },
    /** Tells the parent planner where the handoff is: typed in when either is on Antigravity or both share an account, else the approval popup. */
    send: (id: TabId, file: string) => {
      const tab = tabById(id);
      const parentId = tab?.parentId ?? null;
      const planner = parentId === null ? undefined : tabById(parentId);
      if (!tab || !planner || waits().has(id)) return;
      const known = tab.handoff?.file === file ? tab.handoff : undefined;
      setWait(id, { on: "message" });
      // About the last try, which this one replaces.
      if (tabs.alerts().get(id)?.text.startsWith(NOT_SENT))
        tabs.setAlert(id, undefined);
      handoffMessage(tab.launch.spec.cwd ?? "", file, known?.taskId ?? null)
        .then((message) => {
          batch(() => {
            setWait(id, undefined);
            // Read again: the planner may have closed, or the coder moved, while the core looked for the PR.
            const coder = tabById(id);
            if (!coder) return;
            const target =
              coder.parentId === planner.id ? tabById(planner.id) : undefined;
            if (!target) {
              deps.failed("The planner tab closed");
              return;
            }
            if (!hasChat(target)) {
              deps.failed("The planner tab has no chat to send it to");
              return;
            }
            setTree(
              setHandoff(tree(), id, {
                taskId: message.taskId,
                file,
                since: known?.since ?? Date.now(),
                state: "ready",
              }),
            );
            tabs.select(id);
            tabs.split.open(id, target.id);
            if (needsApproval(endOf(coder), endOf(target)))
              offer(id, target.id, message.text);
            else typeForPlanner(coder, target, message.text);
          });
        })
        .catch((error: unknown) => {
          setWait(id, undefined);
          deps.failed(String(error));
        });
    },
    /** The popup's own calls, followed so a handoff knows how its message ended. */
    popup: {
      decide: async (number: number, decision: Decision): Promise<Decided> => {
        step(number, "deciding");
        try {
          const decided = await decide(number, decision);
          if (decided.how === "unconfirmed") step(number, "unconfirmed");
          else
            settle(
              number,
              decided.how === "delivered" || decided.how === "prefilled",
            );
          return decided;
        } catch (error) {
          // Refused, as while the planner asks something; it waits in the popup unless its chat has gone.
          step(number, "shown");
          throw error;
        }
      },
      typeIn: async (number: number): Promise<Decided> => {
        const decided = await typeIn(number);
        settle(number, true);
        return decided;
      },
      discard: (number: number): Promise<void> => {
        // Never seen in the planner's chat, so it can be sent again.
        settle(number, false);
        return discard(number);
      },
    },
  };
}
