import type { Profiles } from "./accounts";
import type { ProgramChoice } from "./pty";
import { installed, shellChoice } from "./tab";

/** Saved for the Shell button, whose own setting picks which shell it opens. */
export const SHELL_ENTRY = "shell";

export interface NewTabEntry {
  /** What the setting saves: a program's id, or `SHELL_ENTRY`. */
  id: string;
  label: string;
  choice: ProgramChoice;
}

/** What a new tab can open, in the order used while the default is not installed: the core's order, then the shell. */
export function newTabEntries(
  profiles: Profiles,
  programs: readonly ProgramChoice[],
): NewTabEntry[] {
  const entries = programs
    .filter((p) => !p.isShell && p.program !== null)
    .map((choice) => ({ id: choice.id, label: choice.label, choice }));
  const shell = shellChoice(profiles, programs);
  return shell
    ? [...entries, { id: SHELL_ENTRY, label: "Shell", choice: shell }]
    : entries;
}

/** What one click opens: the saved program, or the first installed one while it is gone; none when new tabs ask or programs load. */
export function defaultEntry(
  profiles: Profiles,
  programs: readonly ProgramChoice[] | undefined,
): NewTabEntry | undefined {
  if (profiles.newTabProgram === null) return undefined;
  const entries = newTabEntries(profiles, programs ?? []);
  return entries.find((e) => e.id === profiles.newTabProgram) ?? entries[0];
}

/** The picker's rows: the default, if one is saved, comes first, and Enter opens the first. */
export function pickerEntries(
  profiles: Profiles,
  programs: readonly ProgramChoice[] | undefined,
): NewTabEntry[] {
  const first = defaultEntry(profiles, programs);
  const rest = newTabEntries(profiles, programs ?? []).filter(
    (e) => e.id !== first?.id,
  );
  return first ? [first, ...rest] : rest;
}

/** Names what one click opens; "New tab" when it opens the picker. */
export function newTabLabel(
  profiles: Profiles,
  programs: readonly ProgramChoice[] | undefined,
): string {
  const entry = defaultEntry(profiles, programs);
  if (!entry) return "New tab";
  return `New ${entry.id === SHELL_ENTRY ? "shell" : entry.label} tab`;
}

/** The saved program's name while it is not installed, since the setting then shows another one. */
export function missingDefault(
  profiles: Profiles,
  programs: readonly ProgramChoice[],
): string | undefined {
  const id = profiles.newTabProgram;
  if (id === null || installed(programs, id)) return undefined;
  return programs.find((p) => p.id === id)?.label;
}
