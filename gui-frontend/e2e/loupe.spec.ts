import { expect, test, type Page } from "@playwright/test";
import { clearStorageOnce, installTauriStub } from "./stub";

/**
 * 1 枚表示（spec §2・§2-1・§2-3・§2-4。Review Focus 1・5）。
 *
 * 1 枚表示はグリッドの場所で切り替わる名前付きの領域（D-16）。キーは本体の中にフォーカスが
 * あるときだけ受ける（window では受けない）ので、キーを送る先を毎回はっきりさせる。
 * 写真の位置は情報バーの `n / N`（絞り込みの外では `絞り込みの外`）で見る。
 */

const loupeOf = (page: Page) => page.getByRole("region", { name: "1 枚表示" });
const gridOf = (page: Page) => page.getByRole("listbox", { name: "写真" });
const modesOf = (page: Page) => page.getByRole("navigation", { name: "モード" });
const panelOf = (page: Page) => page.locator('[data-region="right"]');
const viewToggleOf = (page: Page) => page.getByRole("radiogroup", { name: "表示" });

async function openPhotos(page: Page, imageCount: number) {
  await installTauriStub(page, { imageCount });
  await clearStorageOnce(page);
  await page.goto("/");
  await page.getByRole("button", { name: "photos", exact: false }).first().click();
  await expect(gridOf(page).getByRole("option").first()).toBeVisible();
}

/** `一覧 | 1 枚` を押す。radio は隠してあるので可視ラベルを押す（stub.ts の selectSegment と同じ理由） */
function pressViewToggle(page: Page, label: "一覧" | "1 枚") {
  return viewToggleOf(page).getByText(label, { exact: true }).click();
}

/** 情報で、写真の index 番目を開いて書き込みを許可した状態にする */
async function openInfoOn(page: Page, index: number) {
  await gridOf(page).getByRole("option").nth(index).click();
  await modesOf(page).getByRole("button", { name: "情報" }).click();
  await panelOf(page).getByRole("button", { name: "許可する…" }).click();
  await expect(panelOf(page).getByText("書き込み許可済み")).toBeVisible();
}

/** posinset の写真のタイルが、グリッドのスクロールする箱の可視範囲に入っているか。描かれていなければ false */
function tileInViewport(page: Page, posinset: number) {
  return page.evaluate((pos) => {
    const scroller = document.querySelector(".scroller");
    const tile = document.querySelector(`[role="option"][aria-posinset="${pos}"]`);
    if (!scroller || !tile) return false;
    const s = scroller.getBoundingClientRect();
    const t = tile.getBoundingClientRect();
    return t.bottom > s.top && t.top < s.bottom;
  }, posinset);
}

