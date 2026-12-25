import { expect, test, type Page } from "@playwright/test";
import { clearStorageOnce, installTauriStub, selectSegment, toggleSwitch } from "./stub";

/**
 * spec §5-3（フレームパネル）と spec §6 段階 7 の完了の目印
 * 「プリセットの作成／編集／削除が通り、`assets.warnings` が toast される」。
 *
 * 検査は spec の記述から導いてある。プリセットの改名は
 * **「改名であって複製ではない」** が spec の要件で、`api.ts` に rename が無く
 * 「保存 → 旧名を削除」で実現しているため、片方だけ落ちると黙って
 * プリセットが増える／消える。ここが本タスクで最も壊れやすい。
 */

/** フォルダーを開いて 1 枚選び、見本写真を持たせた状態でフレームモードへ入る */
async function enterFrameMode(page: Page) {
  await page.getByRole("button", { name: "photos", exact: false }).first().click();
  await page.getByRole("listbox", { name: "写真" }).getByRole("option").first().click();
  await page
    .getByRole("navigation", { name: "モード" })
    .getByRole("button", { name: "フレーム" })
    .click();
}

test.describe("フレームモード", () => {
  test.beforeEach(async ({ page }) => {
    await installTauriStub(page, { imageCount: 12 });
    await clearStorageOnce(page);
    await page.goto("/");
    await enterFrameMode(page);
  });

  test("pad note follows the convert mode (F8)", async ({ page }) => {
    const modes = page.getByRole("navigation", { name: "モード" });
    const right = page.locator('[data-region="right"]');
    const cropNote = right.getByText("変換モードが Crop のため、フレームは出力されません");
    // 前提条件: 変換モードの初期値 crop では注記が出ている（出ない状態の検査の前に、出る状態を見る）
    await expect(cropNote).toBeVisible();
    await expect(right.getByRole("button", { name: "Pad にしてフレームを付ける" })).toBeVisible();

    await right.getByRole("button", { name: "Pad にしてフレームを付ける" }).click();
    await expect(cropNote).toHaveCount(0);
    await expect(right.getByRole("button", { name: "Pad にしてフレームを付ける" })).toHaveCount(0);

    // 値は変換モードと共有なので、戻ると Pad が選ばれている
    await modes.getByRole("button", { name: "変換" }).click();
    await expect(page.getByRole("radio", { name: "Pad" })).toBeChecked();
    // 「Exif フレームを付ける」もオンになっている。オフのままだと、注記が消えたのに出力に付かない
    await expect(page.getByRole("checkbox", { name: "Exif フレームを付ける" })).toBeChecked();

    // quality では Quality の文で出る。pad に戻すとまた出ない
    await selectSegment(page, "Quality");
    await modes.getByRole("button", { name: "フレーム" }).click();
    await expect(
      right.getByText("変換モードが Quality のため、フレームは出力されません"),
    ).toBeVisible();
    await modes.getByRole("button", { name: "変換" }).click();
    await selectSegment(page, "Pad");
    await modes.getByRole("button", { name: "フレーム" }).click();
    await expect(right.getByText(/変換モードが .+ のため/)).toHaveCount(0);
    await expect(right.getByRole("button", { name: "Pad にしてフレームを付ける" })).toHaveCount(0);
  });

  test("pad でもフレームがオフなら、出力されないことを知らせて直せる", async ({ page }) => {
    const modes = page.getByRole("navigation", { name: "モード" });
    const right = page.locator('[data-region="right"]');
    await modes.getByRole("button", { name: "変換" }).click();
    await selectSegment(page, "Pad");
    await modes.getByRole("button", { name: "フレーム" }).click();

    const note = right.getByText(
      "変換の「Exif フレームを付ける」がオフのため、フレームは出力されません",
    );
    await expect(note).toBeVisible();
    await right.getByRole("button", { name: "フレームを付ける", exact: true }).click();
    await expect(note).toHaveCount(0);
    await modes.getByRole("button", { name: "変換" }).click();
    await expect(page.getByRole("checkbox", { name: "Exif フレームを付ける" })).toBeChecked();
  });

  test("カスタムテキストを入力すると、表示項目の「テキスト」もオンになる", async ({ page }) => {
    const right = page.locator('[data-region="right"]');
    const item = right.getByRole("button", { name: "テキスト", exact: true });
    await expect(item).toHaveAttribute("aria-pressed", "false");

    await right.getByRole("button", { name: "カスタムテキスト" }).click();
    const input = right.getByRole("textbox", { name: "テキスト" });
    await input.fill("@me");
    await expect(item).toHaveAttribute("aria-pressed", "true");

    // 自分でオフにしたものは、消しただけでは戻さない
    await item.click();
    await input.fill("");
    await expect(item).toHaveAttribute("aria-pressed", "false");
  });

  test("rename via the pencil button (F14)", async ({ page }) => {
    const left = page.locator('[data-region="left"]');
    // 同梱の default: 前提条件として一覧が描かれていて、ほかの項目の ✎ は出ている
    await page.getByRole("button", { name: "新規プリセット" }).click();
    await page.getByRole("button", { name: "新規保存" }).click();
    await expect(left.getByRole("button", { name: "preset-1", exact: true })).toBeVisible();
    await expect(left.getByRole("button", { name: "default", exact: true })).toBeVisible();
    await expect(left.getByRole("button", { name: "preset-1 の名前を変更" })).toBeVisible();
    await expect(left.getByRole("button", { name: "default の名前を変更" })).toHaveCount(0);
    await expect(left.getByRole("button", { name: "default を削除" })).toHaveCount(0);
    // 左下の注記は無い（前提条件は上の「一覧が描かれている」）
    await expect(page.getByText("ダブルクリックで改名できます")).toHaveCount(0);

    await left.getByRole("button", { name: "preset-1 の名前を変更" }).click();
    const rename = page.getByRole("textbox", { name: "プリセット名" });
    await rename.fill("夜景");
    await rename.press("Enter");
    await page.getByRole("button", { name: "名前を変えて保存" }).click();

    // 改名であって複製ではない
    await expect(left.getByRole("button", { name: "夜景", exact: true })).toBeVisible();
    await expect(left.getByRole("button", { name: "preset-1", exact: true })).toHaveCount(0);
  });

  test("double click still renames", async ({ page }) => {
    await page.getByRole("button", { name: "新規プリセット" }).click();
    await page.getByRole("button", { name: "新規保存" }).click();
    const item = page
      .locator('[data-region="left"]')
      .getByRole("button", { name: "preset-1", exact: true });
    await expect(item).toBeVisible();
    await item.dblclick();
    await expect(page.getByRole("textbox", { name: "プリセット名" })).toBeVisible();
  });

  test("inspector headings: background is separate from the preset list", async ({ page }) => {
    const right = page.locator('[data-region="right"]');
    for (const name of [
      "背景色（変換と共通）",
      "配置",
      "表示項目",
      "フォント",
      "カスタムテキスト",
    ]) {
      await expect(right.getByRole("heading", { name })).toBeVisible();
    }
    // プリセットの見出しは左。背景色は右にだけある
    await expect(
      page.locator('[data-region="left"]').getByRole("heading", { name: "背景色（変換と共通）" }),
    ).toHaveCount(0);
  });

  for (const viewport of [
    { width: 1440, height: 800 },
    { width: 1300, height: 1000 },
  ]) {
    test(`preview fills the center at ${viewport.width}x${viewport.height}`, async ({
      page,
    }, testInfo) => {
      await page.setViewportSize(viewport);
      const img = page.getByRole("img", { name: "Exif フレームのプレビュー" });
      await expect(img).toBeVisible();
      const stage = page.locator("[data-frame-stage]");
      // 縦横比が絵のものに合うまで待つ（load 後に更新される）
      await expect
        .poll(async () =>
          img.evaluate((el: HTMLImageElement) => {
            const r = el.getBoundingClientRect();
            return Math.abs(r.width / r.height - el.naturalWidth / el.naturalHeight) < 0.01;
          }),
        )
        .toBe(true);
      const [i, st] = await Promise.all([
        img.evaluate((el) => el.getBoundingClientRect().toJSON()),
        stage.evaluate((el) => el.getBoundingClientRect().toJSON()),
      ]);
      // 前提条件: 領域が 400px の絵より大きい（等倍のままでも収まる広さなら「一杯」を見ていない）
      expect(st.width).toBeGreaterThan(500);
      // 中に収まり、幅か高さが内寸と 2px 以内で一致する
      expect(i.width).toBeLessThanOrEqual(st.width + 1);
      expect(i.height).toBeLessThanOrEqual(st.height + 1);
      expect(
        Math.min(Math.abs(i.width - st.width), Math.abs(i.height - st.height)),
      ).toBeLessThanOrEqual(2);
      await page.screenshot({
        animations: "disabled",
        path: testInfo.outputPath(`frame-${viewport.width}x${viewport.height}.png`),
      });
    });
  }

  test("sample strip changes only the sample", async ({ page }) => {
    const requests = () =>
      page.evaluate(() => ((window as any).__framePreviewRequests ?? []).map((r: any) => r.path));
    const lastRequest = async () => (await requests()).at(-1);
    // 前提条件: ストリップを押す前の要求は元の写真（enterFrameMode が選んだ 1 枚目）
    await expect.poll(lastRequest).toBe("/photos/0.jpg");

    await page.getByRole("button", { name: "6 枚目 photo-0005.jpg" }).click();
    await expect.poll(lastRequest).toBe("/photos/5.jpg");

    // 情報へ移ってもグリッドの太枠は元の写真のまま
    await page
      .getByRole("navigation", { name: "モード" })
      .getByRole("button", { name: "情報" })
      .click();
    const grid = page.getByRole("listbox", { name: "写真" });
    await expect(grid.getByRole("option").first()).toBeVisible();
    const selected = grid.getByRole("option", { selected: true });
    await expect(selected).toHaveCount(1);
    await expect(selected).toHaveAccessibleName(/photo-0000/);
  });
  test("背景色は変換設定と同じ値を指す（spec §5-3）", async ({ page }) => {
    // 前提条件: フレームパネルの背景色は初期状態で「白」。ここが最初から黒だと
    // 「黒になった」は何も検出しない
    await expect(page.getByRole("radio", { name: "白" })).toBeChecked();
    // SegmentedButton の input は隠してあり、当たり判定は可視ラベルが取る
    await selectSegment(page, "黒");

    // 変換モードへ戻ると、変換設定側の背景色も黒になっている。
    // 値が 1 つでなければ、変換設定は白のままになる
    await page
      .getByRole("navigation", { name: "モード" })
      .getByRole("button", { name: "変換" })
      .click();
    await selectSegment(page, "Pad");
    await expect(page.getByRole("radio", { name: "黒" })).toBeChecked();
  });

  test("見本写真のプレビューが中央に出る", async ({ page }) => {
    await expect(page.getByRole("img", { name: "Exif フレームのプレビュー" })).toBeVisible();
  });

  test("生成が始まる前に「生成できませんでした」を出さない", async ({ page }) => {
    // プレビューの生成は 300ms の debounce を挟む。その待ち時間に失敗の文言を
    // 出すと、まだ 1 度も要求していない状態を「失敗」と偽って伝えることになる。
    //
    // **`toBeHidden()` では検出できない。** 自動リトライが 300ms を待ち越して
    // しまい、窓の中に何が出ていたかを見ずに通る（実測で確認済み）。
    // 画面に出た文字列を MutationObserver で全部記録して、その履歴を見る
    await page.evaluate(() => {
      const seen: string[] = [];
      (window as unknown as { __seenText: string[] }).__seenText = seen;
      new MutationObserver(() => seen.push(document.body.innerText)).observe(document.body, {
        childList: true,
        subtree: true,
        characterData: true,
      });
    });

    const modes = page.getByRole("navigation", { name: "モード" });
    await modes.getByRole("button", { name: "変換" }).click();
    await modes.getByRole("button", { name: "フレーム" }).click();

    // 前提条件: この後ちゃんと絵が出ること。ずっと出ないなら
    // 「失敗と出ない」は失敗を握りつぶしただけになる
    await expect(page.getByRole("img", { name: "Exif フレームのプレビュー" })).toBeVisible();

    const seen = await page.evaluate(
      () => (window as unknown as { __seenText: string[] }).__seenText,
    );
    // 前提条件: 記録が空でないこと。空なら「出なかった」は自明に成立する
    expect(seen.length).toBeGreaterThan(0);
    expect(seen.filter((t) => t.includes("プレビューを生成できませんでした"))).toEqual([]);
  });

  test("表示項目チップの入切が押下状態に出る", async ({ page }) => {
    const chip = page.getByRole("button", { name: "日時" });
    // 前提条件: 既定では日時は切
    await expect(chip).toHaveAttribute("aria-pressed", "false");
    await chip.click();
    await expect(chip).toHaveAttribute("aria-pressed", "true");
  });

  test("組み込みプリセットは削除も改名もできない", async ({ page }) => {
    // 組み込みはユーザーファイルが無くても常に存在する必要がある
    // 前提条件: 一覧が描かれていること。描かれる前は削除ボタンが無いのが当たり前
    const builtin = page.getByRole("button", { name: "default", exact: true });
    await expect(builtin).toBeVisible();
    await expect(page.getByRole("button", { name: "default を削除" })).toHaveCount(0);
    await builtin.dblclick();
    await expect(page.getByRole("textbox", { name: "プリセット名" })).toHaveCount(0);
  });

  test("新規プリセットを作ると一覧に増える", async ({ page }) => {
    await page.getByRole("button", { name: "新規プリセット" }).click();
    // 保存前はディスク上に実体が無い。押した結果が「増える」ことを文言が示す
    await expect(page.getByRole("button", { name: "新規保存" })).toBeEnabled();
    await page.getByRole("button", { name: "新規保存" }).click();
    await expect(page.getByRole("button", { name: "preset-1", exact: true })).toBeVisible();
    await expect(page.getByRole("button", { name: "default", exact: true })).toBeVisible();
  });

  test("改名は改名であって複製ではない（spec §5-3）", async ({ page }) => {
    // 改名できるプリセットを 1 つ作る（組み込みの default は改名できない）
    await page.getByRole("button", { name: "新規プリセット" }).click();
    await page.getByRole("button", { name: "新規保存" }).click();
    // 前提条件: 保存されて一覧に出ていること。ここが無いと
    // 「旧名が消えた」は「そもそも作られていない」でも成立してしまう
    await expect(page.getByRole("button", { name: "preset-1", exact: true })).toBeVisible();

    await page.getByRole("button", { name: "preset-1", exact: true }).dblclick();
    const rename = page.getByRole("textbox", { name: "プリセット名" });
    await rename.fill("夜景");
    await rename.press("Enter");

    await expect(page.getByRole("button", { name: "名前を変えて保存" })).toBeEnabled();
    await page.getByRole("button", { name: "名前を変えて保存" }).click();

    await expect(page.getByRole("button", { name: "夜景", exact: true })).toBeVisible();
    // 旧名は残らない。ここが残るなら「複製」になっている
    await expect(page.getByRole("button", { name: "preset-1", exact: true })).toHaveCount(0);
  });

  test("既存の名前に改名しようとすると保存できない", async ({ page }) => {
    // 通すと「上書き ＋ 旧名の削除」で 2 つが 1 つになり、黙って 1 つ消える
    await page.getByRole("button", { name: "新規プリセット" }).click();
    await page.getByRole("button", { name: "新規保存" }).click();
    await page.getByRole("button", { name: "preset-1", exact: true }).dblclick();
    const rename = page.getByRole("textbox", { name: "プリセット名" });
    await rename.fill("default");
    await rename.press("Enter");

    await expect(page.getByText("同じ名前のプリセットが既にあります")).toBeVisible();
    await expect(page.getByRole("button", { name: "名前を変えて保存" })).toBeDisabled();
  });

  test("削除したプリセットは、その後保存しても復活しない", async ({ page }) => {
    await page.getByRole("button", { name: "新規プリセット" }).click();
    await page.getByRole("button", { name: "新規保存" }).click();
    // 前提条件: 消す対象が実在すること
    await expect(page.getByRole("button", { name: "preset-1", exact: true })).toBeVisible();

    await page.getByRole("button", { name: "preset-1 を削除" }).click();
    await page.getByRole("alertdialog").getByRole("button", { name: "削除", exact: true }).click();
    await expect(page.getByRole("button", { name: "preset-1", exact: true })).toHaveCount(0);

    // 編集中のプリセットを消したので、下書きはディスク上に無い実体を指している。
    // ここで保存すると、消したはずのプリセットが書き戻される。
    // 「保存」は変更があるときだけ押せるので、先に 1 つ編集する
    await page.getByRole("button", { name: "日時" }).click();
    await page.getByRole("button", { name: /^(保存|新規保存)$/ }).click();
    // 前提条件: 保存が実際に通ったこと（default への保存。通らなければ「復活しない」は自明）
    await expect(page.getByText("プリセット「default」を保存しました")).toBeVisible();
    await expect(page.getByRole("button", { name: "preset-1", exact: true })).toHaveCount(0);
  });
});

