import { expect, test, type Page } from "@playwright/test";
import * as dto from "../src/lib/dto.contract";
import { clearStorageOnce, installTauriStub, selectSegment, toggleSwitch } from "./stub";

/**
 * spec §5-1（変換パネル）と §3-2（選択の寿命）。
 * 出力幅と最大サイズの規則は CLAUDE.md の CLI 仕様と同じもの
 * （`--max-width` は crop / pad 限定で 4 の倍数へ切り捨て、`--max-size` は 1〜1024）。
 */
test.describe("変換パネル", () => {
  test.beforeEach(async ({ page }) => {
    await installTauriStub(page, { imageCount: 12 });
    await clearStorageOnce(page);
    await page.goto("/");
    await page.getByRole("button", { name: "photos", exact: false }).first().click();
  });

  test("主ボタンが選択枚数を持つ", async ({ page }) => {
    await expect(page.getByRole("button", { name: "0 枚を変換" })).toBeDisabled();
    await page.getByRole("option", { name: /photo-0000/ }).click();
    await expect(page.getByRole("button", { name: "1 枚を変換" })).toBeVisible();
  });

  test("reason line follows the blocking condition", async ({ page }) => {
    const panel = page.locator('[data-region="right"]');
    const reason = panel.getByTestId("blocker-line");
    const convertButton = panel.getByRole("button", { name: /枚を変換$/ });

    // 開いた直後: 写真が 0 枚
    await expect(reason).toHaveText("写真を選ぶと変換できます");
    await expect(convertButton).toBeDisabled();

    // 1 枚選ぶと出力先の理由とリンクに替わる（まだ押せない）
    await page.getByRole("option", { name: /photo-0000/ }).click();
    await expect(reason).toContainText("出力先を選ぶと変換できます");
    await expect(convertButton).toBeDisabled();
    await expect(reason.getByRole("button", { name: "出力先を選択…" })).toBeVisible();

    // リンクで出力先を選ぶと理由の行が消え、押せる
    await reason.getByRole("button", { name: "出力先を選択…" }).click();
    await expect(page.getByText("/output")).toBeVisible();
    await expect(reason).toHaveCount(0);
    await expect(convertButton).toBeEnabled();
  });

  test("フォルダーを変えると選択がクリアされる（spec §3-2）", async ({ page }) => {
    await page.getByRole("option", { name: /photo-0000/ }).click();
    // 前提条件: いま実際に 1 枚選ばれていること。0 枚のままだと
    // 「クリアされた」は自明に成立してしまう
    await expect(page.getByRole("button", { name: "1 枚を変換" })).toBeVisible();

    await page.getByRole("button", { name: "archive", exact: false }).first().click();
    await expect(page.getByRole("button", { name: "0 枚を変換" })).toBeVisible();
  });

  test("quality モードでは出力幅の制限が無効になる", async ({ page }) => {
    await selectSegment(page, "Quality");
    await expect(page.getByRole("checkbox", { name: "出力幅を制限する" })).toBeDisabled();
    await expect(page.getByText("Quality モードは 4:5 に変換しないため")).toBeVisible();
  });

  test("crop と quality でも背景色を選べる", async ({ page }) => {
    // ConvertPanel は右カラムにある。selectSegment は page 全体を探すので、
    // 背景色の radio は右カラムに絞って引く
    const panel = page.locator('[data-region="right"]');
    const note = panel.getByText("透過部分をこの色で塗ります");

    // 前提: pad では背景色が見えている（余白の色）。注記は透過の話なので出ない
    await selectSegment(page, "Pad");
    await expect(panel.getByRole("radio", { name: "白" })).toBeVisible();
    await expect(panel.getByRole("radio", { name: "黒" })).toBeVisible();
    await expect(note).toBeHidden();

    for (const mode of ["Crop", "Quality"]) {
      await selectSegment(page, mode);
      await expect(panel.getByRole("radio", { name: "白" })).toBeVisible();
      await expect(panel.getByRole("radio", { name: "黒" })).toBeVisible();
      await expect(note).toBeVisible();
    }
  });

  test("出力幅は 4 の倍数へ切り捨てられる", async ({ page }) => {
    await selectSegment(page, "Pad");
    // Switch の input は .track に覆われて直接クリックできない（Task 4 Step 2）
    await toggleSwitch(page, "出力幅を制限する");

    const input = page.getByLabel("出力幅の上限");
    await expect(input).toHaveValue("1080");
    await input.fill("1002");
    await input.blur();
    await expect(input).toHaveValue("1000");
    await expect(page.getByText("→ 1000×1250")).toBeVisible();
  });

  test("出力幅を空欄にしても無制限にはならず直前の値へ戻る", async ({ page }) => {
    // 「無制限」を表すのは上の Switch であって空欄ではない。空欄を素通しすると
    // トグルが on のまま max_width が null になり、表示と送る値が食い違う
    await selectSegment(page, "Pad");
    await toggleSwitch(page, "出力幅を制限する");

    const input = page.getByLabel("出力幅の上限");
    // 前提条件: 消す前に値が入っていること
    await expect(input).toHaveValue("1080");

    await input.fill("");
    await input.blur();
    await expect(input).toHaveValue("1080");
    await expect(page.getByRole("checkbox", { name: "出力幅を制限する" })).toBeChecked();
  });

  test("最大サイズは 1〜1024MB に収まり、空欄にしても直前の値へ戻る", async ({ page }) => {
    const input = page.getByLabel("最大サイズ");
    await expect(input).toHaveValue("8");

    await input.fill("2000");
    await input.blur();
    await expect(input).toHaveValue("1024");

    await input.fill("0");
    await input.blur();
    await expect(input).toHaveValue("1");

    // 最大サイズに「無指定」は無い。空欄のまま送ると Rust 側で落ちる
    await input.fill("");
    await input.blur();
    await expect(input).toHaveValue("1");
  });

  /**
   * 段階 5 の完了の目印（Task 10 Step 7）。実機の GUI ウィンドウを操作する手段が
   * このセッションには無いため、スタブ越しに「選択 → 出力先 → 変換 → 結果」の
   * 通しを検査する。**バックエンドへ渡る config が画面の表示どおりであること**まで
   * 見るのが目的で、パネルを組み直したときの写し間違いはここで落ちる。
   */
  test("選択から結果ダイアログまで通り、画面どおりの設定が渡る", async ({ page }) => {
    await selectSegment(page, "Pad");
    await toggleSwitch(page, "出力幅を制限する");
    const maxWidth = page.getByLabel("出力幅の上限");
    await maxWidth.fill("1002");
    await maxWidth.blur();

    await page.getByRole("option", { name: /photo-0000/ }).click();
    await page.getByRole("option", { name: /photo-0001/ }).click();
    await page.getByRole("button", { name: "フォルダーを選択..." }).click();
    await expect(page.getByText("/output")).toBeVisible();

    await page.getByRole("button", { name: "2 枚を変換" }).click();

    const dialog = page.getByRole("dialog", { name: "変換結果" });
    await expect(dialog).toBeVisible();
    await expect(dialog.getByText("成功")).toBeVisible();

    const args = await page.evaluate(() => (window as any).__lastProcessArgs);
    expect(args.files).toEqual(["/photos/0.jpg", "/photos/1.jpg"]);
    expect(args.outputFolder).toBe("/output");
    // 画面は 1000 を表示している。4 の倍数へ落ちた値がそのまま渡ること
    expect(args.config).toMatchObject({
      mode: "pad",
      bg_color: "white",
      quality: 90,
      max_size_mb: 8,
      delete_originals: false,
      max_width: 1000,
    });
    // Exif フレームは off。pad モードでも勝手に付かない
    expect(args.exifFrameConfig).toBeNull();
  });

  test("pad + Exif フレーム on では選択中のプリセットが渡る", async ({ page }) => {
    await selectSegment(page, "Pad");
    await toggleSwitch(page, "Exif フレームを付ける");
    // 前提条件: プリセットの一覧が読めていること。空なら渡る値も null になり、
    // 「渡らない」が配線の誤りと区別できなくなる
    await expect(page.getByLabel("プリセット")).toHaveValue("default");

    await page.getByRole("option", { name: /photo-0000/ }).click();
    await page.getByRole("button", { name: "フォルダーを選択..." }).click();
    await page.getByRole("button", { name: "1 枚を変換" }).click();
    await expect(page.getByRole("dialog", { name: "変換結果" })).toBeVisible();

    const args = await page.evaluate(() => (window as any).__lastProcessArgs);
    expect(args.exifFrameConfig).toMatchObject({ name: "default" });
  });

  test("元ファイル削除は確認ダイアログを挟む", async ({ page }) => {
    await page.getByRole("option", { name: /photo-0000/ }).click();
    await page.getByRole("button", { name: "フォルダーを選択..." }).click();
    await toggleSwitch(page, "元ファイルを削除");
    await page.getByRole("button", { name: "1 枚を変換" }).click();

    const dialog = page.getByRole("alertdialog", { name: "元ファイルを削除します" });
    await expect(dialog).toBeVisible();
    // 破壊的操作なので初期フォーカスはキャンセル側
    await expect(dialog.getByRole("button", { name: "キャンセル" })).toBeFocused();
  });
});