test.describe("1 枚表示（spec §2）", () => {
  test("enter and double-click open, Esc returns and reveals the photo", async ({ page }) => {
    await openPhotos(page, 3000);
    const grid = gridOf(page);
    const loupe = loupeOf(page);

    // 末尾近くへ。先頭近くでは位置がずれても可視範囲に入ってしまう（spec §7-3）
    await grid.getByRole("option").first().click();
    await page.keyboard.press("End");
    for (let i = 0; i < 5; i++) await page.keyboard.press("ArrowLeft");
    await expect(grid.locator('[aria-posinset="2995"]')).toBeFocused();

    // 戻ってくる写真（2994 枚目）の行が可視範囲の外へ出るまで上へスクロールしておく。
    // 一覧へ戻るときにこの位置が復元されるので、reveal が無ければ写真は見えない
    await page.locator(".scroller").evaluate((el) => (el.scrollTop -= 3000));
    // 前提条件: 2994 枚目はいまの可視範囲の外
    await expect.poll(() => tileInViewport(page, 2994)).toBe(false);

    // フォーカスはグリッドの中（タイルが描画範囲から外れると listbox へ退避する）
    await grid.press("Enter");
    await expect(loupe).toBeVisible();
    await expect(grid).toHaveCount(0);
    await expect(loupe.getByText("2995 / 3000")).toBeVisible();
    // 切り替えたらフォーカスは本体の中
    await page.keyboard.press("ArrowLeft");
    await expect(loupe.getByText("2994 / 3000")).toBeVisible();

    await page.keyboard.press("Escape");
    await expect(loupe).toHaveCount(0);
    await expect(grid.locator('[aria-posinset="2994"]')).toBeInViewport();

    // ダブルクリックでも開く。開くのは押した写真
    await grid.locator('[aria-posinset="2994"]').dblclick();
    await expect(loupe.getByText("2994 / 3000")).toBeVisible();
    await expect(loupe.getByText("photo-2993.jpg")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(grid).toBeVisible();
  });

  test("Enter, Esc, then an arrow moves the grid focus (focus returns to the tile)", async ({
    page,
  }) => {
    await openPhotos(page, 12);
    const grid = gridOf(page);
    const loupe = loupeOf(page);
    await grid.getByRole("option").first().click();
    await page.keyboard.press("Enter");
    await expect(loupe).toBeVisible();
    // 前提条件: フォーカスは 1 枚表示の本体の中（Esc を受ける側）
    expect(await loupe.evaluate((el) => el.contains(document.activeElement))).toBe(true);

    await page.keyboard.press("Escape");
    await expect(loupe).toHaveCount(0);
    // 戻した写真のタイルがフォーカスを持つ（body に落ちていない）
    await expect(grid.locator('[aria-posinset="1"]')).toBeFocused();

    await page.keyboard.press("ArrowRight");
    await expect(grid.locator('[aria-posinset="2"]')).toBeFocused();
  });

  test("zoom first, then exit", async ({ page }) => {
    await openPhotos(page, 12);
    await gridOf(page).getByRole("option").first().dblclick();
    const loupe = loupeOf(page);
    const image = loupe.locator("img.preview-image");
    await expect(image).toBeVisible();

    const box = (await image.boundingBox())!;
    await page.mouse.move(box.x + 40, box.y + 40);
    await page.mouse.down();
    await page.mouse.move(box.x + 240, box.y + 290, { steps: 8 });
    await page.mouse.up();
    // 前提条件: ズームしている
    await expect.poll(() => image.evaluate((el) => el.style.transform)).toContain("scale(");

    await page.keyboard.press("Escape");
    // ズームの解除だけ。1 枚表示のまま
    await expect.poll(() => image.evaluate((el) => el.style.transform)).toBe("");
    await expect(loupe).toBeVisible();

    await page.keyboard.press("Escape");
    await expect(loupe).toHaveCount(0);
    await expect(gridOf(page)).toBeVisible();
  });

  test("arrow keys in info go through the unsaved guard", async ({ page }) => {
    await openPhotos(page, 12);
    await openInfoOn(page, 0);
    await pressViewToggle(page, "1 枚");
    const loupe = loupeOf(page);
    await expect(loupe.getByText("1 / 12")).toBeVisible();

    await page.getByLabel("タイトル").fill("書きかけ");
    await loupe.focus();
    await page.keyboard.press("ArrowRight");

    const guard = page.getByRole("alertdialog", { name: "保存していない変更があります" });
    await expect(guard).toBeVisible();
    await guard.getByRole("button", { name: "キャンセル" }).click();
    // 送られていない。書きかけも残る
    await expect(loupe.getByText("1 / 12")).toBeVisible();
    await expect(page.getByLabel("タイトル")).toHaveValue("書きかけ");

    // 破棄すれば送られる（ガードが「送らない」だけの壊れ方をしていないこと）
    await loupe.focus();
    await page.keyboard.press("ArrowRight");
    await guard.getByRole("button", { name: "破棄して移動" }).click();
    await expect(loupe.getByText("2 / 12")).toBeVisible();
    await expect(panelOf(page).getByText("photo-0001.jpg")).toBeVisible();
  });

  test("Esc closes the guard dialog only", async ({ page }) => {
    await openPhotos(page, 12);
    await openInfoOn(page, 0);
    await pressViewToggle(page, "1 枚");
    const loupe = loupeOf(page);

    await page.getByLabel("タイトル").fill("書きかけ");
    await loupe.focus();
    await page.keyboard.press("ArrowRight");
    const guard = page.getByRole("alertdialog", { name: "保存していない変更があります" });
    // 前提条件: ダイアログが出ている（Esc が届く先がある）
    await expect(guard).toBeVisible();

    await page.keyboard.press("Escape");
    await expect(guard).toHaveCount(0);
    await expect(loupe).toBeVisible();
    await expect(loupe.getByText("1 / 12")).toBeVisible();
  });

  test("info loupe hides the inspector thumbnail", async ({ page }) => {
    await openPhotos(page, 12);
    await openInfoOn(page, 0);
    const thumb = panelOf(page).locator(".thumb");
    // 前提条件: 一覧のときはインスペクターにサムネイルがある
    await expect(thumb).toHaveCount(1);

    await pressViewToggle(page, "1 枚");
    await expect(loupeOf(page)).toBeVisible();
    await expect(panelOf(page).getByText("photo-0000.jpg")).toBeVisible();
    await expect(thumb).toHaveCount(0);
  });
});

test.describe("1 枚表示のキーの範囲（spec §2-3）", () => {
  test("keys outside the loupe body do not move the photo", async ({ page }) => {
    await openPhotos(page, 12);
    await openInfoOn(page, 0);
    await pressViewToggle(page, "1 枚");
    const loupe = loupeOf(page);
    const position = loupe.locator(".position");

    // 前提条件: 本体に送ったキーでは写真が送られる。以降は 2 枚目（前後とも送れる位置）で見る
    await loupe.focus();
    await page.keyboard.press("ArrowRight");
    await expect(position).toHaveText("2 / 12");

    /**
     * 未保存ガードのダイアログ。★を変えた後は下書きが dirty なので、← → が本体へ漏れても
     * 写真は送られず（`2 / 12` のまま）、このダイアログが出るだけになる。位置だけを見ると
     * 漏れを見逃すので、出ていないことも毎回見る
     */
    const guard = page.getByRole("alertdialog");

    /** フォーカスを置いた要素に ← → Space Esc を送り、写真も表示も変わらないことを見る */
    async function pressAllOn(where: string) {
      for (const key of ["ArrowLeft", "ArrowRight", "Space", "Escape"]) {
        await page.keyboard.press(key);
        await expect(loupe, `${where} で ${key}`).toBeVisible();
        await expect(position, `${where} で ${key}`).toHaveText("2 / 12");
        await expect(guard, `${where} で ${key}`).toHaveCount(0);
      }
    }

    // ヘッダーの検索欄
    await page.getByLabel("検索").focus();
    await pressAllOn("検索欄");
    await page.getByLabel("検索").fill("");

    // カラム幅のハンドル
    await page.getByRole("separator", { name: "右パネルの幅" }).focus();
    await pressAllOn("右パネルの幅");

    // インスペクターのボタン（見出しの開閉。Space で押される）
    await panelOf(page).getByRole("button", { name: "撮影情報" }).focus();
    await pressAllOn("インスペクターのボタン");

    // 評価: ← → は★だけを変える
    const rating = page.getByRole("slider", { name: "レーティング" });
    await rating.focus();
    // 前提条件: 2 枚目は★5（スタブの既定パターン）。← で 4 へ下がる
    await expect(rating).toHaveAttribute("aria-valuenow", "5");
    await page.keyboard.press("ArrowLeft");
    await expect(rating).toHaveAttribute("aria-valuenow", "4");
    await expect(position).toHaveText("2 / 12");
    await expect(guard).toHaveCount(0);
    await pressAllOn("評価");

    // インスペクターのテキスト入力
    await page.getByLabel("タイトル").focus();
    await pressAllOn("タイトル");

    // `一覧 | 1 枚` の切り替え: ← → は radio 自身の操作（表示の切り替え）になる。
    // そのぶん写真は動かないことを、1 枚表示へ戻して同じ位置に居ることで見る
    const toggle = viewToggleOf(page).getByRole("radio", { name: "1 枚" });
    await toggle.focus();
    await page.keyboard.press("Space");
    await page.keyboard.press("Escape");
    await expect(loupe).toBeVisible();
    await expect(position).toHaveText("2 / 12");
    await page.keyboard.press("ArrowLeft");
    await expect(loupe).toHaveCount(0);
    await pressViewToggle(page, "1 枚");
    await expect(position).toHaveText("2 / 12");
  });

  test("Space toggles selection only from the loupe body (convert)", async ({ page }) => {
    await openPhotos(page, 12);
    await gridOf(page).getByRole("option").nth(2).dblclick();
    const loupe = loupeOf(page);
    const selectButton = loupe.getByRole("button", { name: /選択/ });
    await expect(selectButton).toHaveText("選択");

    // 前提条件: 本体の Space は選択を切り替える
    await loupe.focus();
    await page.keyboard.press("Space");
    await expect(selectButton).toHaveText("✓ 選択済み");
    await page.keyboard.press("Space");
    await expect(selectButton).toHaveText("選択");

    await page.getByLabel("検索").focus();
    await page.keyboard.press("Space");
    await page.getByRole("separator", { name: "右パネルの幅" }).focus();
    await page.keyboard.press("Space");
    await expect(selectButton).toHaveText("選択");
    await expect(page.getByRole("button", { name: "0 枚を変換" })).toBeVisible();
  });
});

test.describe("1 枚表示に出す写真（spec §2-1）", () => {
  test("rating a filtered-out photo keeps the loupe", async ({ page }) => {
    await openPhotos(page, 12);
    // 未評価はスタブの既定パターンで index 0, 3, 6, 9, 11 の 5 枚
    await page.getByLabel("評価").selectOption("unrated");
    await expect(gridOf(page).getByRole("option")).toHaveCount(5);
    await openInfoOn(page, 0);
    await pressViewToggle(page, "1 枚");
    const loupe = loupeOf(page);
    const position = loupe.locator(".position");
    // 前提条件: 保存前は絞り込みの中に居る
    await expect(position).toHaveText("1 / 5");

    const rating = page.getByRole("slider", { name: "レーティング" });
    await rating.focus();
    await page.keyboard.press("ArrowRight");
    await panelOf(page).getByRole("button", { name: "保存", exact: true }).click();

    await expect(position).toHaveText("絞り込みの外");
    await expect(loupe.getByText("photo-0000.jpg")).toBeVisible();
    // フォーカスは本体へ戻っている（インスペクターに残ると → が★に効く）
    await expect
      .poll(() =>
        page.evaluate(
          () => document.activeElement?.closest('[role="region"][aria-label="1 枚表示"]') !== null,
        ),
      )
      .toBe(true);

    // クリックし直さずに → で次の未評価の写真へ
    await page.keyboard.press("ArrowRight");
    await expect(loupe.getByText("photo-0003.jpg")).toBeVisible();
    await expect(position).toHaveText("1 / 4");
  });

  test("loupe keeps showing a photo filtered out by search", async ({ page }) => {
    await openPhotos(page, 12);
    await gridOf(page).getByRole("option").nth(2).dblclick();
    const loupe = loupeOf(page);
    const position = loupe.locator(".position");
    // 前提条件: 絞り込む前は中に居る
    await expect(position).toHaveText("3 / 12");

    // photo-0010 と photo-0011 だけが残る
    await page.getByLabel("検索").fill("photo-001");
    await expect(position).toHaveText("絞り込みの外");
    await expect(loupe.getByText("photo-0002.jpg")).toBeVisible();

    await loupe.focus();
    await page.keyboard.press("ArrowRight");
    await expect(loupe.getByText("photo-0010.jpg")).toBeVisible();
    await expect(position).toHaveText("1 / 2");
  });

  test("loupe returns to grid when the folder changes", async ({ page }) => {
    await openPhotos(page, 12);
    await gridOf(page).getByRole("option").nth(2).dblclick();
    // 前提条件: 1 枚表示に居る
    await expect(loupeOf(page)).toBeVisible();

    await page.getByRole("button", { name: "archive", exact: false }).first().click();
    await expect(loupeOf(page)).toHaveCount(0);
    await expect(gridOf(page).getByRole("option").first()).toBeVisible();
    await expect(viewToggleOf(page).getByRole("radio", { name: "一覧" })).toBeChecked();
    // 一覧に「戻った」こと。写真が無いから一覧に見えているだけ（1 枚表示のまま）だと、
    // 次に写真を触った瞬間に 1 枚表示が開く
    await gridOf(page).getByRole("option").nth(1).click();
    await expect(gridOf(page)).toBeVisible();
    await expect(loupeOf(page)).toHaveCount(0);
  });

  test("loupe returns to grid when the shown photo disappears on reload", async ({ page }) => {
    await installTauriStub(page, { imageCount: 12 });
    // convert.spec の「結果を閉じると一覧を読み直し…」と同じ仕組み: 変換した 1 枚目が、
    // 変換の後は一覧に出てこなくなる（元ファイルの削除）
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

    await gridOf(page)
      .getByRole("option", { name: /photo-0000/ })
      .click();
    await page.getByRole("button", { name: "フォルダーを選択..." }).click();
    await pressViewToggle(page, "1 枚");
    const loupe = loupeOf(page);
    await page.getByRole("button", { name: "1 枚を変換" }).click();

    const dialog = page.getByRole("dialog", { name: "変換結果" });
    await expect(dialog).toBeVisible();
    // 前提条件: 閉じる前は、消える写真を 1 枚表示に出している
    await expect(loupe.getByText("photo-0000.jpg")).toBeVisible();
    await dialog.getByRole("button", { name: "閉じる" }).last().click();

    await expect(loupe).toHaveCount(0);
    await expect(gridOf(page).getByRole("option", { name: /photo-0001/ })).toBeVisible();
    await expect(gridOf(page).getByRole("option", { name: /photo-0000/ })).toHaveCount(0);
    // 一覧に「戻った」こと（上の「フォルダーを変えると」と同じ理由）
    await gridOf(page)
      .getByRole("option", { name: /photo-0001/ })
      .click();
    await expect(gridOf(page)).toBeVisible();
    await expect(loupe).toHaveCount(0);
  });

  test("loupe stays when the shown photo survives the reload", async ({ page }) => {
    await openPhotos(page, 12);
    await gridOf(page).getByRole("option").nth(2).click();
    await page.getByRole("button", { name: "フォルダーを選択..." }).click();
    await pressViewToggle(page, "1 枚");
    await page.getByRole("button", { name: "1 枚を変換" }).click();
    const dialog = page.getByRole("dialog", { name: "変換結果" });
    await dialog.getByRole("button", { name: "閉じる" }).last().click();

    // 読み直しが終わったこと（呼ばれた list_images が 2 回）を待ってから見る
    await expect
      .poll(() =>
        page.evaluate(
          () =>
            ((window as any).__stubCalls as { cmd: string }[]).filter(
              (c) => c.cmd === "list_images",
            ).length,
        ),
      )
      .toBe(2);
    await expect(loupeOf(page)).toBeVisible();
    await expect(loupeOf(page).locator(".position")).toHaveText("3 / 12");
  });

  test("loupe survives a trip through frame while the folder reloads", async ({ page }) => {
    // 読み直しの応答（2 回目の list_images）を止め、その間にフレームへ移る。フレームでは
    // 出す写真がモードとして無いので、「出す写真が無ければ一覧へ」で判定すると、写真は
    // 残っているのに一覧へ落ちる
    await installTauriStub(page, { imageCount: 12 });
    await page.addInitScript(() => {
      const internals = (window as any).__TAURI_INTERNALS__;
      const original = internals.invoke.bind(internals);
      let lists = 0;
      let release: () => void = () => {};
      const held = new Promise<void>((r) => (release = r));
      (window as any).__releaseRefresh = () => release();
      internals.invoke = async (cmd: string, args: any) => {
        if (cmd === "list_images" && ++lists === 2) await held;
        return original(cmd, args);
      };
    });
    await clearStorageOnce(page);
    await page.goto("/");
    await page.getByRole("button", { name: "photos", exact: false }).first().click();

    await gridOf(page).getByRole("option").nth(2).click();
    await page.getByRole("button", { name: "フォルダーを選択..." }).click();
    await pressViewToggle(page, "1 枚");
    await expect(loupeOf(page).locator(".position")).toHaveText("3 / 12");
    await page.getByRole("button", { name: "1 枚を変換" }).click();
    await page
      .getByRole("dialog", { name: "変換結果" })
      .getByRole("button", { name: "閉じる" })
      .last()
      .click();

    await modesOf(page).getByRole("button", { name: "フレーム" }).click();
    // 前提条件: 読み直しはまだ返っていない（フレームに居る間に返す）
    expect(
      await page.evaluate(
        () =>
          ((window as any).__stubCalls as { cmd: string }[]).filter((c) => c.cmd === "list_images")
            .length,
      ),
    ).toBe(1);
    await page.evaluate(() => (window as any).__releaseRefresh());
    await expect
      .poll(() =>
        page.evaluate(
          () =>
            ((window as any).__stubCalls as { cmd: string }[]).filter(
              (c) => c.cmd === "list_images",
            ).length,
        ),
      )
      .toBe(2);

    await modesOf(page).getByRole("button", { name: "変換" }).click();
    await expect(loupeOf(page)).toBeVisible();
    await expect(loupeOf(page).locator(".position")).toHaveText("3 / 12");
  });

  test("loupe survives a trip through frame", async ({ page }) => {
    await openPhotos(page, 12);
    await gridOf(page).getByRole("option").nth(2).dblclick();
    await expect(loupeOf(page).locator(".position")).toHaveText("3 / 12");

    await modesOf(page).getByRole("button", { name: "フレーム" }).click();
    // 前提条件: フレームでは 1 枚表示は出ていない
    await expect(loupeOf(page)).toHaveCount(0);
    await modesOf(page).getByRole("button", { name: "変換" }).click();

    await expect(loupeOf(page)).toBeVisible();
    await expect(loupeOf(page).locator(".position")).toHaveText("3 / 12");
  });

  test("loupe toggle is disabled without a photo", async ({ page }) => {
    await openPhotos(page, 12);
    const loupeRadio = viewToggleOf(page).getByRole("radio", { name: "1 枚" });
    // 変換で写真を触る前
    await expect(loupeRadio).toBeDisabled();

    // 情報で写真を選ばずに入る
    await modesOf(page).getByRole("button", { name: "情報" }).click();
    await expect(panelOf(page).getByText("グリッドで写真を 1 枚選んでください")).toBeVisible();
    await expect(loupeRadio).toBeDisabled();

    // 前提条件: 写真を選べば押せる（「いつも無効」で通っていないこと）
    await gridOf(page).getByRole("option").first().click();
    await expect(loupeRadio).toBeEnabled();
  });
});
