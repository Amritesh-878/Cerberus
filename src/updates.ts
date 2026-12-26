import { Channel, invoke } from "@tauri-apps/api/core";

import type { Profiles } from "./accounts";
import type { TabWork } from "./closing";

export interface About {
  version: string;
  /** A .deb or AUR install, which only the package manager updates. */
  packageManaged: boolean;
}

export type Checked =
  { kind: "upToDate" } | { kind: "available"; version: string; notes: string };

/** What a restart would end; the core made it, and gets it back as what the user agreed to. */
export interface Running {
  tabs: number[];
  services: { id: number; name: string }[];
  work: TabWork[];
}

/** The running version, read from the app itself: no network. */
export function updateAbout(): Promise<About> {
  return invoke<About>("update_about");
}

/** Asks GitHub for a newer release; for the Check for updates button; `updateOnStart` has its own rules. */
export function checkForUpdate(): Promise<Checked> {
  return invoke<Checked>("update_check");
}

export function updateRunning(): Promise<Running> {
  return invoke<Running>("update_running");
}

/** Opens a link in the browser; the core refuses anything but http and https. */
export function openLink(url: string): Promise<void> {
  return invoke("update_open_link", { url });
}

/** What a start has to say; the core asks GitHub only after a yes, at most once a day. */
export function updateOnStart(): Promise<
  | { kind: "ask" }
  | { kind: "nothing" }
  | Extract<Checked, { kind: "available" }>
> {
  return invoke("update_on_start");
}

/** The running version, on the first start after an update to it; `null` on every other. No network. */
export function justUpdated(): Promise<string | null> {
  return invoke<string | null>("update_just_done");
}

let checkSaving: Promise<unknown> = Promise.resolve();

/** One save at a time, so the last choice made is the one kept. */
export function setCheckUpdates(on: boolean): Promise<Profiles> {
  const saved = checkSaving.then(() =>
    invoke<Profiles>("set_check_updates", { on }),
  );
  checkSaving = saved.catch(() => undefined);
  return saved;
}

/** Downloads the update the last check found, then restarts into it; anything running that isn't in `agreed` comes back instead, to ask about. */
export function installUpdate(
  agreed: Running,
  onLine: (line: string) => void,
): Promise<Running | null> {
  const progress = new Channel<string>();
  progress.onmessage = onLine;
  return invoke<Running | null>("update_install", { agreed, progress });
}