test.describe("変換の後の一覧", () => {
  /**
   * 変換は一覧の中身を変える（元ファイルを消す設定なら減り、出力先が同じ
   * フォルダーなら増える）。結果を閉じたら一覧を読み直し、もう無い写真を
   * 一覧にも選択にも残さない。
   */
  test("結果を閉じると一覧を読み直し、消えた写真を一覧から外す", async ({ page }) => {
    await installTauriStub(page, { imageCount: 12 });
    // 変換した 1 枚目のファイルが、変換の後は一覧に出てこなくなる（元ファイルの削除）
    await page.addInitScript(() => {
      const internals = (window as any).__TAURI_INTERNALS__;
      const original = internals.invoke.bind(internals);
      let deleted: string | null = null;
      internals.invoke = async (cmd: string, args: any) => {
        const value = await original(cmd, args);
        if (cmd === "process_images") deleted = args.files[0];
        if (cmd === "list_images") {
          return (value as { path: string }[]).filter((img) => img.path !== deleted);
        }
        return value;
      };
    });
    await clearStorageOnce(page);
    await page.goto("/");
    await page.getByRole("button", { name: "photos", exact: false }).first().click();

    const grid = page.getByRole("listbox", { name: "写真" });
    await grid.getByRole("option", { name: /photo-0000/ }).click();
    await grid.getByRole("option", { name: /photo-0001/ }).click();
    await page.getByRole("button", { name: "フォルダーを選択..." }).click();
    await page.getByRole("button", { name: "2 枚を変換" }).click();

    const dialog = page.getByRole("dialog", { name: "変換結果" });
    await expect(dialog).toBeVisible();
    // 前提条件: 閉じる前は、消えたはずの写真がまだ一覧にある
    await expect(grid.getByRole("option", { name: /photo-0000/ })).toHaveCount(1);
    // 「閉じる」は見出しの × と下端のボタンの 2 つある。どちらでも同じ
    await dialog.getByRole("button", { name: "閉じる" }).last().click();

    await expect(grid.getByRole("option", { name: /photo-0000/ })).toHaveCount(0);
    // 残っている写真は一覧に残る。変換が済んだので、選択からは外れる
    await expect(grid.getByRole("option", { name: /photo-0001/ })).toHaveCount(1);
    await expect(page.getByRole("button", { name: "0 枚を変換" })).toBeVisible();
  });

  test("失敗と未処理だけが選択に残り、押し直すとその分だけを変換する", async ({ page }) => {
    await installTauriStub(page, { imageCount: 12 });
    // 4 枚のうち 1 枚目だけ成功、2 枚目は失敗、残りは中止で未処理
    await page.addInitScript(() => {
      const internals = (window as any).__TAURI_INTERNALS__;
      const original = internals.invoke.bind(internals);
      let runs = 0;
      internals.invoke = async (cmd: string, args: any) => {
        const value = await original(cmd, args);
        if (cmd !== "process_images" || ++runs > 1) return value;
        return {
          ...value,
          results: value.results.slice(0, 1),
          failures: [{ input_path: args.files[1], error: "broken" }],
        };
      };
    });
    await clearStorageOnce(page);
    await page.goto("/");
    await page.getByRole("button", { name: "photos", exact: false }).first().click();
    const grid = page.getByRole("listbox", { name: "写真" });
    for (const i of [0, 1, 2, 3]) {
      await grid.getByRole("option", { name: `photo-000${i}` }).click();
    }
    await page.getByRole("button", { name: "フォルダーを選択..." }).click();
    await page.getByRole("button", { name: "4 枚を変換" }).click();
    const dialog = page.getByRole("dialog", { name: "変換結果" });
    await dialog.getByRole("button", { name: "閉じる" }).last().click();

    await page.getByRole("button", { name: "3 枚を変換" }).click();
    await expect(dialog).toBeVisible();
    const args = await page.evaluate(() => (window as any).__lastProcessArgs);
    expect(args.files).toEqual(["/photos/1.jpg", "/photos/2.jpg", "/photos/3.jpg"]);
  });

  test("結果に出力先と、消した元の枚数が出て、出力先を開ける", async ({ page }) => {
    await installTauriStub(page, { imageCount: 12 });
    // 2 枚のうち 1 枚は元を残した
    await page.addInitScript(() => {
      const internals = (window as any).__TAURI_INTERNALS__;
      const original = internals.invoke.bind(internals);
      internals.invoke = async (cmd: string, args: any) => {
        const value = await original(cmd, args);
        if (cmd === "process_images") value.results[0].original_deleted = true;
        return value;
      };
    });
    await clearStorageOnce(page);
    await page.goto("/");
    await page.getByRole("button", { name: "photos", exact: false }).first().click();
    const grid = page.getByRole("listbox", { name: "写真" });
    await grid.getByRole("option", { name: /photo-0000/ }).click();
    await grid.getByRole("option", { name: /photo-0001/ }).click();
    await page.getByRole("button", { name: "フォルダーを選択..." }).click();
    await toggleSwitch(page, "元ファイルを削除");
    await page.getByRole("button", { name: "2 枚を変換" }).click();
    await page
      .getByRole("alertdialog")
      .getByRole("button", { name: /削除して変換/ })
      .click();

    const dialog = page.getByRole("dialog", { name: "変換結果" });
    await expect(dialog.getByText("出力先: /output")).toBeVisible();
    await expect(dialog.locator(".summary")).toContainText(/1\s*元を削除/);
    await dialog.getByRole("button", { name: "出力先を開く" }).click();
    const opened = await page.evaluate(() =>
      (window as any).__stubCalls.filter((c: any) => c.cmd === "open_output_folder"),
    );
    // パスは渡さない（Rust 側が直前の変換の出力先を開く）
    expect(opened).toHaveLength(1);
    expect(opened[0].args ?? {}).toEqual({});
  });
});