test.describe("フレームの見本（フォルダーの状態）", () => {
  const modes = (page: Page) => page.getByRole("navigation", { name: "モード" });

  test.beforeEach(async ({ page }) => {
    await installTauriStub(page, { imageCount: 12 });
    await clearStorageOnce(page);
    await page.goto("/");
  });

  test("entering frame adopts the last touched photo", async ({ page }) => {
    await page.getByRole("button", { name: "photos", exact: false }).first().click();
    const options = page.getByRole("listbox", { name: "写真" }).getByRole("option");
    await options.nth(0).click();
    await options.nth(2).click();
    await modes(page).getByRole("button", { name: "フレーム" }).click();
    await expect
      .poll(() => page.evaluate(() => ((window as any).__framePreviewRequests ?? []).at(-1)?.path))
      .toBe("/photos/2.jpg");
    await expect(page.getByRole("button", { name: "3 枚目 photo-0002.jpg" })).toHaveAttribute(
      "aria-current",
      "true",
    );
  });

  test("changing folder drops the sample", async ({ page }) => {
    await page.getByRole("button", { name: "photos", exact: false }).first().click();
    await page.getByRole("listbox", { name: "写真" }).getByRole("option").first().click();
    await modes(page).getByRole("button", { name: "フレーム" }).click();
    await page.getByRole("button", { name: "6 枚目 photo-0005.jpg" }).click();
    const requests = () =>
      page.evaluate(() => ((window as any).__framePreviewRequests ?? []).map((r: any) => r.path));
    // 前提条件: 旧フォルダーの写真で要求が出ていた
    await expect.poll(async () => (await requests()).at(-1)).toBe("/photos/5.jpg");

    await modes(page).getByRole("button", { name: "変換" }).click();
    await page.getByRole("button", { name: "archive", exact: false }).first().click();
    await expect(
      page.getByRole("listbox", { name: "写真" }).getByRole("option").first(),
    ).toBeVisible();
    const before = (await requests()).length;
    await modes(page).getByRole("button", { name: "フレーム" }).click();

    await expect(page.getByText("下のストリップから見本の写真を選んでください")).toBeVisible();
    // 要求は 300ms の debounce の後に出る。その先まで待って、増えていないことを見る
    await page.waitForTimeout(800);
    expect(await requests()).toHaveLength(before);
  });

  test("no folder message", async ({ page }) => {
    await modes(page).getByRole("button", { name: "フレーム" }).click();
    await expect(page.getByText("変換か情報でフォルダーを開くと、見本を選べます")).toBeVisible();
    await expect(page.getByLabel("見本の写真")).toHaveCount(0);

    // フォルダーを開いた後は、見本が無いだけの文言に変わり、ストリップが出る
    await modes(page).getByRole("button", { name: "変換" }).click();
    await page.getByRole("button", { name: "photos", exact: false }).first().click();
    await expect(
      page.getByRole("listbox", { name: "写真" }).getByRole("option").first(),
    ).toBeVisible();
    await modes(page).getByRole("button", { name: "フレーム" }).click();
    await expect(page.getByText("下のストリップから見本の写真を選んでください")).toBeVisible();
    await expect(page.getByLabel("見本の写真")).toBeVisible();
  });
});

