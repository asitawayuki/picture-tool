import { expect, test, type Page } from "@playwright/test";
import { clearStorageOnce, installTauriStub } from "./stub";
import { RATING_PRESETS, type RatingPresetId } from "../src/lib/browser/gridFilter";

/**
 * グリッドの絞り込みと並び順。
 *
 * 順序と絞り込みの規則そのものは `gridFilter.test.ts` が純粋ロジックとして
 * 見ている（変異テストで両方向を実測済み）。ここで見るのは **runes と DOM を
 * 繋いだ結果**：入力がグリッドの中身に届くか、選択との整合が画面に出るか、
 * 「次へ」が絞り込みの外へ飛ばないか。
 *
 * スタブの更新日は隣り合う 2 枚を入れ替えた順（0↔1, 2↔3, ...）。名前順とも
 * その逆順とも一致しないので、「名前で並べたまま向きだけ変える」実装は
 * ここを通れない。
 */
const gridOf = (page: import("@playwright/test").Page) =>
  page.getByRole("listbox", { name: "写真" });

/**
 * 並び順の検査用にタイルの**名前だけ**を取り出す。
 *
 * `tileLabel()`（`gridMetrics.ts`）は★と未保存印を aria-label に連結するので、
 * 生の aria-label と完全一致させると、スタブの★が変わるたびに並び順のテストが
 * 巻き添えで落ちる。ここで見たいのは順序であって★ではない
 */
const tileNames = async (page: import("@playwright/test").Page, count: number) => {
  const options = gridOf(page).getByRole("option");
  const names: string[] = [];
  for (let at = 0; at < count; at += 1) {
    const label = (await options.nth(at).getAttribute("aria-label")) ?? "";
    names.push(label.split(" ")[0]);
  }
  return names;
};

