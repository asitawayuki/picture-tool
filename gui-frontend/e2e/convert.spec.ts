import { expect, test } from "@playwright/test";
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
    await expect(
      page.getByText("Quality モードは 4:5 に変換しないため")
    ).toBeVisible();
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
  test("結果を閉じると一覧を読み直し、消えた写真を選択から外す", async ({ page }) => {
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
    // 残っている写真は一覧にも選択にも残る
    await expect(grid.getByRole("option", { name: /photo-0001/ })).toHaveCount(1);
    await expect(page.getByRole("button", { name: "1 枚を変換" })).toBeVisible();
  });
});
