import { expect, test, type Page } from "@playwright/test";
import { clearStorageOnce, installTauriStub, toggleSwitch, type StubOptions } from "./stub";

/** 2026-12 の全体点検で直した不具合の再発を見る（docs/superpowers/plans/2026-12-23-repo-review-fixes.md） */

const grid = (page: Page) => page.getByRole("listbox", { name: "写真" });
const left = (page: Page) => page.locator('[data-region="left"]');
const right = (page: Page) => page.locator('[data-region="right"]');
const toasts = (page: Page) => page.getByRole("region", { name: "通知" });

function mode(page: Page, name: string) {
  return page
    .getByRole("navigation", { name: "モード" })
    .getByRole("button", { name, exact: true })
    .click();
}

async function openPhotos(page: Page, options: StubOptions = {}) {
  await installTauriStub(page, { imageCount: 12, ...options });
  await clearStorageOnce(page);
  await page.goto("/");
  await page.getByRole("button", { name: "photos", exact: false }).first().click();
  await expect(grid(page).getByRole("option").first()).toBeVisible();
}

/** 以後、並べたコマンドを失敗させる（空なら元に戻す） */
const failCommands = (page: Page, commands: string[]) =>
  page.evaluate((c) => {
    (window as any).__stubFail = c;
  }, commands);

const callCount = (page: Page, cmd: string) =>
  page.evaluate(
    (c) => ((window as any).__stubCalls as { cmd: string }[]).filter((x) => x.cmd === c).length,
    cmd,
  );

async function createPreset(page: Page, name: string) {
  await page.getByRole("button", { name: "新規プリセット" }).click();
  await page.getByRole("button", { name: "新規保存" }).click();
  await expect(left(page).getByRole("button", { name, exact: true })).toBeVisible();
}

