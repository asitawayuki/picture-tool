import { expect, test } from "@playwright/test";
import { clearStorageOnce, installTauriStub } from "./stub";
import { expectTopbarNotSquashed } from "./topbar";
import { COLUMN_SPECS, WIDTHS_STORAGE_KEY } from "../src/lib/shell/columns";

/** 既定幅は `COLUMN_SPECS` から取る（数値を写すと、既定を決め直したときに検査だけ古くなる） */
const FOLDER = COLUMN_SPECS.folder.default;

test.describe("アプリシェル", () => {
  test.beforeEach(async ({ page }) => {
    await installTauriStub(page);
    await clearStorageOnce(page);
  });

  test("トップバーのタブでモードが切り替わる", async ({ page }) => {
    await page.goto("/");
    const modes = page.getByRole("navigation", { name: "モード" });
    for (const label of ["変換", "情報", "フレーム", "振り分け"]) {
      await modes.getByRole("button", { name: label }).click();
      await expect(modes.getByRole("button", { name: label })).toHaveAttribute(
        "aria-current",
        "page",
      );
    }
  });

  test("topbar labels are not squashed（1100 と 1440）", async ({ page }) => {
    await page.goto("/");
    for (const width of [1100, 1440]) {
      await page.setViewportSize({ width, height: 800 });
      await expectTopbarNotSquashed(page, `${width}px`);
    }
  });

  test("左カラムはドラッグで幅が変わり、リロード後も保たれる", async ({ page }) => {
    await page.goto("/");
    const handle = page.getByRole("separator", { name: "左カラムの幅" });

    // 前提条件: 既定幅で出ている（columns.ts の COLUMN_SPECS.folder.default）
    await expect(handle).toHaveAttribute("aria-valuenow", String(FOLDER));

    const box = (await handle.boundingBox())!;
    const centerX = box.x + box.width / 2;
    const centerY = box.y + box.height / 2;
    // 前提条件: ハンドルの中心が既定幅の位置にあること（rail は無い）。
    // ここがずれているならハンドルの配置か margin の相殺が間違っている
    expect(Math.round(centerX)).toBe(FOLDER);

    const targetX = centerX + 60;
    await page.mouse.move(centerX, centerY);
    await page.mouse.down();
    await page.mouse.move(targetX, centerY, { steps: 5 });
    await page.mouse.up();

    // 幅は AppShell の drag() が `clientX - rect.left` で出す。
    // カラムの行は左端から始まるので rect.left は 0
    const expected = String(Math.round(targetX));
    await expect(handle).toHaveAttribute("aria-valuenow", expected);

    await page.reload();
    await expect(page.getByRole("separator", { name: "左カラムの幅" })).toHaveAttribute(
      "aria-valuenow",
      expected,
    );
  });

  test("カラム幅はキーボードでも動く（ポインタを持たない利用者の経路）", async ({ page }) => {
    await page.goto("/");
    const handle = page.getByRole("separator", { name: "左カラムの幅" });
    // 前提条件: 既定幅で出ている（columns.ts の COLUMN_SPECS.folder.default）
    await expect(handle).toHaveAttribute("aria-valuenow", String(FOLDER));

    // Tab だけで到達できること。focus() で飛ばすと「タブ順に居る」を検査できない
    let reached = false;
    for (let i = 0; i < 40 && !reached; i++) {
      await page.keyboard.press("Tab");
      reached =
        (await page.evaluate(() => document.activeElement?.getAttribute("aria-label"))) ===
        "左カラムの幅";
    }
    expect(reached).toBe(true);

    // 左右キーで 16px ずつ（AppShell の KEYBOARD_STEP）
    await page.keyboard.press("ArrowRight");
    await expect(handle).toHaveAttribute("aria-valuenow", String(FOLDER + 16));
    await page.keyboard.press("ArrowLeft");
    await page.keyboard.press("ArrowLeft");
    await expect(handle).toHaveAttribute("aria-valuenow", String(FOLDER - 16));
  });

  test("localStorage に壊れた値が入っていても既定幅で起動する", async ({ page }) => {
    await page.addInitScript((key) => {
      localStorage.setItem(key, JSON.stringify({ folder: -99999, convert: "wide" }));
    }, WIDTHS_STORAGE_KEY);
    await page.goto("/");
    await expect(page.getByRole("separator", { name: "左カラムの幅" })).toHaveAttribute(
      "aria-valuenow",
      String(COLUMN_SPECS.folder.min),
    );
    await expect(page.getByRole("separator", { name: "右パネルの幅" })).toHaveAttribute(
      "aria-valuenow",
      String(COLUMN_SPECS.convert.default),
    );
  });

  test("v1 widths are ignored（既定幅を作り直したので旧キーは読まない）", async ({ page }) => {
    const left = () => page.getByRole("separator", { name: "左カラムの幅" });
    // 既定と違い、範囲に入る値（同じ値だと「読まなかった」と「読んだ」が区別できない）
    const seeded = FOLDER + 40;
    expect(seeded).toBeLessThanOrEqual(COLUMN_SPECS.folder.max);
    const seed = JSON.stringify({ folder: seeded });

    // 前提条件: 同じ値を現行のキーに入れれば 300 で出る。これが無いと、
    // v1 を読まないのではなく folder:300 がそもそも反映されない場合も緑になる
    await page.addInitScript(([key, value]) => localStorage.setItem(key, value), [
      WIDTHS_STORAGE_KEY,
      seed,
    ] as const);
    await page.goto("/");
    await expect(left()).toHaveAttribute("aria-valuenow", String(seeded));

    // 本体: v1 のキーにだけ入れると既定幅で出る
    const fresh = await page.context().newPage();
    await installTauriStub(fresh);
    await fresh.addInitScript((value) => {
      localStorage.clear();
      localStorage.setItem("picture-tool.layout.widths.v1", value);
    }, seed);
    await fresh.goto("/");
    await expect(fresh.getByRole("separator", { name: "左カラムの幅" })).toHaveAttribute(
      "aria-valuenow",
      String(FOLDER),
    );
  });

  test("フレームモードだけ左カラムの幅が別に持たれる（spec §3-1）", async ({ page }) => {
    await page.goto("/");
    const modes = page.getByRole("navigation", { name: "モード" });
    const handle = () => page.getByRole("separator", { name: "左カラムの幅" });

    // 前提条件: 2 つの既定が違う（同じなら「別に持たれる」は何も言わない）
    expect(COLUMN_SPECS.presets.default).not.toBe(FOLDER);
    await expect(handle()).toHaveAttribute("aria-valuenow", String(FOLDER));
    await modes.getByRole("button", { name: "フレーム" }).click();
    await expect(handle()).toHaveAttribute("aria-valuenow", String(COLUMN_SPECS.presets.default));
  });

  /**
   * spec §3-1「右パネルの折りたたみ」。幅 0 で畳む実装ではないので、
   * 畳んだときにリサイザーごと消え、開くボタンはパネルの外（トップバー）に、主導線は
   * グリッドヘッダーに残る ── この 3 点が同時に成り立つことが折りたたみの要件。
   */
  test("右パネルを畳んでも開くボタンと主アクションが残る（spec §3-1）", async ({ page }) => {
    await page.goto("/");
    await page.getByRole("button", { name: "photos", exact: false }).first().click();

    // 前提条件: 畳む前は右パネルの中に主ボタンと理由の行がある
    await expect(page.getByRole("button", { name: "0 枚を変換" })).toHaveCount(1);
    const reason = page.getByText("写真を選ぶと変換できます");
    await expect(reason).toHaveCount(1);
    await expect(
      page.locator('[data-region="right"]').getByText("写真を選ぶと変換できます"),
    ).toHaveCount(1);
    await expect(page.getByRole("separator", { name: "右パネルの幅" })).toBeVisible();

    await page.getByRole("button", { name: "右パネルを畳む" }).click();

    // 幅 0 で畳む実装ではないので、リサイザーごと消える
    await expect(page.getByRole("separator", { name: "右パネルの幅" })).toHaveCount(0);
    // 開くボタンはトップバー（パネルの外）にあるので残る
    await expect(
      page.locator('[data-region="topbar"]').getByRole("button", { name: "右パネルを開く" }),
    ).toBeVisible();
    // 主導線もヘッダーへ移る。理由の行も主ボタンの脇に残る（パネルの中ではなく、ヘッダーに）
    await expect(page.getByRole("button", { name: "0 枚を変換" })).toHaveCount(1);
    await expect(reason).toBeVisible();
    await expect(reason).toHaveCount(1);
    await expect(
      page.locator('[data-region="right"]').getByText("写真を選ぶと変換できます"),
    ).toHaveCount(0);

    await page.getByRole("button", { name: "右パネルを開く" }).click();
    await expect(page.getByRole("separator", { name: "右パネルの幅" })).toBeVisible();
  });

  test("frame and sort ignore a saved collapsed state", async ({ page }) => {
    await page.goto("/");
    const topbar = page.locator('[data-region="topbar"]');
    const right = page.locator('[data-region="right"]');

    // 前提条件: 変換では畳んだ結果、右パネルが 0 件になる（畳みが効いている）
    await topbar.getByRole("button", { name: "右パネルを畳む" }).click();
    await expect(right).toHaveCount(0);

    const modes = page.getByRole("navigation", { name: "モード" });
    for (const label of ["フレーム", "振り分け"]) {
      await modes.getByRole("button", { name: label }).click();
      await expect(modes.getByRole("button", { name: label })).toHaveAttribute(
        "aria-current",
        "page",
      );
      await expect(right, `${label}: 右パネルが出る`).toHaveCount(1);
      await expect(topbar.getByRole("button", { name: /^右パネルを(畳む|開く)$/ })).toHaveCount(0);
    }
  });

  test("折りたたみ状態はリロード後も保たれ、幅とは別キーである", async ({ page }) => {
    await page.goto("/");
    await page.getByRole("button", { name: "右パネルを畳む" }).click();
    await page.reload();
    await expect(page.getByRole("button", { name: "右パネルを開く" })).toBeVisible();

    // 幅のキーは壊れていない（開いたら既定幅で戻る）
    await page.getByRole("button", { name: "右パネルを開く" }).click();
    await expect(page.getByRole("separator", { name: "右パネルの幅" })).toHaveAttribute(
      "aria-valuenow",
      String(COLUMN_SPECS.convert.default),
    );
  });

  test("選択枚数と全解除がグリッドヘッダーに出る（spec §5-1）", async ({ page }) => {
    await page.goto("/");
    await page.getByRole("button", { name: "photos", exact: false }).first().click();

    // 前提条件: 選択が 0 のときは出ない
    await expect(page.getByText(/枚選択中/)).toHaveCount(0);

    await page.getByRole("option", { name: /photo-0000/ }).click();
    await page.getByRole("option", { name: /photo-0001/ }).click();
    await expect(page.getByText("2 枚選択中")).toBeVisible();

    await page.getByRole("button", { name: "全解除" }).click();
    await expect(page.getByText(/枚選択中/)).toHaveCount(0);
  });
});