/**
 * 警告のスタブ設定が上の describe と衝突するので分ける。
 * spec §5-3: アセット由来の警告は返ってくるので toast し、重複抑止も維持する。
 */
test.describe("フレームモードの警告", () => {
  const WARNING = "model_map の書式が不正です";

  test.beforeEach(async ({ page }) => {
    await installTauriStub(page, { imageCount: 4, frameWarnings: [WARNING] });
    await clearStorageOnce(page);
    await page.goto("/");
    await enterFrameMode(page);
  });

  test("アセット由来の警告は toast される（spec §5-3 / S6-M15）", async ({ page }) => {
    await expect(page.getByRole("region", { name: "通知" }).getByText(WARNING)).toBeVisible();
  });

  test("同じ警告はプレビューを作り直しても一度しか出ない（spec §5-3）", async ({ page }) => {
    const shown = page.getByRole("region", { name: "通知" }).getByText(WARNING);
    await expect(shown).toHaveCount(1);

    // プレビューを作り直させる
    await page.getByRole("button", { name: "日時" }).click();

    // 前提条件: 2 回目の生成が実際に起きたこと。起きていなければ
    // 「増えていない」は抑止が働いたからではなく、何も呼ばれていないからになる
    await expect
      .poll(() => page.evaluate(() => (window as any).__framePreviewRequests?.length ?? 0))
      .toBeGreaterThanOrEqual(2);

    await expect(shown).toHaveCount(1);
  });
});

