import type { Sender } from "./Terminal";

/** What Cerberus types into an Antigravity prompt by itself: a folder or the command that loads Gemini's tools with Enter, or a message without. */
export type Typist = "folder" | "tools" | "message";

interface Claim {
  by: Typist;
  until: number;
}

const claims = new WeakMap<Sender, Claim>();

function claimed(sender: Sender): Claim | undefined {
  const now = claims.get(sender);
  return now && now.until > Date.now() ? now : undefined;
}

/** Takes the prompt for `ms`; false while another one has it or the tools are being loaded already, as Enter would send what that typed, or both would go in together. */
export function claim(sender: Sender, by: Typist, ms: number): boolean {
  const now = claimed(sender);
  if (now && (now.by !== by || by === "tools")) return false;
  claims.set(sender, { by, until: Date.now() + ms });
  return true;
}

export function release(sender: Sender, by: Typist): void {
  if (claims.get(sender)?.by === by) claims.delete(sender);
}