test.describe("グリッドの絞り込みと並び順", () => {
  test.beforeEach(async ({ page }) => {
    // 20 枚。仮想化の外に出ない枚数にして、並び順を DOM の先頭で読めるようにする
    await installTauriStub(page, { imageCount: 20 });
    await clearStorageOnce(page);
    await page.goto("/");
    await page.getByRole("button", { name: "photos", exact: false }).first().click();
    await expect(gridOf(page).getByRole("option").first()).toBeVisible();
  });

  test("検索でグリッドが絞られ、ヘッダーが分母付きになる", async ({ page }) => {
    // 前提: 絞り込む前は全件で、分母が出ていない
    await expect(page.getByText("20 枚", { exact: true })).toBeVisible();

    await page.getByLabel("検索").fill("photo-001");
    // photo-0010〜0019 の 10 枚
    await expect(page.getByText("10 / 20 枚")).toBeVisible();
    await expect(gridOf(page).getByRole("option")).toHaveCount(10);
  });

  test("一致しない検索では 0 枚になる（エラーにしない）", async ({ page }) => {
    await page.getByLabel("検索").fill("存在しない名前");
    await expect(page.getByText("0 / 20 枚")).toBeVisible();
    await expect(gridOf(page).getByRole("option")).toHaveCount(0);
  });

  test("検索欄を空に戻すと全件に戻る", async ({ page }) => {
    const search = page.getByLabel("検索");
    await search.fill("photo-0001");
    await expect(gridOf(page).getByRole("option")).toHaveCount(1);

    await search.fill("");
    // 枚数はヘッダーで見る。20 枚は仮想スクロールの可視範囲を超えるので、
    // DOM のタイル数を数えても全件には届かない
    await expect(page.getByText("20 枚", { exact: true })).toBeVisible();
    expect(await tileNames(page, 1)).toEqual(["photo-0000.jpg"]);
  });

  test("更新日順は名前順と別の並びになる", async ({ page }) => {
    // 前提: 既定は名前の昇順
    expect(await tileNames(page, 3)).toEqual([
      "photo-0000.jpg",
      "photo-0001.jpg",
      "photo-0002.jpg",
    ]);

    await page.getByLabel("並び順").selectOption("modified");
    // キーを変えると日時は「新しい順」から見せる（GridFilterBar）
    await expect(page.getByRole("button", { name: /降順/ })).toBeVisible();
    // 更新日の降順 ── 入れ替えた順の逆から。名前の降順（0019, 0018, 0017）とは違う
    expect(await tileNames(page, 3)).toEqual([
      "photo-0018.jpg",
      "photo-0019.jpg",
      "photo-0016.jpg",
    ]);

    await page.getByRole("button", { name: /降順/ }).click();
    // 更新日の昇順 ── 名前の昇順（0000, 0001, 0002）とは違う
    expect(await tileNames(page, 3)).toEqual([
      "photo-0001.jpg",
      "photo-0000.jpg",
      "photo-0003.jpg",
    ]);
  });

  test("絞り込みで隠れた選択は枚数が画面に出て、変換対象からは減らない", async ({ page }) => {
    const options = gridOf(page).getByRole("option");
    await options.nth(0).click(); // photo-0000
    await options.nth(1).click(); // photo-0001
    await expect(page.getByRole("button", { name: "2 枚を変換" })).toBeVisible();
    // 前提: 絞り込む前は非表示の注記が出ていない
    await expect(page.getByText("枚は非表示")).toHaveCount(0);

    await page.getByLabel("検索").fill("photo-0019");
    // 前提: 選んだ 2 枚が実際にグリッドから消えていること。これが無いと
    // 「隠れていないから注記も出ない」でも緑になる
    await expect(options).toHaveCount(1);
    await expect(options.first()).toHaveAttribute("aria-label", /photo-0019/);

    await expect(page.getByText("2 枚選択中")).toBeVisible();
    await expect(page.getByText("（2 枚は非表示）")).toBeVisible();
    // **減らない。** 選択は表示と独立しているので、変換されるのは 2 枚のまま
    await expect(page.getByRole("button", { name: "2 枚を変換" })).toBeVisible();
  });

  test("情報モードの「次へ」は絞り込みの中だけを進む", async ({ page }) => {
    const options = gridOf(page).getByRole("option");
    await options.nth(9).click(); // photo-0009
    await page
      .getByRole("navigation", { name: "モード" })
      .getByRole("button", { name: "情報" })
      .click();

    // 「保存して次の写真へ」は canSave も見る（承認済み・変更あり）。
    // それを満たさないまま disabled を見ても、次があるかどうかの検査にならない
    await page.locator('[data-region="right"]').getByRole("button", { name: "許可する…" }).click();
    await page.getByLabel("タイトル").fill("夕暮れの港");

    const next = page.getByRole("button", { name: "保存して次の写真へ" });
    // **前提**: 絞り込む前の photo-0009 には次（photo-0010）があり、送れる状態
    await expect(next).toBeEnabled();

    // photo-0009 が絞り込みの最後になるようにする。編集対象は動かない
    await page.getByLabel("検索").fill("photo-000");
    await expect(options).toHaveCount(10);
    await expect(options.nth(9)).toHaveAttribute("aria-label", /photo-0009/);

    // 全体では photo-0010 が続いているが、画面に無いので送り先にしない
    await expect(next).toBeDisabled();
  });

  /**
   * スタブの `RATING_PATTERN`（`stub.ts`）を 20 枚に当てたときの内訳。
   * **選択肢のラベルではなく `RATING_PRESETS` を回す** ── 対応表の写しを
   * ここにもう 1 つ作ると、写し間違えても緑になる。
   * 20 も 12 の倍数ではないので、**`imageCount` を変えるとこの 7 値は黙って変わる**
   */
  const EXPECTED_COUNTS: Record<RatingPresetId, number> = {
    all: 20,
    rated: 12,
    min2: 10,
    min3: 8,
    min4: 5,
    only5: 3,
    unrated: 8,
  };

  test("★の 7 択それぞれでグリッドが絞られ、ヘッダーが分母付きになる", async ({ page }) => {
    // 前提条件: 絞り込む前は全件で、分母が出ていない
    await expect(page.getByText("20 枚", { exact: true })).toBeVisible();
    // 前提条件: スタブが★あり・なしを混ぜている（全部★なし／全部★ありだと
    // どの選択肢も同じ枚数になり、検査が成立しない）
    expect(EXPECTED_COUNTS.rated).toBeGreaterThan(0);
    expect(EXPECTED_COUNTS.unrated).toBeGreaterThan(0);

    const rating = page.getByLabel("評価");
    for (const preset of RATING_PRESETS) {
      await rating.selectOption(preset.id);
      const expected = EXPECTED_COUNTS[preset.id];
      if (expected === 20) {
        await expect(page.getByText("20 枚", { exact: true })).toBeVisible();
      } else {
        await expect(page.getByText(`${expected} / 20 枚`)).toBeVisible();
      }
    }
  });

  test("★の条件を変えるとスクロールが先頭へ戻る", async ({ page }) => {
    // 20 枚は viewport 1440x800 に収まってしまい、そもそもスクロールできない。
    // この検査だけ枚数を増やして貼り直す（★の内訳は見ないので枚数は自由）
    await installTauriStub(page, { imageCount: 300 });
    await page.goto("/");
    await page.getByRole("button", { name: "photos", exact: false }).first().click();
    await expect(gridOf(page).getByRole("option").first()).toBeVisible();

    const scroller = page.locator(".scroller");
    await scroller.evaluate((el) => (el.scrollTop = el.scrollHeight));
    // 前提条件: 実際に下までスクロールできている（0 のままだと自明に成立する）
    await expect.poll(() => scroller.evaluate((el) => el.scrollTop)).toBeGreaterThan(0);

    await page.getByLabel("評価").selectOption("min4");
    // 前提条件: 実際に絞り込まれている。これが無いと「絞り込み自体が効いていない」
    // 壊れ方と「絞り込んだがスクロールが戻らない」壊れ方が同じ赤になる。
    // 75 の導出: `stub.ts` の `RATING_PATTERN` は 12 周期で、★4 以上は 3 枚
    // （★5, ★4, ★5）。300 = 12 × 25 なので 3 × 25 = 75。**`imageCount` を
    // 12 の倍数から外すとこの数は変わる**
    await expect(page.getByText("75 / 300 枚")).toBeVisible();

    await expect.poll(() => scroller.evaluate((el) => el.scrollTop)).toBe(0);
  });

  test("★で隠れた選択も枚数が画面に出て、変換対象からは減らない", async ({ page }) => {
    const options = gridOf(page).getByRole("option");
    // photo-0000 は未評価（スタブの既定パターン）
    await options.nth(0).click();
    await expect(page.getByRole("button", { name: "1 枚を変換" })).toBeVisible();
    // 前提条件: 絞り込む前は非表示の注記が出ていない
    await expect(page.getByText("枚は非表示")).toHaveCount(0);

    await page.getByLabel("評価").selectOption("only5");

    // 前提条件: 選んだ 1 枚が実際にグリッドから消えていること
    await expect(options).toHaveCount(3);
    await expect(page.getByText("（1 枚は非表示）")).toBeVisible();
    // **減らない。** 選択は表示と独立している
    await expect(page.getByRole("button", { name: "1 枚を変換" })).toBeVisible();
  });

  test("絞り込み中に「保存して次の写真へ」を押すと、その写真は消えるがパネルは次へ送られる", async ({
    page,
  }) => {
    // photo-0001 は★5。「★5」に絞ると 3 枚（index 1, 8, 13）が残る
    await page.getByLabel("評価").selectOption("only5");
    const options = gridOf(page).getByRole("option");
    await expect(options).toHaveCount(3);
    await options.nth(0).click();
    await page
      .getByRole("navigation", { name: "モード" })
      .getByRole("button", { name: "情報" })
      .click();

    // canSave を満たす（承認済み ＋ 変更あり）。満たさないままボタンを押しても
    // 何も起きないので、検査そのものが成立しない
    await page.locator('[data-region="right"]').getByRole("button", { name: "許可する…" }).click();
    await page.getByLabel("タイトル").fill("夕暮れの港");
    // ★を 5 から 3 へ落とす。保存すると「★5」の条件から外れる
    const rating = page.getByRole("slider", { name: "レーティング" });
    await rating.focus();
    await rating.press("ArrowLeft");
    await rating.press("ArrowLeft");

    await page.getByRole("button", { name: "保存して次の写真へ" }).click();

    // グリッドから消える（3 → 2 枚）
    await expect(options).toHaveCount(2);
    // **パネルは次の写真へ送られている** ── 保存前に次を確定しているため
    // （`App.svelte` の `const next = nextImagePath;`）
    await expect(page.locator('[data-region="right"]').getByText("photo-0008.jpg")).toBeVisible();
  });

  test("絞り込み中に「保存」だけを押して写真が消えても、もう一度直して次へ送れる", async ({
    page,
  }) => {
    await page.getByLabel("評価").selectOption("only5");
    const options = gridOf(page).getByRole("option");
    await expect(options).toHaveCount(3);
    await options.nth(0).click();
    await page
      .getByRole("navigation", { name: "モード" })
      .getByRole("button", { name: "情報" })
      .click();
    await page.locator('[data-region="right"]').getByRole("button", { name: "許可する…" }).click();
    await page.getByLabel("タイトル").fill("夕暮れの港");
    const rating = page.getByRole("slider", { name: "レーティング" });
    await rating.focus();
    await rating.press("ArrowLeft");
    await rating.press("ArrowLeft");

    const save = page.getByRole("button", { name: "保存", exact: true });
    const next = page.getByRole("button", { name: "保存して次の写真へ" });
    // 前提条件: 押す前はどちらも有効（＝「元から無効」で緑にならないように）
    await expect(save).toBeEnabled();
    await expect(next).toBeEnabled();

    await save.click();

    await expect(options).toHaveCount(2);
    await expect(save).toBeDisabled();
    // 変更が無い間は、保存せずに送るボタンになる
    await expect(page.getByRole("button", { name: "次の写真へ", exact: true })).toBeEnabled();

    // 付けた★を直す。一覧から消えていても、並び順で後ろの写真（photo-0008）へ送れる
    await rating.focus();
    await rating.press("ArrowLeft");
    await expect(next).toBeEnabled();
    await next.click();
    await expect(page.locator('[data-region="right"]').getByText("photo-0008.jpg")).toBeVisible();
  });
});