/**
 * spec §5-3「未保存の扱い（F1）」。フレームの編集が、別のプリセットへの切替・＋で黙って消えない。
 * 「ディスク上のプリセットが 2 つ」ある状態（default と preset-1）を作ってから始める。
 */
test.describe("フレームの未保存の扱い", () => {
  const modes = (page: Page) => page.getByRole("navigation", { name: "モード" });
  const unsavedMarks = (page: Page) =>
    page.locator('[data-region="left"]').getByRole("img", { name: "未保存" });
  const guard = (page: Page) =>
    page.getByRole("alertdialog", { name: "保存していない変更があります" });
  const preset = (page: Page, name: string) =>
    page.locator('[data-region="left"]').getByRole("button", { name, exact: true });
  // ダイアログが背面を隠している間も読めるよう includeHidden にする
  const dateChip = (page: Page) => page.getByRole("button", { name: "日時", includeHidden: true });

  /** default と preset-1 を作り、default を編集中（未編集）の状態にする */
  async function withTwoPresets(page: Page) {
    await page.getByRole("button", { name: "新規プリセット" }).click();
    await page.getByRole("button", { name: "新規保存" }).click();
    await expect(preset(page, "preset-1")).toBeVisible();
    await preset(page, "default").click();
    await expect(preset(page, "default")).toHaveAttribute("aria-current", "true");
    // 前提条件: 編集前は「日時」が切で、未保存の印が 0 件
    await expect(dateChip(page)).toHaveAttribute("aria-pressed", "false");
    await expect(unsavedMarks(page)).toHaveCount(0);
    await expect(guard(page)).toHaveCount(0);
  }

  test.beforeEach(async ({ page }) => {
    await installTauriStub(page, { imageCount: 12 });
    await clearStorageOnce(page);
    await page.goto("/");
    await enterFrameMode(page);
  });

  test("switching preset with edits asks first", async ({ page }) => {
    await withTwoPresets(page);
    await dateChip(page).click();
    await expect(unsavedMarks(page)).toHaveCount(1);

    await preset(page, "preset-1").click();
    await expect(guard(page)).toBeVisible();
    // まだ移っていない
    await expect(preset(page, "default")).toHaveAttribute("aria-current", "true");

    await guard(page).getByRole("button", { name: "破棄して移動" }).click();
    await expect(guard(page)).toHaveCount(0);
    await expect(preset(page, "preset-1")).toHaveAttribute("aria-current", "true");

    // 破棄したので、戻ると「日時」は切に戻っている
    await preset(page, "default").click();
    await expect(preset(page, "default")).toHaveAttribute("aria-current", "true");
    await expect(dateChip(page)).toHaveAttribute("aria-pressed", "false");
    await expect(unsavedMarks(page)).toHaveCount(0);
  });

  test("save and leave keeps the edit", async ({ page }) => {
    await withTwoPresets(page);
    await dateChip(page).click();
    await preset(page, "preset-1").click();
    await guard(page).getByRole("button", { name: "保存して移動" }).click();

    await expect(guard(page)).toHaveCount(0);
    await expect(preset(page, "preset-1")).toHaveAttribute("aria-current", "true");

    await preset(page, "default").click();
    await expect(preset(page, "default")).toHaveAttribute("aria-current", "true");
    await expect(dateChip(page)).toHaveAttribute("aria-pressed", "true");
    // 保存済みなので印は無く、押し直しでダイアログも出ない
    await expect(unsavedMarks(page)).toHaveCount(0);
  });

  test("plus also asks first", async ({ page }) => {
    await withTwoPresets(page);
    // 破棄
    await dateChip(page).click();
    await page.getByRole("button", { name: "新規プリセット" }).click();
    await expect(guard(page)).toBeVisible();
    await guard(page).getByRole("button", { name: "破棄して移動" }).click();
    await expect(page.getByRole("button", { name: "新規保存" })).toBeVisible();
    // 新規の下書きから戻ると dirty なのでまた聞かれる。破棄して default へ
    await preset(page, "default").click();
    await guard(page).getByRole("button", { name: "破棄して移動" }).click();
    await expect(dateChip(page)).toHaveAttribute("aria-pressed", "false");

    // 保存
    await dateChip(page).click();
    await page.getByRole("button", { name: "新規プリセット" }).click();
    await guard(page).getByRole("button", { name: "保存して移動" }).click();
    await expect(guard(page)).toHaveCount(0);
    await expect(page.getByRole("button", { name: "新規保存" })).toBeVisible();
    await preset(page, "default").click();
    await guard(page).getByRole("button", { name: "破棄して移動" }).click();
    await expect(dateChip(page)).toHaveAttribute("aria-pressed", "true");
  });

  test("editing preset clicked again does nothing", async ({ page }) => {
    await withTwoPresets(page);
    await dateChip(page).click();
    // 前提条件: 編集済み（dirty）でなければ「聞かれない」は自明
    await expect(unsavedMarks(page)).toHaveCount(1);
    await preset(page, "default").click();
    await expect(guard(page)).toHaveCount(0);
    await expect(dateChip(page)).toHaveAttribute("aria-pressed", "true");
  });

  test("no dialog when moving between modes", async ({ page }) => {
    await withTwoPresets(page);
    await dateChip(page).click();
    // 前提条件: dirty であること
    await expect(unsavedMarks(page)).toHaveCount(1);

    await modes(page).getByRole("button", { name: "変換" }).click();
    await expect(page.getByRole("heading", { name: "変換モード" })).toBeVisible();
    await expect(guard(page)).toHaveCount(0);

    await modes(page).getByRole("button", { name: "フレーム" }).click();
    await expect(dateChip(page)).toHaveAttribute("aria-pressed", "true");
    await expect(unsavedMarks(page)).toHaveCount(1);
    await expect(guard(page)).toHaveCount(0);
  });

  test("save is enabled only when dirty", async ({ page }) => {
    const save = page.getByRole("button", { name: "保存", exact: true });
    // 前提条件: ボタンが描かれていて、何も触っていない
    await expect(save).toBeVisible();
    await expect(save).toBeDisabled();
    await dateChip(page).click();
    await expect(save).toBeEnabled();
    // 元に戻せば変更なし
    await dateChip(page).click();
    await expect(save).toBeDisabled();
  });

  test("frame-only dirty reaches set_unsaved_state", async ({ page }) => {
    const lastUnsaved = () =>
      page.evaluate(() => {
        const calls = (window as any).__stubCalls as { cmd: string; args: any }[];
        const hits = calls.filter((c) => c.cmd === "set_unsaved_state");
        return hits.length === 0 ? null : hits[hits.length - 1].args.unsaved;
      });
    await withTwoPresets(page);
    // 前提条件: 触る前は false（＝「常に true」ではない）。情報の下書きは触らない
    await expect.poll(lastUnsaved).toBe(false);

    await dateChip(page).click();
    await expect.poll(lastUnsaved).toBe(true);

    await preset(page, "preset-1").click();
    await guard(page).getByRole("button", { name: "破棄して移動" }).click();
    await expect.poll(lastUnsaved).toBe(false);
  });

  test("convert shows the frame draft note", async ({ page }) => {
    const note = page.getByText(
      "フレームで未保存の変更があります（変換には保存済みの内容が使われます）",
    );
    await modes(page).getByRole("button", { name: "変換" }).click();
    await selectSegment(page, "Pad");
    await toggleSwitch(page, "Exif フレームを付ける");
    // 前提条件: 選択が見えていて、編集前は注記が無い
    await expect(page.getByLabel("プリセット")).toHaveValue("default");
    await expect(note).toHaveCount(0);

    await modes(page).getByRole("button", { name: "フレーム" }).click();
    await dateChip(page).click();
    await modes(page).getByRole("button", { name: "変換" }).click();
    await expect(note).toBeVisible();

    await modes(page).getByRole("button", { name: "フレーム" }).click();
    await page.getByRole("button", { name: "保存", exact: true }).click();
    await modes(page).getByRole("button", { name: "変換" }).click();
    await expect(page.getByLabel("プリセット")).toHaveValue("default");
    await expect(note).toHaveCount(0);
  });
});