test.describe("プリセット", () => {
  test.beforeEach(async ({ page }) => {
    await openPhotos(page);
    await grid(page).getByRole("option").first().click();
    await mode(page, "フレーム");
    await createPreset(page, "preset-1");
    await createPreset(page, "preset-2"); // こちらが編集中になる
  });

  test("編集中でないプリセットの ✎ は、押したプリセットの名前を変える", async ({ page }) => {
    await left(page).getByRole("button", { name: "preset-1 の名前を変更" }).click();
    const rename = page.getByRole("textbox", { name: "プリセット名" });
    await rename.fill("夜景");
    await rename.press("Enter");
    await page.getByRole("button", { name: "名前を変えて保存" }).click();

    await expect(left(page).getByRole("button", { name: "夜景", exact: true })).toBeVisible();
    await expect(left(page).getByRole("button", { name: "preset-2", exact: true })).toBeVisible();
    await expect(left(page).getByRole("button", { name: "preset-1", exact: true })).toHaveCount(0);
  });

  test("未保存の変更があるときの ✎ は、先に確認を出し、捨てたら入力欄を開く", async ({ page }) => {
    await right(page).getByRole("button", { name: "日時" }).click();
    await expect(left(page).getByRole("img", { name: "未保存" })).toBeVisible();
    const rename = page.getByRole("textbox", { name: "プリセット名" });

    await left(page).getByRole("button", { name: "preset-1 の名前を変更" }).click();
    const dialog = page.getByRole("alertdialog");
    await expect(dialog).toBeVisible();
    await expect(rename).toHaveCount(0);
    await dialog.getByRole("button", { name: /破棄/ }).click();
    await expect(dialog).toHaveCount(0);
    await expect(rename).toHaveValue("preset-1");
    await expect(rename).toBeFocused();
  });

  test("削除に失敗したら、編集中の下書きを捨てない", async ({ page }) => {
    await right(page).getByRole("button", { name: "日時" }).click();
    await expect(left(page).getByRole("img", { name: "未保存" })).toBeVisible();
    await failCommands(page, ["delete_preset"]);
    await left(page).getByRole("button", { name: "preset-2 を削除" }).click();
    await page.getByRole("alertdialog").getByRole("button", { name: "削除", exact: true }).click();
    await expect(toasts(page).getByText("プリセットの削除に失敗しました")).toBeVisible();
    await expect(left(page).getByRole("img", { name: "未保存" })).toBeVisible();
  });

  test("削除は確認してから行う", async ({ page }) => {
    const item = left(page).getByRole("button", { name: "preset-1", exact: true });
    const dialog = page.getByRole("alertdialog", { name: "プリセットを削除します" });
    await left(page).getByRole("button", { name: "preset-1 を削除" }).click();
    await expect(dialog.getByText("preset-1")).toBeVisible();
    await dialog.getByRole("button", { name: "キャンセル" }).click();
    await expect(dialog).toHaveCount(0);
    await expect(item).toBeVisible();
    expect(await callCount(page, "delete_preset")).toBe(0);

    await left(page).getByRole("button", { name: "preset-1 を削除" }).click();
    await dialog.getByRole("button", { name: "削除", exact: true }).click();
    await expect(item).toHaveCount(0);
    expect(await callCount(page, "delete_preset")).toBe(1);
  });

  test("改名では元の名前を渡し、名前の衝突で断られたら下書きを保つ", async ({ page }) => {
    await left(page).getByRole("button", { name: "preset-2 の名前を変更" }).click();
    const rename = page.getByRole("textbox", { name: "プリセット名" });
    await rename.fill("preset 2");
    await rename.press("Enter");
    const save = page.getByRole("button", { name: "名前を変えて保存" });
    await failCommands(page, ["save_preset"]);
    await save.click();
    await expect(toasts(page).getByText("プリセットの改名に失敗しました")).toBeVisible();
    await expect(save).toBeEnabled();

    await failCommands(page, []);
    await save.click();
    await expect(left(page).getByRole("button", { name: "preset 2", exact: true })).toBeVisible();
    const replacing = await page.evaluate(() =>
      ((window as any).__stubCalls as { cmd: string; args: any }[])
        .filter((c) => c.cmd === "save_preset")
        .map((c) => c.args.replacing),
    );
    expect(replacing).toEqual([null, null, "preset-2", "preset-2"]);
  });

  test("値を何度変えても、未保存の通知は 1 回だけ送る", async ({ page }) => {
    const before = await callCount(page, "set_unsaved_state");
    for (const item of ["日時", "ISO", "レンズ", "カメラ"]) {
      await right(page).getByRole("button", { name: item, exact: true }).click();
    }
    await expect(left(page).getByRole("img", { name: "未保存" })).toBeVisible();
    expect(await callCount(page, "set_unsaved_state")).toBe(before + 1);
  });

  test("見本を作れなかったら、前の見本を残さない", async ({ page }) => {
    const preview = page.getByRole("img", { name: "Exif フレームのプレビュー" });
    await expect(preview).toBeVisible();
    await failCommands(page, ["render_exif_frame_preview"]);
    await page.getByRole("button", { name: /^3 枚目/ }).click();
    await expect(page.getByText("プレビューを生成できませんでした。")).toBeVisible();
    await expect(preview).toHaveCount(0);
  });
});

test.describe("情報", () => {
  test("値を読めなかった写真には保存できない", async ({ page }) => {
    await openPhotos(page);
    await mode(page, "情報");
    await failCommands(page, ["read_image_metadata"]);
    await grid(page).getByRole("option").first().click();
    await right(page).getByRole("button", { name: "許可する…" }).click();
    await expect(right(page).getByText("メタデータを読めなかったため保存できません")).toBeVisible();
    // 保存できないので、入力もさせない（入力させると、離れるときに破棄するしかなくなる）
    await expect(page.getByLabel("タイトル")).toBeDisabled();
    await expect(right(page).getByRole("button", { name: "保存", exact: true })).toBeDisabled();

    // 読めるようになれば、別の写真を経て開き直すと保存できる
    await failCommands(page, []);
    await grid(page).getByRole("option").nth(1).click();
    await page.getByLabel("タイトル").fill("題");
    await expect(right(page).getByRole("button", { name: "保存", exact: true })).toBeEnabled();
  });

  test("1 枚表示で★を保存しても、写真を読み直さない", async ({ page }) => {
    await openPhotos(page);
    await mode(page, "情報");
    await grid(page).getByRole("option").first().dblclick();
    const photo = page.getByRole("region", { name: "1 枚表示" }).getByRole("img", {
      name: "photo-0000.jpg",
    });
    await expect(photo).toBeVisible();
    await right(page).getByRole("button", { name: "許可する…" }).click();
    const before = await callCount(page, "get_full_image");
    expect(before).toBe(1);

    await page.getByRole("slider", { name: "レーティング" }).press("ArrowRight");
    await right(page).getByRole("button", { name: "保存", exact: true }).click();
    await expect(toasts(page).getByText("保存しました。")).toBeVisible();
    // 読み直しは 80ms 待ってから始まる。それより長く待って、増えていないことを見る
    await page.waitForTimeout(300);
    expect(await callCount(page, "get_full_image")).toBe(before);
    await expect(photo).toBeVisible();
  });
});