/**
 * グリッドのヘッダー（spec §2-4・§7-2・D-15）。
 *
 * 部品は `data-part` で引く（クラス名はページ全体で他の部品と衝突しうる。容器は
 * `data-testid="grid-header"`）。ヘッダーの部品は縮まない（`flex: none`）ので、
 * 入りきらないと**潰れずに右へはみ出す**。実幅 ≥ 自然幅だけでは見逃すので、
 * 部品がヘッダーの左右の端の内側にあることも見る（memory: overflow-tests-miss-flex-shrink）
 */
const headerOf = (page: Page) => page.getByTestId("grid-header");

/** ヘッダーに出しうる部品。畳まれたものは `display: none` になる */
const HEADER_PARTS = [
  "view",
  "status",
  "count",
  "selected",
  "clear",
  "filters-toggle",
  "search-toggle",
  "search",
  "sort",
  "direction",
  "rating",
  "filters",
  "size",
  "primary",
] as const;
/**
 * ヘッダーの 1 段に左から並ぶ箱。隣り合う箱は重ならない ── 右寄せの枠は
 * `justify-content: flex-end` なので、入りきらない絞り込みは**左へ**はみ出して枚数群に重なり、
 * ヘッダーの端の検査には現れない
 */
const ROW_ORDER = ["view", "status", "filters", "size", "primary"];
/** 絞り込みの部品。どの段でも、このうち少なくとも 1 つは出ている */
const FILTER_PARTS = ["filters-toggle", "search-toggle", "search", "sort", "direction", "rating"];

