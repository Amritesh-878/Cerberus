import { createSignal } from "solid-js";

import {
  type Checked,
  checkForUpdate,
  installUpdate,
  type Running,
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

/** The update's progress, kept for the whole window, so leaving Accounts never hides it. */
export function createUpdates(page: {
  shown: () => boolean;
  show: () => void;
}) {
  const [step, setStep] = createSignal<Step>({ kind: "idle" });
  // An update that failed while something else was on screen.
  const [failedUnseen, setFailedUnseen] = createSignal(false);
  // The card in the corner, for news that needs him while Accounts isn't on screen.
  const [cardOpen, setCardOpen] = createSignal(false);

  const fail = (what: string, error: unknown) => {
    setStep({
      kind: "failed",
      message: sentence(`Couldn't ${what}: ${String(error)}`),
    });
  };

  return {
    step,
    check: () => {
      setStep({ kind: "checking" });
      checkForUpdate().then(setStep, (error: unknown) => {
        fail("check for updates", error);
      });
    },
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
      return now.kind === "failed" && failedUnseen()
        ? "Update failed"
        : undefined;
    },
    card: (): { title: string; text: string } | undefined => {
      const now = step();
      if (!cardOpen()) return undefined;
      if (now.kind === "confirming" && now.downloaded)
        return {
          title: `Cerberus ${now.found.version} is ready`,
          text: "It restarts Cerberus, and you started something since you agreed. See what ends first.",
        };
      return now.kind === "failed" && failedUnseen()
        ? { title: "Update failed", text: now.message }
        : undefined;
    },
    later: () => {
      setCardOpen(false);
    },
    review: () => {
      page.show();
      // Setup can't be left for Accounts, so the news stays until it can be read there.
      if (!page.shown()) return;
      setCardOpen(false);
      setFailedUnseen(false);
      setStep((now) =>
        now.kind === "confirming" ? { ...now, clicked: true } : now,
      );
    },
    /** Accounts closed: an answer that needs nothing kept is asked for afresh next time. */
    left: () => {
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
