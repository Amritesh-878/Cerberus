import { invoke } from "@tauri-apps/api/core";

/** An Antigravity plugin and the names of its skills. */
export interface AgyPlugin {
  name: string;
  enabled: boolean;
  skills: string[];
}

export interface AgyServer {
  name: string;
  enabled: boolean;
}

/** The one entry in Antigravity's limits, which are kept apart from every Claude account's. */
export const AGY_WINDOWS = [{ id: 0 }] as const;

export function agyPlugins(folder: string | null): Promise<AgyPlugin[]> {
  return invoke<AgyPlugin[]>("panel_agy_plugins", { folder });
}

export function agyServers(folder: string | null): Promise<AgyServer[]> {
  return invoke<AgyServer[]>("panel_agy_servers", { folder });
}

/** Whether the installed Antigravity CLI can open its own search of what was said. */
export function agySearches(): Promise<boolean> {
  return invoke<boolean>("agy_searches");
}

/** Arguments that open Antigravity's own search; the words stay one argument, and none is read as a flag. */
export function searchArgs(words: string): string[] {
  return ["agentview", "--", words.replace(/\p{Cc}+/gu, " ").trim()];
}

/** Hides Antigravity's low-limit warning until its next 5-hour window. */
export function dismissAgyWarning(): Promise<void> {
  return invoke("live_dismiss_agy");
}