test("結果で、別名にした写真・対の JPEG・同じ警告をまとめて知らせる", async ({ page }) => {
  await installTauriStub(page, { imageCount: 12, jxlIndexes: [0, 1, 2] });
  await page.addInitScript(() => {
    const internals = (window as any).__TAURI_INTERNALS__;
    const original = internals.invoke.bind(internals);
    internals.invoke = async (cmd: string, args: any) => {
      const value = await original(cmd, args);
      if (cmd !== "process_images") return value;
      const [a, b, c, d] = value.results;
      for (const r of [a, b, c]) r.warnings = ["HDR photo"];
      c.warnings.push("other warning");
      a.paired_jpeg = "jpeg/0.jpg";
      d.renamed = true;
      d.output_path = "/output/3_processed_1.jpg";
      return value;
    };
  });
  await clearStorageOnce(page);
  await page.goto("/");
  await page.getByRole("button", { name: "photos", exact: false }).first().click();
  for (const i of [0, 1, 2, 3]) {
    await page.getByRole("option", { name: `photo-000${i}` }).click();
  }
  await page.getByRole("button", { name: "フォルダーを選択..." }).click();
  await page.getByRole("button", { name: "4 枚を変換" }).click();

  const dialog = page.getByRole("dialog", { name: "変換結果" });
  await expect(dialog.getByText("同じ名前があったので別名にした写真 (1)")).toBeVisible();
  await expect(dialog.getByText("3.jpg → 3_processed_1.jpg")).toBeVisible();
  await expect(dialog.getByText("0.jxl — jpeg/0.jpg")).toBeVisible();
  // 3 枚分の同じ警告は 1 行。開くと名前が出る
  await expect(dialog.getByText("警告 (2)")).toBeVisible();
  await expect(dialog.getByText("HDR photo")).toHaveCount(1);
  await expect(dialog.getByText("2.jxl — other warning")).toBeVisible();
  const names = dialog.getByText("0.jxl、1.jxl、2.jxl");
  await expect(names).toBeHidden();
  await dialog.getByText("3 枚 — HDR photo").click();
  await expect(names).toBeVisible();
});