type HeaderMode = "変換" | "情報";
const LAYOUTS: { width: number; mode: HeaderMode }[] = [
  { width: 1100, mode: "変換" },
  { width: 1100, mode: "情報" },
  { width: 1440, mode: "変換" },
  { width: 1440, mode: "情報" },
];

/** 隠れた選択の注記。2 枚（photo-0000 / 0001）を選んでから、どちらも外れる検索を掛ける */
const HIDDEN_NOTE = "（2 枚は非表示）";

/**
 * 検索欄に入れる。畳まれていれば、出ているアイコンを押してポップオーバーから入れる。
 * 入れたらフォーカスを外し、ポップオーバーを閉じた状態に戻す（ヘッダーの段組みを測るため）
 */
async function setQuery(page: Page, text: string) {
  const header = headerOf(page);
  const search = header.getByLabel("検索", { exact: true });
  if (!(await search.isVisible())) {
    for (const name of ["絞り込みと並べ替え", "ファイル名で絞り込む"]) {
      const toggle = header.getByRole("button", { name });
      if (await toggle.isVisible()) await toggle.click();
    }
  }
  await search.fill(text);
  await page.keyboard.press("Escape");
  await search.evaluate((el) => (el as HTMLElement).blur());
  await expect(search).not.toBeFocused();
}

