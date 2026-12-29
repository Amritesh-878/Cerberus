import process from "node:process";

import solid from "vite-plugin-solid";
import { defineConfig } from "vitest/config";

import { appVersion, notesFor } from "./scripts/releaseNotes.js";

const host = process.env.TAURI_DEV_HOST;

export default defineConfig(({ mode }) => ({
  // Solid's HMR runtime cannot resolve under Vitest.
  plugins: [solid({ hot: mode !== "test" })],
  // The running version's notes alone, so About shows them with no network.
  define: {
    __RELEASE_NOTES__: JSON.stringify(
      notesFor(import.meta.dirname, appVersion(import.meta.dirname)),
    ),
  },
  // Keeps Rust compiler errors on screen during `tauri dev`.
  clearScreen: false,
  server: {
    // tauri.conf.json's devUrl expects this exact port.
    port: 1420,
    strictPort: true,
    host: host ?? false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  test: {
    environment: "happy-dom",
    setupFiles: ["src/testSetup.ts"],
    // Only for a test that hangs; whole-app tests of 2 s take over 5 s while other work fills the computer.
    testTimeout: 15_000,
    // Vitest blanks CSS imports; the unused-class check reads the stylesheet as text.
    css: { include: [/\.css\?raw$/] },
  },
}));
