import { createSignal, onCleanup, onMount } from "solid-js";

import { type KeyChord, type Platform, PLATFORM } from "./keys";
import { groups, type ProjectId, type TabId, type Tree } from "./tree";

const MOST = 9;
/** Long enough that a quick Cmd+C or Ctrl+C never flashes the numbers. */
export const HOLD_MS = 300;

/** The number a press names: Cmd with 1 to 9 on a Mac, Ctrl elsewhere. */
export function tabNumber(
  chord: KeyChord,
  platform: Platform = PLATFORM,
): number | undefined {
  const main = platform === "mac" ? chord.metaKey : chord.ctrlKey;
  const other = platform === "mac" ? chord.ctrlKey : chord.metaKey;
  if (!main || other || chord.altKey || chord.shiftKey) return undefined;
  // By place, since a French keyboard types digits only with Shift.
  const digit =
    /^(?:Digit|Numpad)([1-9])$/.exec(chord.code ?? "")?.[1] ??
    /^[1-9]$/.exec(chord.key)?.[0];
  return digit === undefined ? undefined : Number(digit);
}

/** The tabs that have a number, in the order of the sidebar, without those a folded project hides. */
export function numberedTabs(
  tree: Tree,
  folded: ReadonlySet<ProjectId>,
): readonly TabId[] {
  return groups(tree)
    .filter((group) => !group.project || !folded.has(group.project.id))
    .flatMap((group) => group.rows.map((row) => row.tab.id))
    .slice(0, MOST);
}

/** Whether the key that goes with the numbers is held alone. */
export function createNumbersHeld(platform: Platform = PLATFORM) {
  const [held, setHeld] = createSignal(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  const letGo = () => {
    clearTimeout(timer);
    timer = undefined;
    setHeld(false);
  };
  const onDown = (event: KeyboardEvent) => {
    const key = platform === "mac" ? "Meta" : "Control";
    const alone =
      event.key === key &&
      !event.altKey &&
      !event.shiftKey &&
      !(platform === "mac" ? event.ctrlKey : event.metaKey);
    if (!alone) letGo();
    else if (timer === undefined) {
      timer = setTimeout(() => setHeld(true), HOLD_MS);
    }
  };
  onMount(() => {
    window.addEventListener("keydown", onDown, true);
    for (const type of ["keyup", "blur", "pointerdown"])
      window.addEventListener(type, letGo, true);
  });
  onCleanup(() => {
    clearTimeout(timer);
    window.removeEventListener("keydown", onDown, true);
    for (const type of ["keyup", "blur", "pointerdown"])
      window.removeEventListener(type, letGo, true);
  });
  return held;
}
