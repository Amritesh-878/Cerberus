import {
  createEffect,
  createSignal,
  type JSX,
  on,
  onCleanup,
  onMount,
  Show,
} from "solid-js";

import type { AccountId } from "./accounts";
import { AccountTag } from "./AccountTag";
import { createArmed } from "./arming";
import { LongText } from "./LongText";
import type { Decided, Decision, Landed, PendingMessage } from "./messaging";
import { Button } from "./ui/Button";
import { Actions } from "./ui/Ask";

/** How the popup names a tab: its account, with colour, and "project / tab". */
export interface TabName {
  accountId: AccountId | undefined;
  account: string;
  color: string | undefined;
  place: string;
}

/** The tab as the one that asks; Antigravity has one Google login per computer, so no account to name. */
export function askerName(name: TabName, antigravity: boolean): TabName {
  return antigravity
    ? { ...name, accountId: undefined, account: "Antigravity" }
    : name;
}

/** One end of a message, or the chat that asks. */
export function TabLine(props: { label: string; name: TabName }) {
  return (
    <div class="approval-tab">
      <span class="approval-role">{props.label}</span>
      <span class="approval-name">
        <Show
          when={
            // Wrapped, since account 0 is falsy and would hide its tag.
            props.name.accountId === undefined
              ? undefined
              : { id: props.name.accountId }
          }
          fallback={<span class="account-tag" />}
        >
          {(account) => (
            <AccountTag id={account().id} color={props.name.color} />
          )}
        </Show>
        <span class="approval-account">{props.name.account}</span>{" "}
        <span class="approval-place">{props.name.place}</span>
      </span>
    </div>
  );
}

function waitsForEnter(where: string): string {
  return `Typed into ${where}. Press Enter there to send.`;
}

function title(message: PendingMessage): string {
  if (message.toAntigravity) return "Message to Gemini";
  return message.antigravity
    ? "Message from Gemini"
    : "Message between accounts";
}

/** What happened to a message that needs the user to read it. */
interface Notice {
  /** The message it is about, so a later word on it takes its place. */
  id: number;
  text: string;
  typeIn?: { where: string; from: number; to: number };
  /** It can't be typed in any more. */
  tooLate?: boolean;
}

/** What a message typed in instead has to say of its first copy once it ended so. */
function ofFirst({ how }: Decided): string | undefined {
  if (how === "prefilled")
    return "If the first copy arrives too, clear the input box.";
  return how === "failed" ? "The first copy may have arrived." : undefined;
}

