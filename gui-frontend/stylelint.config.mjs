// 生の色は src/styles/ の 2 ファイル（tokens.css・color-tokens.css）にだけ書く（tokens.css 冒頭）。
// その不変条件を機械で守るための設定で、書式や流儀の検査はしない。
// Svelte の `style:color={...}` ディレクティブと、TS からの style の代入は検査の範囲外
const COLOR_FUNCTIONS = [
  "rgb",
  "rgba",
  "hsl",
  "hsla",
  "hwb",
  "lab",
  "lch",
  "oklab",
  "oklch",
  "color",
];

export default {
  overrides: [{ files: ["**/*.svelte", "**/*.html"], customSyntax: "postcss-html" }],
  ignoreFiles: [
    "src/styles/tokens.css",
    "src/styles/color-tokens.css",
    "dist/**",
    "node_modules/**",
  ],
  rules: {
    "color-no-hex": true,
    "color-named": "never",
    "function-disallowed-list": COLOR_FUNCTIONS,
  },
};