test("同じ名前で形式の違う写真を選ぶと、変換の前に知らせる", async ({ page }) => {
  await installTauriStub(page, { imageCount: 12, jxlIndexes: [0] });
  await page.addInitScript(() => {
    const internals = (window as any).__TAURI_INTERNALS__;
    const original = internals.invoke.bind(internals);
    internals.invoke = async (cmd: string, args: any) => {
      const value = await original(cmd, args);
      if (cmd !== "list_images") return value;
      return value.map((img: any, i: number) =>
        i === 1 ? { ...img, name: "photo-0000.jpg" } : img,
      );
    };
  });
  await clearStorageOnce(page);
  await page.goto("/");
  await page.getByRole("button", { name: "photos", exact: false }).first().click();
  const notice = page.getByText(/同じ名前で形式の違う写真が 1 組あります/);
  await page.getByRole("option", { name: /photo-0000\.jxl/ }).click();
  await expect(page.getByRole("button", { name: "1 枚を変換" })).toBeVisible();
  await expect(notice).toHaveCount(0);
  await page.getByRole("option", { name: /photo-0000\.jpg/ }).click();
  await expect(notice).toBeVisible();
});

test.describe("変換の設定を覚える", () => {
  const saved = {
    output_folder: "/photos/out",
    options: {
      mode: "pad" as const,
      bg_color: "black" as const,
      quality: 72,
      max_size_mb: 5,
      max_width: 2000,
      exif_frame: true,
      preset: "default",
    },
  };
  const savedCalls = (page: Page) =>
    page.evaluate(() =>
      (window as any).__stubCalls
        .filter((c: any) => c.cmd === "save_convert_options")
        .map((c: any) => c.args),
    );

  test("前回の設定と出力先で始まり、「元ファイルを削除」はオフ", async ({ page }) => {
    await installTauriStub(page, { imageCount: 12, convertSettings: saved });
    await clearStorageOnce(page);
    await page.goto("/");
    await page.getByRole("button", { name: "photos", exact: false }).first().click();

    const panel = page.locator('[data-region="right"]');
    await expect(panel.getByRole("radio", { name: "Pad" })).toBeChecked();
    await expect(panel.getByRole("radio", { name: "黒" })).toBeChecked();
    await expect(panel.getByRole("checkbox", { name: "Exif フレームを付ける" })).toBeChecked();
    await expect(panel.getByRole("checkbox", { name: "元ファイルを削除" })).not.toBeChecked();

    // 出力幅は、空欄にしても、入れ直しても、覚えていた値へ戻る（1080 ではない）
    const width = panel.getByLabel("出力幅の上限");
    await expect(width).toHaveValue("2000");
    await width.fill("");
    await width.blur();
    await expect(width).toHaveValue("2000");
    await toggleSwitch(page, "出力幅を制限する");
    await expect(width).toHaveCount(0);
    await toggleSwitch(page, "出力幅を制限する");
    await expect(width).toHaveValue("2000");

    // 出力先を選び直さなくても変換できる
    await page.getByRole("option", { name: /photo-0000/ }).click();
    await page.getByRole("button", { name: "1 枚を変換" }).click();
    await expect(page.getByRole("dialog", { name: "変換結果" })).toBeVisible();
    const args = await page.evaluate(() => (window as any).__lastProcessArgs);
    expect(args.outputFolder).toBe("/photos/out");
    expect(args.config).toEqual({
      mode: "pad",
      bg_color: "black",
      quality: 72,
      max_size_mb: 5,
      max_width: 2000,
      delete_originals: false,
    });
    // 何も変えていなければ保存しない
    expect(await savedCalls(page)).toEqual([]);
  });

  test("変えた設定を保存する。削除の設定と出力先は渡さない", async ({ page }) => {
    await installTauriStub(page, { imageCount: 12, convertSettings: saved });
    await clearStorageOnce(page);
    await page.goto("/");
    const panel = page.locator('[data-region="right"]');
    await expect(panel.getByRole("radio", { name: "Pad" })).toBeChecked();
    await toggleSwitch(page, "元ファイルを削除");
    await selectSegment(page, "Crop");
    await expect
      .poll(() => savedCalls(page))
      .toEqual([{ options: { ...saved.options, mode: "crop" } }]);
  });

  test("設定の応答を待つ間に変えたものは上書きせず、フレームなしで変換を始めない", async ({
    page,
  }) => {
    await installTauriStub(page, { imageCount: 12, convertSettings: saved });
    await page.addInitScript(() => {
      const internals = (window as any).__TAURI_INTERNALS__;
      const original = internals.invoke.bind(internals);
      const held = new Promise<void>((r) => ((window as any).__releaseSettings = r));
      internals.invoke = async (cmd: string, args: any) => {
        if (cmd === "load_convert_settings") await held;
        return original(cmd, args);
      };
    });
    await clearStorageOnce(page);
    await page.goto("/");
    await page.getByRole("button", { name: "photos", exact: false }).first().click();
    await page.getByRole("option", { name: /photo-0000/ }).click();
    await page.getByRole("button", { name: "フォルダーを選択..." }).click();
    await selectSegment(page, "Pad");
    await toggleSwitch(page, "Exif フレームを付ける");

    // プリセットの一覧はまだ無い
    await page.getByRole("button", { name: "1 枚を変換" }).click();
    await expect(page.getByText(/プリセットを読み込めていないため/)).toBeVisible();
    expect(await page.evaluate(() => (window as any).__lastProcessArgs)).toBeUndefined();

    await page.evaluate(() => (window as any).__releaseSettings());
    await expect(page.getByLabel("プリセット")).toHaveValue("default");
    // 前回は品質 72・出力先 /photos/out
    await expect(page.getByText("/output")).toBeVisible();
    await page.getByRole("button", { name: "1 枚を変換" }).click();
    await expect(page.getByRole("dialog", { name: "変換結果" })).toBeVisible();
    const args = await page.evaluate(() => (window as any).__lastProcessArgs);
    expect(args.outputFolder).toBe("/output");
    expect(args.config.quality).toBe(90);
    expect(args.exifFrameConfig).toMatchObject({ name: "default" });
  });

  test("設定を読めなかったら知らせ、初期値で上書きしない", async ({ page }) => {
    await installTauriStub(page, { imageCount: 12 });
    await page.addInitScript(() => ((window as any).__stubFail = ["load_convert_settings"]));
    await clearStorageOnce(page);
    await page.goto("/");
    await expect(page.getByText(/変換の設定を読み込めませんでした/)).toBeVisible();
    await selectSegment(page, "Pad");
    // 保存するなら 300ms 後に呼ばれる
    await page.waitForTimeout(800);
    expect(await savedCalls(page)).toEqual([]);
  });
});