/**
 * 既定幅（保存値なし）・指定の窓幅で開き、1 枚選んでからモードへ入る。
 * 変換は「N 枚選択中 / 全解除」を出すため、情報は編集対象を持たせるため
 */
async function openAt(page: Page, width: number, mode: HeaderMode) {
  await installTauriStub(page, { imageCount: 20 });
  await clearStorageOnce(page);
  await page.setViewportSize({ width, height: 800 });
  await page.goto("/");
  await page.getByRole("button", { name: "photos", exact: false }).first().click();
  await gridOf(page).getByRole("option").first().click();
  if (mode === "情報") {
    await page
      .getByRole("navigation", { name: "モード" })
      .getByRole("button", { name: "情報" })
      .click();
  }
  await expect(headerOf(page)).toBeVisible();
}

/** 出ている部品の実幅・自然幅・左右の端と、文字の部品の行の高さ */
const measureHeader = (page: Page) =>
  headerOf(page).evaluate(
    (header, names) => {
      const h = header.getBoundingClientRect();
      const parts = names.map((name) => {
        const el = header.querySelector<HTMLElement>(`[data-part="${name}"]`);
        if (el === null) return { name, shown: false as const };
        const r = el.getBoundingClientRect();
        if (getComputedStyle(el).display === "none" || r.width === 0) {
          return { name, shown: false as const };
        }
        return {
          name,
          shown: true as const,
          width: r.width,
          natural: el.scrollWidth,
          height: r.height,
          lineHeight: parseFloat(getComputedStyle(el).lineHeight),
          left: r.left,
          right: r.right,
        };
      });
      return { left: h.left, right: h.right, height: h.height, parts };
    },
    HEADER_PARTS as unknown as string[],
  );

