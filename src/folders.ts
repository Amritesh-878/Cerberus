import { type Platform, PLATFORM } from "./keys";

/** Two spellings of one folder: Windows ignores case and which slash, macOS ignores case, and Linux ignores neither. */
export function sameFolder(
  a: string,
  b: string,
  platform: Platform = PLATFORM,
): boolean {
  const key = (dir: string) => {
    const slashed = platform === "other" ? dir.replaceAll("\\", "/") : dir;
    const plain = slashed.replace(/\/+$/, "");
    return platform === "linux" ? plain : plain.toLowerCase();
  };
  return key(a) === key(b);
}