test.describe("フレームの保存に失敗する", () => {
  test("failed save keeps the dialog and the draft", async ({ page }) => {
    await installTauriStub(page, { imageCount: 4, failSavePreset: true });
    await clearStorageOnce(page);
    await page.goto("/");
    await enterFrameMode(page);

    const guard = page.getByRole("alertdialog", { name: "保存していない変更があります" });
    const chip = page.getByRole("button", { name: "日時", includeHidden: true });
    // ＋で新規の下書きを作り、編集する（保存が通らないので下書きは新規でしか作れない）
    await page.getByRole("button", { name: "新規プリセット" }).click();
    await chip.click();
    await expect(chip).toHaveAttribute("aria-pressed", "true");
    await expect(guard).toHaveCount(0);

    await page
      .locator('[data-region="left"]')
      .getByRole("button", { name: "default", exact: true })
      .click();
    await guard.getByRole("button", { name: "保存して移動" }).click();

    // 失敗は toast で伝わり、ダイアログは残る
    await expect(
      page.getByRole("region", { name: "通知" }).getByText(/プリセットの保存に失敗しました/),
    ).toBeVisible();
    await expect(guard).toBeVisible();
    // 移っていない・下書きも残っている
    await expect(chip).toHaveAttribute("aria-pressed", "true");
    await expect(page.getByRole("button", { name: "新規保存", includeHidden: true })).toBeVisible();

    // キャンセルで閉じても下書きは残る
    await guard.getByRole("button", { name: "キャンセル" }).click();
    await expect(guard).toHaveCount(0);
    await expect(chip).toHaveAttribute("aria-pressed", "true");
  });
});

