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

/** Hides Antigravity's low-limit warning until its next 5-hour window. */
export function dismissAgyWarning(): Promise<void> {
  return invoke("live_dismiss_agy");
}