test("1 枚表示で読めない写真は、2 枚目以降もその場所に伝える", async ({ page }) => {
  await openPhotos(page);
  await failCommands(page, ["get_full_image"]);
  await grid(page).getByRole("option").first().dblclick();
  const loupe = page.getByRole("region", { name: "1 枚表示" });
  await expect(loupe.getByText("画像を表示できません")).toBeVisible();
  await page.keyboard.press("ArrowRight");
  await expect(loupe.getByText("読み込み中...")).toBeVisible();
  await expect(loupe.getByText("画像を表示できません")).toBeVisible();
});

test("写真に触る前でも、フォーカスのあるタイルを Space で選べる", async ({ page }) => {
  await openPhotos(page);
  const first = grid(page).getByRole("option").first();
  await expect(first).toHaveAttribute("aria-selected", "false");
  await first.focus();
  await page.keyboard.press("Space");
  await expect(first).toHaveAttribute("aria-selected", "true");
});

test("サムネイルの一時的な失敗は、フォルダーを開き直すとやり直す", async ({ page }) => {
  await openPhotos(page);
  // 前提: いまの 12 枚は取れている
  await expect(grid(page).locator("img")).toHaveCount(12);
  // スタブの絵の幅は要求した解像度と同じなので、どの解像度の絵が出ているかを幅で見分ける
  const shownWidth = () =>
    grid(page)
      .locator("img")
      .first()
      .evaluate((img: HTMLImageElement) => img.naturalWidth);
  await expect.poll(shownWidth).toBeGreaterThan(0);
  const before = await shownWidth();
  await failCommands(page, ["get_thumbnail"]);
  // 大きさを変えると別の解像度を取りに行き、全部失敗する
  const slider = page.getByRole("slider", { name: /サイズ|サムネイル/ });
  await slider.press("End");
  await expect(toasts(page).getByText("サムネイルを生成できない画像があります")).toBeVisible();
  // 新しい解像度は取れていないので、前の解像度の絵が残っている
  expect(await shownWidth()).toBe(before);

  await failCommands(page, []);
  await page.getByRole("button", { name: "photos", exact: false }).first().click();
  await expect.poll(shownWidth).toBeGreaterThan(before);
});

test("お気に入りを足しても、開いていたお気に入りの階層は閉じない", async ({ page }) => {
  await openPhotos(page);
  // スタブは最初から /photos をお気に入りに持ち、どのフォルダーも photos と archive を返す
  const favorites = left(page).locator(".favorites");
  await favorites.locator('button[title="/photos"]').first().click();
  const child = favorites.locator('button[title="/archive"]');
  await expect(child).toHaveCount(1);

  await favorites.getByRole("button", { name: "archive をお気に入りに追加" }).click();
  // 開いた階層の中の 1 つと、新しく足したお気に入りの行
  await expect(child).toHaveCount(2);
});

test("出力幅の上限を空欄にすると、パネルを開き直した後でも直前の値へ戻る", async ({ page }) => {
  await openPhotos(page);
  await toggleSwitch(page, "出力幅を制限する");
  const width = page.getByLabel("出力幅の上限");
  await width.fill("2000");
  await width.press("Enter");
  await expect(width).toHaveValue("2000");
  await mode(page, "情報");
  await mode(page, "変換");
  await expect(width).toHaveValue("2000");
  await width.fill("");
  await width.press("Enter");
  await expect(width).toHaveValue("2000");
});

