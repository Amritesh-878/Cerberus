import js from "@eslint/js";
import { defineConfig } from "eslint/config";
import prettier from "eslint-config-prettier";
import solid from "eslint-plugin-solid/configs/typescript";
import globals from "globals";
import tseslint from "typescript-eslint";

export default defineConfig(
  {
    ignores: [
      "site/guide/",
      "dist/",
      "src-tauri/",
      "node_modules/",
      "coverage/",
    ],
  },
  js.configs.recommended,
  tseslint.configs.strictTypeChecked,
  {
    languageOptions: {
      globals: { ...globals.browser },
      parserOptions: {
        projectService: {
          allowDefaultProject: ["vite.config.ts"],
          defaultProject: "tsconfig.node.json",
        },
        tsconfigRootDir: import.meta.dirname,
      },
    },
  },
  { files: ["**/*.js"], extends: [tseslint.configs.disableTypeChecked] },
  // The website's pages load plain scripts that share their globals, so it also opens from disk.
  {
    files: ["site/js/*.js"],
    languageOptions: {
      sourceType: "script",
      globals: Object.fromEntries(
        [
          ...[
            "still",
            "COLOURS",
            "h",
            "store",
            "presence",
            "isMac",
            "bus",
            "emit",
            "on",
          ],
          ...["demo", "deck", "heads", "pieces", "breaks", "rubble"],
        ].map((name) => [name, "readonly"]),
      ),
    },
    rules: {
      "no-redeclare": ["error", { builtinGlobals: false }],
      "@typescript-eslint/no-unused-vars": [
        "error",
        {
          vars: "local",
          varsIgnorePattern:
            "^(still|COLOURS|h|store|presence|isMac|bus|emit|on|demo|deck|heads|pieces|breaks|rubble)$",
        },
      ],
    },
  },
  {
    files: ["**/*.tsx"],
    ...solid,
    rules: {
      ...solid.rules,
      // The plugin defaults leave reactivity at warn and prefer-show off; raise both to errors.
      "solid/reactivity": "error",
      "solid/prefer-show": "error",
    },
  },
  prettier,
);
