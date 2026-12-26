import { createSignal } from "solid-js";

import type { Profiles } from "./accounts";

import {
  type Checked,
  checkForUpdate,
  installUpdate,
  justUpdated,
  type Running,
  setCheckUpdates,
  updateOnStart,
  updateRunning,
} from "./updates";

export type Found = Extract<Checked, { kind: "available" }>;

/** The second step: what a restart ends now, and whether the user has just asked for it. */
export interface Confirming {
  kind: "confirming";
  found: Found;
  running: Running;
  /** Asked again after the download, since more was running by then. */
  downloaded: boolean;
  /** Opened by the user's own click, so it may take the keyboard. */
  clicked: boolean;
}

type Step =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "upToDate" }
  | Found
  | Confirming
  | { kind: "installing"; line: string }
  | { kind: "failed"; message: string };

// The core's reasons end in a full stop or not, and a message gets exactly one.
function sentence(text: string): string {
  return /[.!?]$/.test(text) ? text : `${text}.`;
}

/** News in the corner, with the button that acts on it and the one that puts it away. */
export interface Card {
  title: string;
  text: string;
  yes: CardButton;
  no?: CardButton;
  /** A quieter way out, such as never being told again. */
  off?: CardButton;
}

interface CardButton {
  label: string;
  run: () => void;
}