test.describe("グリッドのヘッダー（1 段・既定幅）", () => {
  /**
   * 変換は、隠れた選択の注記が出ている状態（枚数群が一番長い）でも測る。
   * 注記が切れると「N 枚選択中」が嘘になる（GridHeader の Props の doc）
   */
  const NATURAL_CASES = [
    ...LAYOUTS.map((l) => ({ ...l, note: false })),
    { width: 1100, mode: "変換" as const, note: true },
    { width: 1440, mode: "変換" as const, note: true },
  ];
  for (const { width, mode, note } of NATURAL_CASES) {
    test(`header parts keep their natural width（${width}・${mode}${note ? "・注記あり" : ""}）`, async ({
      page,
    }) => {
      await openAt(page, width, mode);
      if (note) {
        await gridOf(page).getByRole("option").nth(1).click();
        await expect(page.getByText("2 枚選択中")).toBeVisible();
        await setQuery(page, "photo-0019");
        // 前提条件: 注記が出ている（出なければ一番長い状態を測っていない）
        await expect(headerOf(page).getByText(HIDDEN_NOTE)).toBeVisible();
      }
      const m = await measureHeader(page);
      const shown = m.parts.filter((p) => p.shown);
      const shownNames = shown.map((p) => p.name);

      // 前提条件: 切り替えと枚数はいつも出ていて、絞り込みは少なくとも 1 部品出ている
      // （全部畳まれて 0 件だと、下の検査は何も見ずに通る）
      expect(shownNames).toContain("view");
      expect(shownNames).toContain("count");
      expect(
        FILTER_PARTS.some((name) => shownNames.includes(name)),
        "絞り込みの部品が 1 つも出ていない",
      ).toBe(true);
      if (mode === "変換") {
        // 前提条件: 選択の文と全解除が出ている（ここが一番長く、縮みやすい）
        expect(shownNames).toContain("selected");
        expect(shownNames).toContain("clear");
      }

      for (const p of shown) {
        if (!p.shown) continue;
        expect(p.natural, `${p.name} の自然幅`).toBeGreaterThan(0);
        expect(p.width, `${p.name} が自然幅より潰れている`).toBeGreaterThanOrEqual(p.natural - 1);
        expect(p.left, `${p.name} がヘッダーの左へはみ出した`).toBeGreaterThanOrEqual(m.left - 0.5);
        expect(p.right, `${p.name} がヘッダーの右へはみ出した`).toBeLessThanOrEqual(m.right + 0.5);
      }
      // 1 段に並ぶ箱どうしが重ならない（出ているものだけを左から順に）
      const row = ROW_ORDER.map((name) => shown.find((p) => p.name === name)).filter(
        (p) => p !== undefined && p.shown,
      );
      // 前提条件: 切り替え・枚数群・絞り込みの 3 つは並んでいる
      expect(row.length).toBeGreaterThanOrEqual(3);
      for (let at = 1; at < row.length; at += 1) {
        const [prev, next] = [row[at - 1], row[at]];
        if (!prev?.shown || !next?.shown) continue;
        expect(prev.right, `${prev.name} と ${next.name} が重なった`).toBeLessThanOrEqual(
          next.left + 0.5,
        );
      }
      // 文字の部品は 1 行（折り返すと高さが増えるだけで scrollWidth には出ない）
      for (const p of shown) {
        if (!p.shown || !["count", "selected"].includes(p.name)) continue;
        expect(Number.isFinite(p.lineHeight), `${p.name} の line-height`).toBe(true);
        expect(p.height, `${p.name} が 2 行に折れている`).toBeLessThan(p.lineHeight * 1.5);
      }
      // 畳んだ部品は「出ていない」ことを Playwright 側でも確かめてから検査から外している
      for (const p of m.parts) {
        if (p.shown) continue;
        await expect(headerOf(page).locator(`[data-part="${p.name}"]`)).toBeHidden();
      }
    });
  }

  for (const { width, mode } of LAYOUTS) {
    test(`header is a single row（${width}・${mode}）`, async ({ page }) => {
      await openAt(page, width, mode);
      const { height } = await measureHeader(page);
      // 前提条件: 測れている
      expect(height).toBeGreaterThan(0);
      // 1 段の実測は 59px（部品 42 ＋ 余白 16 ＋ 境界線 1。計画の実施メモ Task 6）。
      // 旧ヘッダーは 2 段で約 127px（spec §9）。部品が 2 行に折れれば 42 × 2 を超える
      expect(height, "ヘッダーが 1 段に収まっていない").toBeLessThanOrEqual(64);
    });
  }

  for (const { width, mode } of LAYOUTS) {
    test(`grid has at least two columns at default widths（${width}・${mode}）`, async ({
      page,
    }) => {
      await openAt(page, width, mode);
      const tops = await gridOf(page)
        .getByRole("option")
        .evaluateAll((els) => els.map((el) => Math.round(el.getBoundingClientRect().top)));
      // 前提条件: タイルが描かれている
      expect(tops.length).toBeGreaterThan(0);
      const firstRow = tops.filter((top) => top === tops[0]).length;
      expect(firstRow, "1 行目のタイルが 2 枚未満").toBeGreaterThanOrEqual(2);
    });
  }

  for (const width of [1100, 1440]) {
    test(`inspector footer is visible without scrolling（${width}）`, async ({ page }) => {
      await openAt(page, width, "変換");
      const right = page.locator('[data-region="right"]');
      const modes = page.getByRole("navigation", { name: "モード" });

      // 変換: 理由の行（出力先が未選択）と主ボタン
      await expect(right.getByTestId("blocker-line")).toBeInViewport();
      await expect(right.getByRole("button", { name: "1 枚を変換" })).toBeInViewport();

      await modes.getByRole("button", { name: "情報" }).click();
      // 情報: 理由の行（書き込みが未許可）と、縦に積んだ 2 つのボタンの下の方
      await expect(right.getByText("このフォルダーへの書き込みが未許可です")).toBeInViewport();
      await expect(right.getByRole("button", { name: "保存", exact: true })).toBeInViewport();

      await modes.getByRole("button", { name: "フレーム" }).click();
      await expect(right.getByRole("button", { name: /保存$/ })).toBeInViewport();

      await modes.getByRole("button", { name: "振り分け" }).click();
      await expect(right.getByRole("button", { name: "振り分けを実行" })).toBeInViewport();
    });
  }

  test("folded filters open in a popover and still filter the grid", async ({ page }) => {
    await openAt(page, 1100, "情報");
    const header = headerOf(page);
    const toggle = header.getByRole("button", { name: "絞り込みと並べ替え" });
    const search = header.getByLabel("検索", { exact: true });
    // 前提条件: 1100 では絞り込みが 1 つのアイコンに畳まれ、検索欄は出ていない
    await expect(toggle).toBeVisible();
    await expect(search).toBeHidden();
    await expect(toggle).toHaveAttribute("aria-pressed", "false");

    await toggle.click();
    await expect(search).toBeFocused();
    await search.fill("photo-001");
    await expect(page.getByText("10 / 20 枚")).toBeVisible();
    await expect(header.getByLabel("並び順", { exact: true })).toBeVisible();
    await expect(header.getByLabel("評価", { exact: true })).toBeVisible();

    // Esc で閉じ、開いたボタンへ戻る。絞り込みが掛かっていることはアイコンの押下で見える
    await page.keyboard.press("Escape");
    await expect(search).toBeHidden();
    await expect(toggle).toBeFocused();
    await expect(toggle).toHaveAttribute("aria-pressed", "true");
    await expect(page.getByText("10 / 20 枚")).toBeVisible();
  });

  /**
   * 検索で選択が隠れて注記が出ると枚数群が伸び、右寄せの枠が縮んで検索欄が畳まれる段へ移る。
   * 打っている途中の入力欄は消えず、フォーカスと入力を保ったままポップオーバーへ移る
   */
  test("typing in search keeps focus while the hidden-selection note appears", async ({ page }) => {
    await openAt(page, 1440, "変換");
    await gridOf(page).getByRole("option").nth(1).click();
    await expect(page.getByText("2 枚選択中")).toBeVisible();
    const header = headerOf(page);
    const search = header.getByLabel("検索", { exact: true });
    const searchToggle = header.getByRole("button", { name: "ファイル名で絞り込む" });
    // 前提条件: 打つ前は検索欄が 1 段に並んでいる（検索アイコンは出ていない）
    await expect(search).toBeVisible();
    await expect(searchToggle).toBeHidden();

    await search.focus();
    await page.keyboard.type("photo-0019");
    // 前提条件: 注記が出て、実際に検索欄が畳まれる段へ移った（移らなければ何も検査していない）
    await expect(header.getByText(HIDDEN_NOTE)).toBeVisible();
    await expect(searchToggle).toBeVisible();

    await expect(search).toBeVisible();
    await expect(search).toBeFocused();
    await expect(search).toHaveValue("photo-0019");
    // 打ち続けられる
    await page.keyboard.press("Backspace");
    await expect(search).toHaveValue("photo-001");
  });

  test("スクリーンショットを残す（px を並べただけでは破綻が見えない）", async ({ page }) => {
    await openAt(page, 1100, "変換");
    for (const width of [1100, 1440]) {
      await page.setViewportSize({ width, height: 800 });
      await headerOf(page).screenshot({
        path: `e2e/__screenshots__/grid-header-${width}.png`,
        animations: "disabled",
      });
    }
  });
});
