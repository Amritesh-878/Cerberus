import { Channel, invoke } from "@tauri-apps/api/core";

export interface About {
  version: string;
  /** A .deb or AUR install, which only the package manager updates. */
  packageManaged: boolean;
}

export type Checked =
  { kind: "upToDate" } | { kind: "available"; version: string; notes: string };

/** The running version, read from the app itself: no network. */
export function updateAbout(): Promise<About> {
  return invoke<About>("update_about");
}

/** Asks GitHub for a newer release; only the Check for updates button calls it. */
export function checkForUpdate(): Promise<Checked> {
  return invoke<Checked>("update_check");
}

/** Downloads and installs the update the last check found, then Cerberus restarts; `onLine` gets the progress lines. */
export function installUpdate(onLine: (line: string) => void): Promise<void> {
  const progress = new Channel<string>();
  progress.onmessage = onLine;
  return invoke("update_install", { progress });
}