test.describe("元の写真と出力が混ざらないようにする", () => {
  test("出力先が元のフォルダーと同じなら知らせる", async ({ page }) => {
    await installTauriStub(page, {
      imageCount: 12,
      convertSettings: { ...dto.convertSettingsDefault, output_folder: "/photos" },
    });
    await clearStorageOnce(page);
    await page.goto("/");
    const warning = page.getByText(/元の写真と同じフォルダーです/);
    await expect(page.locator('[data-region="right"]').getByText("/photos")).toBeVisible();
    await expect(warning).toHaveCount(0);
    await page.getByRole("button", { name: "photos", exact: false }).first().click();
    await expect(warning).toBeVisible();
    await page.getByRole("button", { name: "archive", exact: false }).first().click();
    await expect(warning).toHaveCount(0);
  });

  test("まとめて選ぶときは、変換済みの写真を入れない", async ({ page }) => {
    await installTauriStub(page, { imageCount: 12 });
    await page.addInitScript(() => {
      const internals = (window as any).__TAURI_INTERNALS__;
      const original = internals.invoke.bind(internals);
      internals.invoke = async (cmd: string, args: any) => {
        const value = await original(cmd, args);
        if (cmd !== "list_images") return value;
        return value.map((img: any, i: number) =>
          i < 3 ? { ...img, name: `photo-${i}_processed.jpg` } : img,
        );
      };
    });
    await clearStorageOnce(page);
    await page.goto("/");
    await page.getByRole("button", { name: "photos", exact: false }).first().click();

    const button = page.getByRole("button", {
      name: "表示中の 9 枚を選ぶ（変換済み 3 枚を除く）",
    });
    await button.click();
    await expect(page.getByRole("button", { name: "9 枚を変換" })).toBeVisible();
    await expect(button).toHaveCount(0);
    // 1 枚ずつなら選べる
    await page.getByRole("option", { name: /photo-0_processed/ }).click();
    await expect(page.getByRole("button", { name: "10 枚を変換" })).toBeVisible();
  });

  test("ダイアログの中で作った出力先が、開いているツリーに出る", async ({ page }) => {
    await installTauriStub(page, { imageCount: 12 });
    await page.addInitScript(() => {
      const internals = (window as any).__TAURI_INTERNALS__;
      const original = internals.invoke.bind(internals);
      let made = false;
      internals.invoke = async (cmd: string, args: any) => {
        if (cmd === "pick_output_folder") {
          made = true;
          return "/archive/new-out";
        }
        const value = await original(cmd, args);
        if (cmd !== "list_directory" || args.path === "/") return value;
        return made ? [{ name: "new-out", path: `${args.path}/new-out` }] : [];
      };
    });
    await clearStorageOnce(page);
    await page.goto("/");
    const left = page.locator('[data-region="left"]');
    await left.getByRole("button", { name: "archive", exact: false }).first().click();
    await expect(left.getByText("new-out")).toHaveCount(0);
    await page.getByRole("button", { name: "フォルダーを選択..." }).click();
    await expect(left.getByText("new-out")).toHaveCount(1);
  });
});

