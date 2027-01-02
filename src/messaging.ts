import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { createSignal, onCleanup, onMount } from "solid-js";

import { createBriefly } from "./briefly";
import type { Draft } from "./services";

/** A message from one tab to another that the user has to approve: between accounts, or from or to Gemini. */
export interface PendingMessage {
  id: number;
  from: number;
  to: number;
  text: string;
  /** Written by the tab's Antigravity chat, which can read the target's answers once it is approved. */
  antigravity: boolean;
  /** For an Antigravity chat, so its text goes to Google. */
  toAntigravity: boolean;
}

/** `prefillOnly`: approved messages are typed into the tab for the user to send; `off`: its helper never started or ended. */
export type MessagesNote = "prefillOnly" | "off";

/** Why a tab's messages are prefill only, as the core found it. */
export type NoteWhy = "platform" | "noInbox" | "version";

export interface TabNote {
  tab: number;
  note: MessagesNote;
  why?: NoteWhy | null;
}

export interface BridgeSnapshot {
  pending: PendingMessage[];
  notes: TabNote[];
  /** Recent messages dropped because the chat that sent them is gone. */
  senderGone: number[];
  /** Services that chats ask to add. */
  services: ServiceAsk[];
}

/** A service one tab's chat asks to add; nothing is saved or run until the user approves it. */
export interface ServiceAsk {
  id: number;
  tab: number;
  /** Asked by the tab's Antigravity chat. */
  antigravity: boolean;
  draft: Draft;
  /** Approved, and being saved. */
  busy: boolean;
}

export type Verdict = { kind: "approve"; draft: Draft } | { kind: "reject" };

export type Decision = { kind: "approve"; text: string } | { kind: "reject" };

export type Decided =
  | { how: "delivered"; from: number; to: number }
  | { how: "prefilled"; from: number; to: number }
  | { how: "unconfirmed"; id: number; from: number; to: number }
  | {
      how: "waiting";
      id: number;
      from: number;
      to: number;
      /** What an Antigravity chat has to do first; `null` once the message is under way. */
      why: "step" | "turn" | "tools" | "question" | "draft" | "away" | null;
    }
  | { how: "rejected" }
  | { how: "failed"; reason: string }
  /** An unconfirmed one can't be typed in any more; it may have arrived all the same. */
  | { how: "tooLate" };

/** What became of a message that was still on its way when it was approved, or what it waits for now. */
export interface Landed {
  id: number;
  decided: Decided;
}

export function decide(id: number, decision: Decision): Promise<Decided> {
  return invoke<Decided>("bridge_decide", { id, decision });
}

/** Adds and starts the service, or tells the chat no; fails with the reason when it can't be added. */
export function decideService(id: number, verdict: Verdict): Promise<void> {
  return invoke("bridge_decide_service", { id, verdict });
}

/** Types a message that never showed into the target's input box, or has it wait until that is free. */
export function typeIn(id: number): Promise<Decided> {
  return invoke<Decided>("bridge_type_in", { id });
}

/** Drops the text kept for **Type it in instead** once the user closes its notice. */
export function discard(id: number): Promise<void> {
  return invoke("bridge_discard", { id });
}

const LABELS: Record<MessagesNote, string> = {
  prefillOnly: "messages: prefill only",
  off: "messages off",
};

const TYPED_IN = "Approved messages are typed in for you to send";

const TITLES: Record<NoteWhy | "off" | "unknown", string> = {
  platform: `${TYPED_IN}. Direct delivery works on Windows only for now.`,
  noInbox: `${TYPED_IN}. This Claude Code has no inbox.`,
  version: `${TYPED_IN}. Cerberus doesn't know this Claude Code's inbox (2.1.317 or later works). Update it and reopen the tab.`,
  unknown: `${TYPED_IN}. This Claude Code can't take them directly.`,
  off: "The message helper isn't running, so this tab can't message other accounts.",
};

/** The note's label and the tooltip that says why, in plain words. */
export function noteText(note: TabNote): { label: string; title: string } {
  const title =
    note.note === "off" ? TITLES.off : TITLES[note.why ?? "unknown"];
  return { label: LABELS[note.note], title };
}

/** How long a tab says another chat read its reply. */
export const READ_SHOWN_MS = 6000;

interface ReadBy {
  tab: number;
  /** The reading tab, as "account · project / tab". */
  by: string;
}

/** The core's waiting messages and tab notes, kept current from its `bridge` event. */
export function createMessaging() {
  const [snapshot, setSnapshot] = createSignal<BridgeSnapshot>({
    pending: [],
    notes: [],
    senderGone: [],
    services: [],
  });
  // Who last read each tab's reply, by tab, shown for a few seconds.
  const readBy = createBriefly(READ_SHOWN_MS);
  onMount(() => {
    const reading = listen<ReadBy>("bridge-read", (event) => {
      readBy.say(event.payload.tab, event.payload.by);
    });
    onCleanup(() => {
      void reading.then((stop) => {
        stop();
      });
    });
  });
  const landers = new Set<(landed: Landed) => void>();
  onMount(() => {
    const landing = listen<Landed>("bridge-landed", (event) => {
      for (const hear of landers) hear(event.payload);
    });
    onCleanup(() => {
      void landing.then((stop) => {
        stop();
      });
    });
  });
  onMount(() => {
    // An event that lands first is newer than the snapshot asked for, so it wins.
    let heard = false;
    const listening = listen<BridgeSnapshot>("bridge", (event) => {
      heard = true;
      setSnapshot(event.payload);
    });
    void listening.then(() =>
      invoke<BridgeSnapshot | null>("bridge_snapshot").then(
        (first) => {
          if (!heard && first) setSnapshot(first);
        },
        (error: unknown) => {
          console.error("messages between accounts unavailable:", error);
        },
      ),
    );
    onCleanup(() => {
      void listening.then((stop) => {
        stop();
      });
    });
  });
  return {
    /** The latest report, a new object on every change. */
    snapshot,
    pending: () => snapshot().pending,
    senderGone: () => snapshot().senderGone,
    services: () => snapshot().services,
    /** Hears of each message that lands after its approval was answered; the result stops it. */
    onLanded: (hear: (landed: Landed) => void) => {
      landers.add(hear);
      return () => landers.delete(hear);
    },
    note: (tab: number | undefined): TabNote | undefined =>
      tab === undefined
        ? undefined
        : snapshot().notes.find((n) => n.tab === tab),
    /** "Read by <tab>" while another chat's read of this tab's reply is recent. */
    readBy: (tab: number | undefined): string | undefined => {
      const by = tab === undefined ? undefined : readBy.said(tab);
      return by === undefined ? undefined : `Read by ${by}`;
    },
  };
}