test.describe("一覧の読み込み前にフレームへ入る", () => {
  test("no false dirty when entering before presets load", async ({ page }) => {
    await installTauriStub(page, { imageCount: 4, holdPresets: true });
    await clearStorageOnce(page);
    await page.goto("/");
    await enterFrameMode(page);

    const left = page.locator('[data-region="left"]');
    // 前提条件: 一覧はまだ空（既定値から起こした下書きの経路に入っている）
    await expect(page.getByRole("button", { name: "新規保存" })).toBeVisible();
    await expect(left.getByRole("button", { name: "default", exact: true })).toHaveCount(0);

    await page.evaluate(() => (window as any).__releaseHeld());
    // 前提条件: 応答後の一覧に同名の default がある
    await expect(left.getByRole("button", { name: "default", exact: true })).toBeVisible();

    await expect(left.getByRole("img", { name: "未保存" })).toHaveCount(0);
    await expect(page.getByText("同じ名前のプリセットが既にあります")).toHaveCount(0);
    // 起こし直されて、ディスク上の default を編集している扱いになる
    await expect(page.getByRole("button", { name: "保存", exact: true })).toBeDisabled();
    await page.getByRole("button", { name: "日時" }).click();
    await expect(page.getByRole("button", { name: "保存", exact: true })).toBeEnabled();
  });
});