test.describe("振り分け", () => {
  test("実行の後、開いているフォルダーの一覧を読み直す", async ({ page }) => {
    await openPhotos(page);
    await mode(page, "振り分け");
    const before = await callCount(page, "list_images");
    await page.getByRole("button", { name: "振り分けを実行" }).click();
    await expect(page.getByRole("dialog")).toBeVisible();
    await expect.poll(() => callCount(page, "list_images")).toBe(before + 1);
  });

  test("一覧を読み直している間は実行できない", async ({ page }) => {
    await openPhotos(page);
    await mode(page, "振り分け");
    const run = page.getByRole("button", { name: "振り分けを実行" });
    await expect(run).toBeEnabled();
    // 次の一覧の応答を止める。前の一覧は画面に残る
    await page.evaluate(() => {
      const internals = (window as any).__TAURI_INTERNALS__;
      const original = internals.invoke.bind(internals);
      internals.invoke = async (cmd: string, args: any) => {
        if (cmd === "preview_sort")
          await new Promise<void>((resolve) => ((window as any).__releasePlan = resolve));
        return original(cmd, args);
      };
    });
    await page.getByRole("button", { name: "読み直す" }).click();
    await expect(page.getByRole("table", { name: "振り分けの一覧" })).toBeVisible();
    await expect(run).toBeDisabled();
    await page.evaluate(() => (window as any).__releasePlan());
    await expect(run).toBeEnabled();
  });
});

test.describe("フォルダーツリー", () => {
  // スタブは / の下にも、どのフォルダーの下にも photos と archive を返す
  const drives = (page: Page) => left(page).locator(".tree-content");
  const row = (page: Page, path: string) => drives(page).locator(`button[title="${path}"]`);

  test("矢印で、フォルダーを開かずに折りたたみと展開ができる", async ({ page }) => {
    await openPhotos(page);
    const root = row(page, "/").first();
    await expect(root).toHaveAttribute("aria-expanded", "true");
    const opened = await callCount(page, "list_images");

    await root.locator(".twisty").click();
    await expect(root).toHaveAttribute("aria-expanded", "false");
    await expect(row(page, "/archive")).toHaveCount(0);
    await root.locator(".twisty").click();
    await expect(row(page, "/archive")).toHaveCount(1);
    expect(await callCount(page, "list_images")).toBe(opened);

    // キーボードでも同じ
    await root.focus();
    await page.keyboard.press("ArrowLeft");
    await expect(row(page, "/archive")).toHaveCount(0);
    await page.keyboard.press("ArrowRight");
    await expect(row(page, "/archive")).toHaveCount(1);
  });

  test("フレームへ行って戻っても、開閉が保たれる", async ({ page }) => {
    await openPhotos(page);
    await row(page, "/archive").first().locator(".twisty").click();
    await expect(row(page, "/archive")).toHaveCount(2);
    await mode(page, "フレーム");
    await expect(drives(page)).toHaveCount(0);
    await mode(page, "変換");
    await expect(row(page, "/archive")).toHaveCount(2);
  });

  test("開いているフォルダーをもう一度押すと、選択を保ったまま読み直す", async ({ page }) => {
    await openPhotos(page);
    const first = grid(page).getByRole("option").first();
    await first.click();
    await expect(first).toHaveAttribute("aria-selected", "true");
    const before = await callCount(page, "list_images");
    await left(page).locator('button[title="/photos"]').first().click();
    await expect.poll(() => callCount(page, "list_images")).toBe(before + 1);
    await expect(first).toHaveAttribute("aria-selected", "true");
  });
});

test("同じ名前で書き出し直した写真は、読み直すと新しいサムネイルになる", async ({ page }) => {
  await openPhotos(page);
  await expect(grid(page).locator("img")).toHaveCount(12);
  const requests = (path: string) =>
    page.evaluate(
      (p) =>
        ((window as any).__thumbnailRequests as { path: string }[]).filter((r) => r.path === p)
          .length,
      path,
    );
  const paths = await page.evaluate(async () => {
    const internals = (window as any).__TAURI_INTERNALS__;
    const original = internals.invoke.bind(internals);
    const list = await original("list_images", { path: "/photos" });
    // 1 枚目だけ、更新日時が進んだことにする
    internals.invoke = async (cmd: string, args: any) => {
      const result = await original(cmd, args);
      if (cmd !== "list_images") return result;
      return result.map((image: any) =>
        image.path === list[0].path ? { ...image, modified_ms: image.modified_ms + 1000 } : image,
      );
    };
    return [list[0].path, list[1].path] as string[];
  });
  const [changed, same] = [await requests(paths[0]), await requests(paths[1])];
  await left(page).locator('button[title="/photos"]').first().click();
  await expect.poll(() => requests(paths[0])).toBe(changed + 1);
  await expect(grid(page).locator("img")).toHaveCount(12);
  expect(await requests(paths[1])).toBe(same);
});
