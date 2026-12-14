/**
 * Material 3 の色ロールを生成して src/styles/color-tokens.css を書き出す。
 *
 * spec §1-2 の「面は無彩色、アクセントだけ色を持つ」を、neutral / neutralVariant の
 * chroma を 0 にしたカスタム DynamicScheme で実現する。M3 の標準スキーム
 * （tonal spot）は surface にも source color の色相が薄く乗り、写真ツールでは
 * 背景の色被りが色判断を狂わせるため採らない。
 *
 * 実行: cd gui-frontend && bun run gen:colors
 */
import {
  DynamicScheme,
  Hct,
  MaterialDynamicColors,
  TonalPalette,
  Variant,
  argbFromHex,
  hexFromArgb,
} from "@material/material-color-utilities";

/**
 * source color は現行 app.css の --accent-hover。
 * 現行の --accent (#818cf8) は同色相で明るいトーンであり、生成後は primary の
 * 明るいトーンとして再現される（spec §1-2）。
 */
const SOURCE_HEX = "#6366F1";

/** spec §1-1 の表で「使う」と決めた 21 ロール（MaterialDynamicColors の組を写す）。 */
const ROLES: [string, { getArgb(scheme: DynamicScheme): number }][] = [
  ["primary", MaterialDynamicColors.primary],
  ["on-primary", MaterialDynamicColors.onPrimary],
  ["primary-container", MaterialDynamicColors.primaryContainer],
  ["on-primary-container", MaterialDynamicColors.onPrimaryContainer],
  ["surface", MaterialDynamicColors.surface],
  ["surface-container-lowest", MaterialDynamicColors.surfaceContainerLowest],
  ["surface-container-low", MaterialDynamicColors.surfaceContainerLow],
  ["surface-container", MaterialDynamicColors.surfaceContainer],
  ["surface-container-high", MaterialDynamicColors.surfaceContainerHigh],
  ["surface-container-highest", MaterialDynamicColors.surfaceContainerHighest],
  ["on-surface", MaterialDynamicColors.onSurface],
  ["on-surface-variant", MaterialDynamicColors.onSurfaceVariant],
  ["outline", MaterialDynamicColors.outline],
  ["outline-variant", MaterialDynamicColors.outlineVariant],
  ["error", MaterialDynamicColors.error],
  ["on-error", MaterialDynamicColors.onError],
  ["error-container", MaterialDynamicColors.errorContainer],
  ["on-error-container", MaterialDynamicColors.onErrorContainer],
  ["inverse-surface", MaterialDynamicColors.inverseSurface],
  ["inverse-on-surface", MaterialDynamicColors.inverseOnSurface],
  ["scrim", MaterialDynamicColors.scrim],
];

/**
 * 自前の 4 ロール（darkroom 刷新 spec §3-1。同 §1-1 の「secondary / tertiary は定義しない」を
 * この用途に限って解除したもの）。M3 の標準ロールでは表せない 3 段目までを持つ。
 *
 * - selection / on-selection: 広い選択面（選択中の行・セグメント・オンのチップ）。primary と同じ色相で
 *   chroma を落とす。写真の横に彩度の高い広い面を出さない（F10）。chroma は
 *   primary-container の半分以下であることを contrast.test.ts が縛る
 * - rating: ★。黄系。記号だけなので面の上で 3:1
 * - caution: 未保存の印・「未選択」・「上書き」。琥珀系。文字にも使うので面の上で 4.5:1
 *
 * トーンは明暗で別に決める（暗い面の上では明るく、明るい面の上では暗く）。
 */
// ライトの primary-container（tone 90）は chroma が元々低い（約 16）ので、半分以下に収めるには 6 まで落とす
const SELECTION_CHROMA = { dark: 12, light: 6 };
const RATING = { hue: 90, chroma: 80 };
const CAUTION = { hue: 60, chroma: 75 };

function customRoles(isDark: boolean): [string, number][] {
  const primary = Hct.fromInt(argbFromHex(SOURCE_HEX));
  const selection = TonalPalette.fromHueAndChroma(
    primary.hue,
    SELECTION_CHROMA[isDark ? "dark" : "light"],
  );
  const rating = TonalPalette.fromHueAndChroma(RATING.hue, RATING.chroma);
  const caution = TonalPalette.fromHueAndChroma(CAUTION.hue, CAUTION.chroma);
  return isDark
    ? [
        ["selection", selection.tone(30)],
        ["on-selection", selection.tone(90)],
        ["rating", rating.tone(80)],
        ["caution", caution.tone(80)],
      ]
    : [
        ["selection", selection.tone(90)],
        ["on-selection", selection.tone(10)],
        ["rating", rating.tone(45)],
        ["caution", caution.tone(35)],
      ];
}

function buildScheme(isDark: boolean): DynamicScheme {
  const source = Hct.fromInt(argbFromHex(SOURCE_HEX));
  return new DynamicScheme({
    sourceColorHct: source,
    variant: Variant.TONAL_SPOT,
    contrastLevel: 0,
    isDark,
    // primary だけ source の chroma を保つ
    primaryPalette: TonalPalette.fromHueAndChroma(source.hue, source.chroma),
    // secondary / tertiary の M3 標準ロールは使わない。DynamicScheme は必ず全パレットを
    // 持つので、無彩色にして誤参照でも色が漏れないようにする。選択面などの自前ロールは
    // customRoles() が作る。
    secondaryPalette: TonalPalette.fromHueAndChroma(source.hue, 0),
    tertiaryPalette: TonalPalette.fromHueAndChroma(source.hue, 0),
    // 面と線は完全な無彩色（spec §1-2）
    neutralPalette: TonalPalette.fromHueAndChroma(source.hue, 0),
    neutralVariantPalette: TonalPalette.fromHueAndChroma(source.hue, 0),
    // errorPalette は既定（M3 標準の赤）のまま。状態色まで無彩色にすると
    // 「危険」が伝わらない。
  });
}

function block(isDark: boolean): string {
  const scheme = buildScheme(isDark);
  const prefix = isDark ? "dark" : "light";
  const all: [string, number][] = [
    ...ROLES.map(([name, color]): [string, number] => [name, color.getArgb(scheme)]),
    ...customRoles(isDark),
  ];
  return all.map(([name, argb]) => `  --_${prefix}-${name}: ${hexFromArgb(argb)};`).join("\n");
}

const css = `/* 生成物。編集しないこと。
 * 再生成: cd gui-frontend && bun run gen:colors
 * 生成元: scripts/generate-color-tokens.ts（source color ${SOURCE_HEX}）
 *
 * ここは値の置き場でしかない。--md-sys-color-* への割り当ては tokens.css が行う。
 */
:root {
  /* ライト */
${block(false)}

  /* ダーク */
${block(true)}
}
`;

await Bun.write(new URL("../src/styles/color-tokens.css", import.meta.url), css);
console.log("wrote src/styles/color-tokens.css");