/** The update's progress, kept for the whole window, so leaving Accounts never hides it. */
export function createUpdates(page: {
  shown: () => boolean;
  show: () => void;
  /** Neither setup nor a dialog has the window, so a card that can wait may show. */
  clear: () => boolean;
  /** Takes the profiles a saved answer came back with. */
  changed: (fresh: Profiles) => void;
}) {
  const [step, setStep] = createSignal<Step>({ kind: "idle" });
  // An update that failed while something else was on screen.
  const [failedUnseen, setFailedUnseen] = createSignal(false);
  // The card in the corner, for news that needs him while Accounts isn't on screen.
  const [cardOpen, setCardOpen] = createSignal(false);

  // The one-time question, whether to check on start; a failed save shows its reason there.
  const [asking, setAsking] = createSignal<{ error?: string }>();

  // How many answers were saved this run, and the last one.
  let choices = 0;
  let lastChoice = false;
  // An answer is on its way to the disk, so the card takes no other.
  const [saving, setSaving] = createSignal(false);
  // A menu asked for a check, which About starts once it shows.
  const [toAbout, setToAbout] = createSignal(false);
  // Said once after a no, since the card it came from is the only place that offered the check.
  const [turnedOff, setTurnedOff] = createSignal(false);
  // The version this start is the first of, until its card is answered.
  const [updatedTo, setUpdatedTo] = createSignal<string>();
  // The card asked for this version's notes, which About opens once it shows.
  const [toNotes, setToNotes] = createSignal(false);

  const fail = (what: string, error: unknown) => {
    setStep({
      kind: "failed",
      message: sentence(`Couldn't ${what}: ${String(error)}`),
    });
  };

  const later = () => {
    setCardOpen(false);
  };
  const review = () => {
    page.show();
    // Setup can't be left for Accounts, so the news stays until it can be read there.
    if (!page.shown()) return;
    setCardOpen(false);
    setFailedUnseen(false);
    setStep((now) =>
      now.kind === "confirming" ? { ...now, clicked: true } : now,
    );
  };
  const askCore = () => {
    const asked = choices;
    updateOnStart().then(
      (news) => {
        // A choice saved since then has answered the question, or turned this news off.
        const newer = choices !== asked;
        if (news.kind === "ask" && !newer) setAsking({});
        if (newer && !lastChoice) return;
        // Whatever he has begun in Accounts meanwhile goes on.
        if (news.kind !== "available" || step().kind !== "idle") return;
        setCardOpen(!page.shown());
        setStep(news);
      },
      (error: unknown) => {
        console.error("no update check on start:", error);
      },
    );
  };
  /** Runs once the app is up; quiet unless Cerberus was updated, has a question or finds a new version. */
  const start = () => {
    justUpdated().then(
      (version) => {
        setUpdatedTo(version ?? undefined);
      },
      (error: unknown) => {
        console.error("no word on whether Cerberus was updated:", error);
      },
    );
    askCore();
  };
  const checkOnStart = async (on: boolean) => {
    page.changed(await setCheckUpdates(on));
    choices += 1;
    lastChoice = on;
    if (on) setTurnedOff(false);
    setAsking(undefined);
  };
  const answer = (on: boolean) => {
    if (saving()) return;
    setSaving(true);
    checkOnStart(on).then(
      () => {
        setSaving(false);
        if (on) {
          askCore();
          return;
        }
        setCardOpen(false);
        setTurnedOff(true);
        setStep((now) => (now.kind === "available" ? { kind: "idle" } : now));
      },
      (error: unknown) => {
        setSaving(false);
        setAsking({ error: String(error) });
      },
    );
  };

  /** Not while an update is being looked for, offered or installed. */
  const canCheck = () => ["idle", "upToDate", "failed"].includes(step().kind);
  const check = () => {
    setStep({ kind: "checking" });
    checkForUpdate().then(setStep, (error: unknown) => {
      fail("check for updates", error);
    });
  };

  return {
    step,
    saving,
    start,
    checkOnStart,
    canCheck,
    check,
    /** A menu's Check for updates: shows About, which starts the check where its button could. */
    checkFromMenu: () => {
      review();
      if (page.shown()) setToAbout(true);
    },
    toAbout,
    atAbout: () => {
      setToAbout(false);
    },
    toNotes,
    /** Step one's button: reads what a restart would end, then asks. */
    ask: (found: Found) => {
      updateRunning().then(
        (running) => {
          if (step() !== found) return;
          setStep({
            kind: "confirming",
            found,
            running,
            downloaded: false,
            clicked: true,
          });
        },
        (error: unknown) => {
          fail("update", error);
        },
      );
    },
    cancel: (asked: Confirming) => {
      setStep(asked.found);
    },
    install: ({ found, running }: Confirming) => {
      setStep({ kind: "installing", line: "Downloading…" });
      installUpdate(running, (line) => {
        setStep({ kind: "installing", line });
      }).then(
        (more) => {
          // Without an answer Cerberus is restarting.
          if (more === null) return;
          setCardOpen(!page.shown());
          setStep({
            kind: "confirming",
            found,
            running: more,
            downloaded: true,
            clicked: false,
          });
        },
        (error: unknown) => {
          setFailedUnseen(!page.shown());
          setCardOpen(!page.shown());
          fail("update", error);
        },
      );
    },
    /** What the top bar says of an update under way; its click opens `review`. */
    note: (): string | undefined => {
      const now = step();
      if (now.kind === "installing") return now.line;
      if (now.kind === "confirming" && now.downloaded)
        return "Restart to update…";
      if (now.kind === "available" && !page.shown())
        return `${now.version} available`;
      return now.kind === "failed" && failedUnseen()
        ? "Update failed"
        : undefined;
    },
    card: (): Card | undefined => {
      const now = step();
      const updated = updatedTo();
      // First, so news that arrives later never changes the buttons under the pointer.
      if (updated !== undefined)
        return page.clear()
          ? {
              title: `Cerberus was updated to ${updated}`,
              text: "What's new stays in Accounts > About.",
              yes: {
                label: "What's new",
                run: () => {
                  page.show();
                  if (!page.shown()) return;
                  setUpdatedTo(undefined);
                  setToNotes(true);
                },
              },
              no: {
                label: "Close",
                run: () => {
                  setUpdatedTo(undefined);
                },
              },
            }
          : undefined;
      const ask = asking();
      if (ask)
        return {
          title: "Check for updates when Cerberus starts?",
          text:
            ask.error === undefined
              ? "Asks GitHub for the newest version, at most once a day. Nothing downloads by itself."
              : sentence(`Couldn't save your answer: ${ask.error}`),
          yes: {
            label: "Yes",
            run: () => {
              answer(true);
            },
          },
          no: {
            label: "No",
            run: () => {
              answer(false);
            },
          },
        };
      if (turnedOff())
        return {
          title: "No checks on start",
          text: "You can always check in Accounts > About, and turn this back on there.",
          yes: {
            label: "Got it",
            run: () => {
              setTurnedOff(false);
            },
          },
        };
      if (!cardOpen()) return undefined;
      const buttons = {
        yes: { label: "Review", run: review },
        no: { label: "Later", run: later },
      };
      if (now.kind === "available")
        return {
          title: `Cerberus ${now.version} is available`,
          text: "See what's new, and update when it suits you.",
          ...buttons,
          off: {
            label: "Don't show again",
            run: () => {
              answer(false);
            },
          },
        };
      if (now.kind === "confirming" && now.downloaded)
        return {
          title: `Cerberus ${now.found.version} is ready`,
          text: "It restarts Cerberus, and you started something since you agreed. See what ends first.",
          ...buttons,
        };
      return now.kind === "failed" && failedUnseen()
        ? { title: "Update failed", text: now.message, ...buttons }
        : undefined;
    },
    review,
    /** Accounts closed: an answer that needs nothing kept is asked for afresh next time. */
    left: () => {
      setToAbout(false);
      setToNotes(false);
      const now = step();
      const kept =
        now.kind === "checking" ||
        now.kind === "installing" ||
        (now.kind === "confirming" && now.downloaded) ||
        (now.kind === "failed" && failedUnseen());
      if (!kept) setStep({ kind: "idle" });
    },
  };
}

export type Updates = ReturnType<typeof createUpdates>;
