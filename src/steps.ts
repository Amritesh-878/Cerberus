import type { Profiles } from "./accounts";
import type { ProgramChoice } from "./pty";
import { installed, OTHER_CLIS } from "./tab";

export type Step = "install" | "accounts" | "defaults";

export const STEPS: readonly Step[] = ["install", "accounts", "defaults"];

export const STEP_TITLES: Record<Step, string> = {
  install: "Install",
  accounts: "Accounts",
  defaults: "New tabs",
};

export const STEP_HEADINGS: Record<Step, string> = {
  install: "Install the programs you use",
  accounts: "Add your accounts",
  defaults: "Pick the account for new tabs",
};

export const STEP_LEADS: Record<Step, string> = {
  install:
    "Tabs run these official programs. One is enough; the rest can come later.",
  accounts:
    "Accounts are for Claude Code. Each has its own sign-in, settings and chats.",
  defaults: "New tabs start on this account. You can pick another per tab.",
};

/** The AI CLIs installed besides Claude Code; each signs in by itself, so setup needs no account for them. */
export function otherClis(programs: readonly ProgramChoice[]): ProgramChoice[] {
  return OTHER_CLIS.flatMap((id) => installed(programs, id) ?? []);
}

/** Whether tabs run only another AI CLI; accounts are for Claude Code alone, so setup then skips them. */
function otherCliOnly(programs: readonly ProgramChoice[]): boolean {
  return !installed(programs, "claude") && otherClis(programs).length > 0;
}

export function stepsFor(programs: readonly ProgramChoice[]): readonly Step[] {
  return otherCliOnly(programs) ? ["install"] : STEPS;
}

export function nextStep(
  step: Step,
  steps: readonly Step[] = STEPS,
): Step | undefined {
  const at = steps.indexOf(step);
  return at < 0 ? undefined : steps[at + 1];
}

export function previousStep(
  step: Step,
  steps: readonly Step[] = STEPS,
): Step | undefined {
  const at = steps.indexOf(step);
  return at < 1 ? undefined : steps[at - 1];
}

export function finishBlocker(
  profiles: Profiles,
  programs: readonly ProgramChoice[] = [],
): string | undefined {
  if (otherClis(programs).length > 0 || profiles.accounts.length > 0)
    return undefined;
  // An empty list is still loading or failed, which does not say what is installed.
  return programs.length > 0 && !installed(programs, "claude")
    ? "Install a program first."
    : "Add an account first.";
}

/** What setup still lacks, so a skipped walkthrough can say so on the start page. */
export type Gap = "program" | "account";

export const GAP_TEXT: Record<Gap, string> = {
  program: "No AI program is installed, so tabs can only run a shell.",
  account: "No account yet. Claude Code tabs use its default sign-in.",
};

/** Programs still loading count as found, so the start page does not flash a warning; a user of another AI CLI is not nagged. */
export function setupGaps(
  profiles: Profiles,
  programs: readonly ProgramChoice[] | undefined,
): Gap[] {
  if (otherClis(programs ?? []).length > 0) return [];
  const gaps: Gap[] = [];
  if (programs && !installed(programs, "claude")) gaps.push("program");
  if (profiles.accounts.length === 0) gaps.push("account");
  return gaps;
}

export function stepFor(gap: Gap): Step {
  return gap === "program" ? "install" : "accounts";
}

/** A step is done once what it sets up exists; the last step is a choice, so it never shows done. */
export function stepDone(
  step: Step,
  profiles: Profiles,
  programs: readonly ProgramChoice[],
): boolean {
  if (step === "install")
    return (
      installed(programs, "claude") !== undefined ||
      otherClis(programs).length > 0
    );
  if (step === "accounts") return profiles.accounts.length > 0;
  return false;
}
