// 書式は Prettier（.prettierrc.json）が持つ。ここは不具合の元になる書き方だけを見る。
// 推奨セット（JS・typescript-eslint・eslint-plugin-svelte）に、このリポジトリ固有の規則を足す
import js from "@eslint/js";
import svelte from "eslint-plugin-svelte";
import globals from "globals";
import ts from "typescript-eslint";
import svelteConfig from "./svelte.config.js";

export default ts.config(
  {
    ignores: [
      "dist/",
      "node_modules/",
      "test-results/",
      "playwright-report/",
      // 自動生成物（gui/src/types.rs の mod contract）。手で直さない
      "src/lib/dto.contract.ts",
    ],
  },
  js.configs.recommended,
  ...ts.configs.recommended,
  ...svelte.configs.recommended,
  {
    languageOptions: { globals: { ...globals.browser, ...globals.node } },
    rules: {
      // 引数の位置を保つための未使用の引数は `_` で始める
      "@typescript-eslint/no-unused-vars": ["error", { argsIgnorePattern: "^_" }],
    },
  },
  {
    // e2e はページに差し込んだスタブの大域変数（`window.__lastProcessArgs` など）を
    // `window as any` で読み書きする。型を付ける相手がアプリ側に無い
    files: ["e2e/**/*.ts"],
    rules: { "@typescript-eslint/no-explicit-any": "off" },
  },
  {
    files: ["**/*.svelte", "**/*.svelte.ts"],
    languageOptions: {
      parserOptions: {
        projectService: true,
        extraFileExtensions: [".svelte"],
        parser: ts.parser,
        svelteConfig,
      },
    },
    rules: {
      // 素の prefer-const は `$derived` の let まで const にさせる（Svelte 5 は $derived への
      // 代入で一時的に上書きできるので let に意味がある）。runes を知る版に替える
      "prefer-const": "off",
      "svelte/prefer-const": "error",
      // `<script module>` の定数をテンプレートで使うと、使われていないと誤って言う
      "no-useless-assignment": "off",
    },
  },
);