/**
 * 透明にして重ねた input は、位置の基準になる親が無いとスクロールする枠の外に置かれ、
 * 押したときのフォーカスで画面全体が上へずれる（上のタブが消え、ホイールでは戻せない）。
 * `getByText` の click はスクロールを挟むので、ずれは押す前の値と比べず 0 かどうかで見る
 */
test("パネルの一番下のスイッチを押しても、画面全体がずれない", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 800 });
  await installTauriStub(page, { imageCount: 12 });
  await clearStorageOnce(page);
  await page.goto("/");
  await page.getByRole("button", { name: "photos", exact: false }).first().click();
  await selectSegment(page, "Pad");
  await toggleSwitch(page, "Exif フレームを付ける");

  const panel = page.locator('[data-region="right"]');
  const scroll = panel.locator(".scroll");
  await scroll.evaluate((el) => el.scrollTo(0, el.scrollHeight));
  // 前提条件: 中身がパネルからあふれていて、実際に下まで送った
  expect(await scroll.evaluate((el) => el.scrollTop)).toBeGreaterThan(0);

  const box = (await panel.getByText("元ファイルを削除", { exact: true }).boundingBox())!;
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  const checkbox = panel.getByRole("checkbox", { name: "元ファイルを削除" });
  await expect(checkbox).toBeChecked();
  await expect(checkbox).toBeFocused();

  const shifted = await page.evaluate(() =>
    [...document.querySelectorAll("*")]
      .filter((el) => el.scrollTop !== 0 && !el.matches(".scroll"))
      .map((el) => `${el.tagName}.${el.className}: ${el.scrollTop}`),
  );
  expect(shifted).toEqual([]);
  // 透明な input は、見えている部品の中に収まる
  const input = (await checkbox.boundingBox())!;
  const track = (await panel.locator(".switch", { hasText: "元ファイルを削除" }).boundingBox())!;
  expect(input.y).toBeGreaterThanOrEqual(track.y - 1);
  expect(input.y + input.height).toBeLessThanOrEqual(track.y + track.height + 1);
});