/** An error of the core as a sentence of its own. */
function sentence(error: unknown): string {
  const text = String(error);
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/** The notice for what became of message `id` to `where`, or `undefined` when there is nothing to do. */
function noticeOf(
  id: number,
  where: string | undefined,
  decided: Decided,
  toAntigravity: boolean,
): Notice | undefined {
  const to = where ?? "the other chat";
  switch (decided.how) {
    case "prefilled":
      return { id, text: waitsForEnter(to) };
    case "unconfirmed":
      return {
        id,
        text: `${toAntigravity ? `Given to ${to}` : `In ${to}'s inbox`} but not shown yet. It may still arrive.`,
        typeIn: { from: decided.from, to: decided.to, where: to },
      };
    case "failed":
      return { id, text: `Not delivered: ${decided.reason}` };
    case "waiting":
      if (decided.why === "turn") {
        return {
          id,
          text: `Will be typed into ${to} once Gemini has finished.`,
        };
      }
      if (decided.why === "tools") {
        return {
          id,
          text: `Will be typed into ${to} once Gemini has its tools there. Cerberus opens Antigravity's list of MCP servers for a moment.`,
        };
      }
      if (decided.why === "question") {
        return { id, text: `Waits until you answer the question in ${to}.` };
      }
      if (decided.why === "draft") {
        return {
          id,
          text: `Waits until you send or clear the text in the prompt of ${to}.`,
        };
      }
      if (decided.why === "away") {
        return {
          id,
          text: `Waits until the prompt of ${to} is on screen again.`,
        };
      }
      return undefined;
    default:
      return undefined;
  }
}

/** The first waiting message, to approve, edit or reject; nothing approves by itself, and Escape is the terminal's. */
export function Approvals(props: {
  pending: PendingMessage[];
  senderGone: number[];
  name: (tab: number) => TabName;
  decide: (id: number, decision: Decision) => Promise<Decided>;
  typeIn: (id: number) => Promise<Decided>;
  discard: (id: number) => Promise<void>;
  /** An approved message reached its tab or its input box, so both chats show side by side. */
  onApproved: (from: number, to: number) => void;
  /** Hears of messages that land after their approval was answered; the result stops it. */
  onLanded?: (hear: (landed: Landed) => void) => () => void;
  /** What waits for the user too, shown once no message or notice is. */
  next?: JSX.Element;
  /** `next` is on screen, so the messages wait for it. */
  held?: boolean;
}) {
  const first = () => (props.held ? undefined : props.pending.at(0));
  const [text, setText] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal<string>();
  // Each held after its message left the queue, until the user closes it.
  const [notices, setNotices] = createSignal<Notice[]>([]);
  const notice = () => notices().at(0);
  // Those that can't be typed in any more, which can be told before their approval is answered.
  const tooLate = new Set<number>();
  const asOfNow = (notice: Notice): Notice =>
    notice.typeIn && tooLate.has(notice.id)
      ? {
          ...notice,
          text: `Given to ${notice.typeIn.where} but not shown there. It may have arrived, but it can't be typed in any more.`,
          tooLate: true,
        }
      : notice;
  const say = (id: number, next: Notice | undefined) => {
    const said = next && asOfNow(next);
    setNotices((all) => {
      const at = all.findIndex((n) => n.id === id);
      if (at < 0) return said ? [...all, said] : all;
      return all.flatMap((n) => (n.id !== id ? [n] : said ? [said] : []));
    });
  };
  // Where each message that is on its way goes, and those whose end was told before their approval was answered.
  const underWay = new Map<number, string>();
  const ended = new Set<number>();
  // Those typed in instead, whose first copy may arrive too.
  const second = new Set<number>();
  const ofSecond = (id: number, decided: Decided, said: Notice | undefined) => {
    const first = ofFirst(decided);
    return said && first && second.delete(id)
      ? { ...said, text: `${said.text} ${first}` }
      : said;
  };
  onMount(() => {
    const stop = props.onLanded?.(({ id, decided }) => {
      if (decided.how === "waiting") {
        say(id, noticeOf(id, whereOf(decided), decided, true));
        return;
      }
      if (decided.how === "tooLate") {
        tooLate.add(id);
        setNotices((all) => all.map(asOfNow));
        return;
      }
      if (!underWay.has(id)) ended.add(id);
      const where = underWay.get(id) ?? whereOf(decided);
      say(id, ofSecond(id, decided, noticeOf(id, where, decided, true)));
      underWay.delete(id);
    });
    if (stop) onCleanup(stop);
  });
  const placeOf = (tab: number, antigravity: boolean) => {
    const name = askerName(props.name(tab), antigravity);
    return `${name.account} · ${name.place}`;
  };
  // Only a message to an Antigravity chat lands later.
  const whereOf = (decided: Decided) =>
    "to" in decided ? placeOf(decided.to, true) : undefined;
  const [box, setBox] = createSignal<HTMLTextAreaElement>();
  const armed = createArmed(() => (notice() ? undefined : first()?.id));
  createEffect(
    on(
      () => first()?.id,
      (id, shown) => {
        setText(first()?.text ?? "");
        setError(undefined);
        // The message on screen left with no decision, because the chat that sent it ended.
        if (
          shown !== undefined &&
          id !== shown &&
          notice() === undefined &&
          props.senderGone.includes(shown)
        ) {
          say(shown, {
            id: shown,
            text: "The sending chat closed. Its message was dropped.",
          });
        }
      },
    ),
  );
  const edited = () => {
    const message = first();
    return message !== undefined && text() !== message.text;
  };
  const choose = (message: PendingMessage, decision: Decision) => {
    setBusy(true);
    setError(undefined);
    props
      .decide(message.id, decision)
      .then(
        (decided) => {
          const where = placeOf(message.to, message.toAntigravity);
          if ("to" in decided) props.onApproved(decided.from, decided.to);
          if (decided.how === "waiting") {
            if (ended.delete(message.id)) return;
            underWay.set(message.id, where);
          }
          const said = noticeOf(
            message.id,
            where,
            decided,
            message.toAntigravity,
          );
          if (said) say(message.id, said);
        },
        (e: unknown) => {
          setError(sentence(e));
        },
      )
      .finally(() => {
        setBusy(false);
      });
  };

  // Only on the user's click, since the inbox copy may still show and Enter would then send it twice.
  const typeInstead = (id: number, target: NonNullable<Notice["typeIn"]>) => {
    const { where } = target;
    second.add(id);
    setBusy(true);
    setError(undefined);
    props
      .typeIn(id)
      .then(
        (decided) => {
          // Typed in counts as delivered, so it brings the split back if it was closed meanwhile.
          if ("to" in decided) props.onApproved(target.from, target.to);
          if (decided.how === "waiting") {
            if (ended.delete(id)) return;
            underWay.set(id, where);
          }
          say(id, ofSecond(id, decided, noticeOf(id, where, decided, true)));
        },
        (e: unknown) => {
          setError(sentence(e));
        },
      )
      .finally(() => {
        setBusy(false);
      });
  };

  return (
    <Show
      when={notice()}
      fallback={
        <Show
          when={first()}
          // A message being delivered can still bring a notice.
          fallback={<Show when={!busy()}>{props.next}</Show>}
        >
          {(message) => (
            <section
              class="approval"
              role="dialog"
              aria-labelledby="approval-title"
            >
              <header class="approval-head">
                <h2 id="approval-title">{title(message())}</h2>
                <Show when={props.pending.length > 1}>
                  <span class="approval-count">
                    1 of {props.pending.length}
                  </span>
                </Show>
              </header>
              <TabLine
                label="From"
                name={askerName(
                  props.name(message().from),
                  message().antigravity,
                )}
              />
              <TabLine
                label="To"
                name={askerName(
                  props.name(message().to),
                  message().toAntigravity,
                )}
              />
              <textarea
                ref={setBox}
                class="approval-text"
                aria-label="Message"
                value={text()}
                spellcheck={false}
                onInput={(event) => setText(event.currentTarget.value)}
              />
              <LongText box={box()} text={text()} />
              <Show when={message().toAntigravity}>
                <p class="approval-reads">
                  What you approve goes to Google. If Gemini is idle, it's typed
                  into its prompt, and you press Enter there.
                </p>
              </Show>
              <Show when={message().antigravity && !message().toAntigravity}>
                <p class="approval-reads">
                  If you approve, Gemini can read this Claude chat's answers
                  from then on. They go to Google.
                </p>
              </Show>
              <Show when={edited()}>
                <p class="approval-edited">
                  Edited. The sender sees your version.
                </p>
              </Show>
              <Show when={error()}>
                <p class="error">{error()}</p>
              </Show>
              <Actions end>
                <Button
                  disabled={busy() || !armed()}
                  onClick={() => {
                    choose(message(), { kind: "reject" });
                  }}
                >
                  Reject
                </Button>
                <Button
                  kind="primary"
                  disabled={busy() || !armed() || text().trim() === ""}
                  onKeyDown={(event) => {
                    // Only a click or Space approves, so an Enter meant for a chat never sends a message.
                    if (event.key === "Enter") event.preventDefault();
                  }}
                  onClick={() => {
                    choose(message(), { kind: "approve", text: text() });
                  }}
                >
                  {edited() ? "Approve edited" : "Approve"}
                </Button>
              </Actions>
            </section>
          )}
        </Show>
      }
    >
      {(said) => (
        <section class="approval" role="status">
          <p>{said().text}</p>
          <Show when={error()}>
            <p class="error">{error()}</p>
          </Show>
          <Actions end>
            <Show when={!said().tooLate && said().typeIn}>
              {(target) => (
                <Button
                  disabled={busy()}
                  onClick={() => {
                    typeInstead(said().id, target());
                  }}
                >
                  Type it in instead
                </Button>
              )}
            </Show>
            <Button
              kind="primary"
              onClick={() => {
                const { id, typeIn: kept } = said();
                say(id, undefined);
                if (kept) {
                  props.discard(id).catch((e: unknown) => {
                    console.error("could not drop a kept message:", e);
                  });
                }
              }}
            >
              Close
            </Button>
          </Actions>
        </section>
      )}
    </Show>
  );
}
