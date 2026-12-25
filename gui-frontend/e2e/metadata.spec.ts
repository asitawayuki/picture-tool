import { expect, test, type Page } from "@playwright/test";
import { clearStorageOnce, installTauriStub, type StubOptions } from "./stub";

/**
 * spec §5-2（メタデータパネル）と §3-2（editingPath と focusedPath の分離）。
 *
 * `read_image_metadata` / `write_image_metadata` / `grant_metadata_editing`
 * はスタブ（`stub.ts`）が受ける。実データは撮影情報（`get_exif_info`）と同様、
 * スタブが返す形を dto.contract.ts から取っている。
 *
 * ファイル名はグリッドのタイルにも出るので、パネル側の表示を見るときは
 * 右カラム（`[data-region="right"]`）に絞る。絞らないと strict mode で
 * 「2 つ当たった」として落ちる ── **落ちるのは正しく、
 * どちらを見ているのか曖昧なテストにしないための制約**。
 */
test.describe("メタデータモード", () => {
  test.beforeEach(async ({ page }) => {
    await installTauriStub(page, { imageCount: 12 });
    await clearStorageOnce(page);
    await page.goto("/");
    await page.getByRole("button", { name: "photos", exact: false }).first().click();
    await page.getByRole("listbox", { name: "写真" }).getByRole("option").first().click();
    await page
      .getByRole("navigation", { name: "モード" })
      .getByRole("button", { name: "情報" })
      .click();
  });

  test("情報インスペクターは上から ヘッダー部・3 見出し・フッター の順に並ぶ（spec §5-2）", async ({
    page,
  }) => {
    const panel = page.locator('[data-region="right"]');

    // 各要素が存在し、編集部品も見えていること（順序だけ見て中身が無いのを通さない）
    await expect(page.getByLabel("タイトル")).toBeVisible();
    await expect(page.getByLabel("コメント")).toBeVisible();
    await expect(page.getByRole("slider", { name: "レーティング" })).toBeVisible();

    const tops: [string, number][] = [];
    const targets: [string, ReturnType<typeof panel.locator>][] = [
      ["ヘッダー部（ファイル名）", panel.getByText("photo-0000.jpg")],
      ["タイトルとコメント", panel.getByRole("button", { name: "タイトルとコメント" })],
      ["レーティング", panel.getByRole("button", { name: "レーティング" })],
      ["撮影情報", panel.getByRole("button", { name: "撮影情報" })],
      ["フッター（次の写真へ）", panel.getByRole("button", { name: "次の写真へ", exact: true })],
      ["フッター（保存）", panel.getByRole("button", { name: "保存", exact: true })],
    ];
    for (const [name, loc] of targets) {
      await expect(loc, name).toBeVisible();
      tops.push([name, (await loc.boundingBox())!.y]);
    }
    for (let i = 1; i < tops.length; i++) {
      expect(tops[i][1], `${tops[i][0]} は ${tops[i - 1][0]} より下`).toBeGreaterThan(
        tops[i - 1][1],
      );
    }
    // 取り除いたカードが残っていないこと（前提: 上で panel が描画済み）
    await expect(panel.getByText("書き込みの許可")).toHaveCount(0);
    await expect(panel.getByText("編集できない形式")).toHaveCount(0);
  });

  test("写真が未選択のときは空の案内だけで、フッターは出ない", async ({ page }) => {
    await installTauriStub(page, { imageCount: 4 });
    await page.goto("/");
    await page
      .getByRole("navigation", { name: "モード" })
      .getByRole("button", { name: "情報" })
      .click();
    const panel = page.locator('[data-region="right"]');
    await expect(panel.getByText("グリッドで写真を 1 枚選んでください")).toBeVisible();
    await expect(panel.getByRole("button", { name: "保存", exact: true })).toHaveCount(0);
    await expect(panel.getByRole("button", { name: "次の写真へ" })).toHaveCount(0);
  });

  test("grant link sits in the footer at 1440×800", async ({ page }) => {
    const panel = page.locator('[data-region="right"]');
    const reason = panel.getByText("このフォルダーへの書き込みが未許可です");
    const link = panel.getByRole("button", { name: "許可する…" });
    await expect(reason).toBeInViewport();
    await expect(link).toBeInViewport();
    // 前提: まだ許可済みの印は無い
    await expect(panel.getByText("書き込み許可済み")).toHaveCount(0);

    await link.click();
    await expect(panel.getByText("書き込み許可済み")).toBeVisible();
    await expect(reason).toHaveCount(0);
    await expect(link).toHaveCount(0);
  });

  test("saving label replaces the pressed button", async ({ page }) => {
    await installTauriStub(page, { imageCount: 4, holdWrite: true });
    await page.goto("/");
    await page.getByRole("button", { name: "photos", exact: false }).first().click();
    await page.getByRole("listbox", { name: "写真" }).getByRole("option").first().click();
    await page
      .getByRole("navigation", { name: "モード" })
      .getByRole("button", { name: "情報" })
      .click();
    const panel = page.locator('[data-region="right"]');
    await panel.getByRole("button", { name: "許可する…" }).click();
    await page.getByLabel("タイトル").fill("港");

    const next = panel.getByRole("button", { name: "保存して次の写真へ" });
    await next.click();
    await expect(panel.getByRole("button", { name: "保存しています…" })).toHaveCount(1);
    // 押したのは主ボタン。そのボタンだけが替わり、「保存」は元の文言のまま
    await expect(next).toHaveCount(0);
    await expect(panel.getByRole("button", { name: "保存", exact: true })).toBeDisabled();
    // 後から確認できるよう、保存中の瞬間の文言を取る
    expect(await panel.getByRole("button").allInnerTexts()).toContain("保存しています…");

    await page.evaluate(() => (window as any).__releaseHeld());
    await expect(panel.getByRole("button", { name: "保存しています…" })).toHaveCount(0);
    await expect(panel.getByText("photo-0001.jpg")).toBeVisible();
  });

  test("collapsed header save follows the same reason", async ({ page }) => {
    const panel = page.locator('[data-region="right"]');
    // 前提: 畳む前の右パネルでも同じ理由が出ている
    await expect(panel.getByText("このフォルダーへの書き込みが未許可です")).toBeVisible();

    await page.getByRole("button", { name: "右パネルを畳む" }).click();
    await expect(panel).toHaveCount(0);
    await expect(page.getByText("このフォルダーへの書き込みが未許可です")).toHaveCount(1);
    await expect(page.getByRole("button", { name: "保存", exact: true })).toBeDisabled();

    await page.getByRole("button", { name: "許可する…" }).click();
    await expect(page.getByText("このフォルダーへの書き込みが未許可です")).toHaveCount(0);
    // 許可しただけでは変更が無いので、まだ押せない（理由の行も出さない）
    await expect(page.getByRole("button", { name: "保存", exact: true })).toBeDisabled();

    // 右パネルを開き直して編集してから、また畳む
    await page.getByRole("button", { name: "右パネルを開く" }).click();
    await page.getByLabel("タイトル").fill("夕暮れの港");
    await page.getByRole("button", { name: "右パネルを畳む" }).click();
    await expect(page.getByRole("button", { name: "保存", exact: true })).toBeEnabled();
  });

  test("non-JPEG shows its reason", async ({ page }) => {
    await installTauriStub(page, { imageCount: 4, pngIndexes: [1] });
    await page.goto("/");
    await page.getByRole("button", { name: "photos", exact: false }).first().click();
    const grid = page.getByRole("listbox", { name: "写真" });
    await grid.getByRole("option").first().click();
    await page
      .getByRole("navigation", { name: "モード" })
      .getByRole("button", { name: "情報" })
      .click();
    const panel = page.locator('[data-region="right"]');
    // 前提: JPEG のときはこの理由は出ない
    await expect(panel.getByText("この形式には書き込めません（JPEG・JPEG XL のみ）")).toHaveCount(
      0,
    );

    await grid.getByRole("option").nth(1).click();
    await expect(panel.getByText("photo-0001.png")).toBeVisible();
    await expect(panel.getByText("この形式には書き込めません（JPEG・JPEG XL のみ）")).toBeVisible();
    await expect(panel.getByRole("button", { name: "保存", exact: true })).toBeDisabled();
  });

  test("JPEG XL も編集して保存できる", async ({ page }) => {
    await installTauriStub(page, { imageCount: 4, jxlIndexes: [1] });
    await page.goto("/");
    await page.getByRole("button", { name: "photos", exact: false }).first().click();
    const grid = page.getByRole("listbox", { name: "写真" });
    await grid.getByRole("option").first().click();
    await page
      .getByRole("navigation", { name: "モード" })
      .getByRole("button", { name: "情報" })
      .click();
    const panel = page.locator('[data-region="right"]');

    await grid.getByRole("option").nth(1).click();
    // 前提条件: パネルは JPEG XL の写真に替わっている
    await expect(panel.getByText("photo-0001.jxl")).toBeVisible();
    await expect(panel.getByText("この形式には書き込めません（JPEG・JPEG XL のみ）")).toHaveCount(
      0,
    );

    await panel.getByRole("button", { name: "許可する…" }).click();
    await panel.getByLabel("タイトル").fill("夕暮れの港");
    // 前提条件: 保存前は未保存表示が出ている
    await expect(panel.getByText("未保存の変更があります")).toBeVisible();

    const save = panel.getByRole("button", { name: "保存", exact: true });
    await expect(save).toBeEnabled();
    await save.click();
    await expect(panel.getByText("未保存の変更があります")).toBeHidden();
    // 書き込みの送り先は、選んだ JPEG XL
    const requests = await page.evaluate(() => (window as any).__writeMetadataRequests);
    expect(requests.at(-1)).toEqual({ path: "/photos/1.jxl" });
  });

  test("承認前は保存できない（spec §衝突2）", async ({ page }) => {
    await page.getByLabel("タイトル").fill("夕暮れの港");
    // 前提条件: 未保存の変更はある（＝「変更が無いから disabled」ではない）
    await expect(
      page.locator('[data-region="right"]').getByText("未保存の変更があります"),
    ).toBeVisible();
    await expect(page.getByRole("button", { name: "保存", exact: true })).toBeDisabled();
  });

  test("承認すると保存でき、値がファイルに残る", async ({ page }) => {
    await page.locator('[data-region="right"]').getByRole("button", { name: "許可する…" }).click();
    await expect(page.locator('[data-region="right"]').getByText("書き込み許可済み")).toBeVisible();

    const panel = page.locator('[data-region="right"]');
    await page.getByLabel("タイトル").fill("夕暮れの港");
    // 前提条件: 保存前は未保存表示が出ている（fill が効いていることの確認。
    // これが無いと「fill が効かず最初から hidden」でも green になる）
    await expect(panel.getByText("未保存の変更があります")).toBeVisible();

    await page.getByRole("button", { name: "保存", exact: true }).click();
    await expect(panel.getByText("未保存の変更があります")).toBeHidden();

    // 別の写真へ移って戻ると、保存した値が読み直される
    await page.getByRole("listbox", { name: "写真" }).getByRole("option").nth(1).click();
    await expect(page.getByLabel("タイトル")).toHaveValue("");
    await page.getByRole("listbox", { name: "写真" }).getByRole("option").nth(0).click();
    await expect(page.getByLabel("タイトル")).toHaveValue("夕暮れの港");
  });

  test("拒否すると承認済みの表示にならず、保存もできないまま（spec §衝突2）", async ({ page }) => {
    // beforeEach とは別条件なのでこのテスト内で貼り直す
    await installTauriStub(page, { imageCount: 4, denyGrant: true });
    await page.goto("/");
    await page.getByRole("button", { name: "photos", exact: false }).first().click();
    await page.getByRole("listbox", { name: "写真" }).getByRole("option").first().click();
    await page
      .getByRole("navigation", { name: "モード" })
      .getByRole("button", { name: "情報" })
      .click();

    await page.locator('[data-region="right"]').getByRole("button", { name: "許可する…" }).click();

    // grants.request() が拒否を承認と取り違えると、この通知だけが出なくなる
    // （表示状態自体は roots が変わらない限り崩れないので、通知を見ないと
    // 「戻り値を確かめずに承認したことにしている」退行を検出できない）
    await expect(page.getByText("書き込みは許可されませんでした。")).toBeVisible();

    // 拒否されても承認済みの表示にはならず、許可ボタンも消えない
    await expect(page.locator('[data-region="right"]').getByText("書き込み許可済み")).toBeHidden();
    await expect(
      page.locator('[data-region="right"]').getByRole("button", { name: "許可する…" }),
    ).toBeVisible();

    // 前提条件: 未保存の変更はある
    await page.getByLabel("タイトル").fill("夕暮れの港");
    await expect(
      page.locator('[data-region="right"]').getByText("未保存の変更があります"),
    ).toBeVisible();
    await expect(page.getByRole("button", { name: "保存", exact: true })).toBeDisabled();
  });

  test("保存で正規化された値が saved に採られる（送った値ではなく戻り値を使う）", async ({
    page,
  }) => {
    await page.locator('[data-region="right"]').getByRole("button", { name: "許可する…" }).click();

    const panel = page.locator('[data-region="right"]');
    // 前後に空白を付けて保存する。スタブは保存時に trim して返す（core の正規化を模す）
    await page.getByLabel("タイトル").fill("  夕暮れの港  ");
    await page.getByRole("button", { name: "保存", exact: true }).click();

    // 戻り値（trim 済み）が saved に採られていれば、表示は空白の落ちた値になり、
    // かつ values も saved と揃うので未保存表示は出ない。
    // 送った値をそのまま saved にする退行だと、表示は空白付きのまま変わらない
    await expect(page.getByLabel("タイトル")).toHaveValue("夕暮れの港");
    await expect(panel.getByText("未保存の変更があります")).toBeHidden();
  });

  test("食い違い警告が編集欄の脇に出る（spec §食い違いは警告として返す）", async ({ page }) => {
    // beforeEach とは別条件なのでこのテスト内で貼り直す
    await installTauriStub(page, {
      imageCount: 4,
      metadataWarnings: ["コメントに、他のアプリが書いた別の値があります"],
    });
    await page.goto("/");
    await page.getByRole("button", { name: "photos", exact: false }).first().click();
    await page.getByRole("listbox", { name: "写真" }).getByRole("option").first().click();
    await page
      .getByRole("navigation", { name: "モード" })
      .getByRole("button", { name: "情報" })
      .click();

    await expect(
      page.locator('[data-region="right"]').getByText("他のアプリが書いた別の値", { exact: false }),
    ).toBeVisible();
  });

  test("節を畳んでいても、保存できない理由が見える（spec §読み取り）", async ({ page }) => {
    const reason =
      "この JPEG XL は JPEG から可逆変換したもので、メタデータを書き込むと元の JPEG に戻せなくなるため保存できません";
    await installTauriStub(page, { imageCount: 4, jxlIndexes: [1], unwritable: { 1: reason } });
    await page.goto("/");
    await page.getByRole("button", { name: "photos", exact: false }).first().click();
    const grid = page.getByRole("listbox", { name: "写真" });
    await grid.getByRole("option").first().click();
    await page
      .getByRole("navigation", { name: "モード" })
      .getByRole("button", { name: "情報" })
      .click();
    const panel = page.locator('[data-region="right"]');
    const toggle = panel.getByRole("button", { name: "タイトルとコメント" });
    await toggle.click();

    await grid.getByRole("option").nth(1).click();
    // 前提条件: パネルは JPEG XL の写真に替わり、節は畳まれていて中の入力欄が見えない
    await expect(panel.getByText("photo-0001.jxl")).toBeVisible();
    await expect(toggle).toHaveAttribute("aria-expanded", "false");
    await expect(panel.getByLabel("タイトル")).toBeHidden();

    await expect(panel.getByText(reason)).toBeVisible();
    // 許可しても保存できないので、許可は求めない
    await expect(panel.getByRole("button", { name: "許可する…" })).toHaveCount(0);
  });

  test("「保存して次の写真へ」は編集対象を 1 つ進める", async ({ page }) => {
    await page.locator('[data-region="right"]').getByRole("button", { name: "許可する…" }).click();
    await page.getByLabel("タイトル").fill("一枚目");
    await page.getByRole("button", { name: "保存して次の写真へ" }).click();
    await expect(page.locator('[data-region="right"]').getByText("photo-0001.jpg")).toBeVisible();
  });

  test.describe("連続して付けていく作業", () => {
    test("送った先でも、直前に触っていた欄にフォーカスがある", async ({ page }) => {
      const panel = page.locator('[data-region="right"]');
      await panel.getByRole("button", { name: "許可する…" }).click();
      const next = panel.getByRole("button", { name: "保存して次の写真へ" });

      await page.getByLabel("コメント").fill("一枚目");
      await next.click();
      await expect(panel.getByText("photo-0001.jpg")).toBeVisible();
      await expect(page.getByLabel("コメント")).toBeFocused();

      // ★はマウスで押してもフォーカスを受けないが、触った欄として覚える
      await page.getByRole("slider", { name: "レーティング" }).getByText("★").nth(1).click();
      await next.click();
      await expect(panel.getByText("photo-0002.jpg")).toBeVisible();
      await expect(page.getByRole("slider", { name: "レーティング" })).toBeFocused();
    });

    test("直す所が無い写真は、書き込まずに次へ送れる（未許可でも）", async ({ page }) => {
      const panel = page.locator('[data-region="right"]');
      // 前提条件: 許可していない
      await expect(panel.getByRole("button", { name: "許可する…" })).toBeVisible();

      await panel.getByRole("button", { name: "次の写真へ", exact: true }).click();
      await expect(panel.getByText("photo-0001.jpg")).toBeVisible();
      await expect(page.getByLabel("タイトル")).toBeFocused();
      expect(await page.evaluate(() => (window as any).__writeMetadataRequests ?? [])).toEqual([]);

      // 変更を付けると保存を伴うボタンに戻り、未許可なので押せない
      await page.getByLabel("タイトル").fill("港");
      await expect(panel.getByRole("button", { name: "保存して次の写真へ" })).toBeDisabled();
    });
  });

  test.describe("ほかのアプリが書き換えた写真", () => {
    const editOutside = (page: Page) =>
      page.evaluate(() =>
        (window as any).__editOutside("/photos/0.jpg", { rating: 5, comment: "LrC の注" }),
      );

    test("開いたまま題だけ直して保存しても、後から付いた★とコメントは残る", async ({ page }) => {
      await page
        .locator('[data-region="right"]')
        .getByRole("button", { name: "許可する…" })
        .click();
      const rating = page.getByRole("slider", { name: "レーティング" });
      await expect(rating).toHaveAttribute("aria-valuenow", "0"); // 前提条件
      await editOutside(page);

      await page.getByLabel("タイトル").fill("港");
      await page.getByRole("button", { name: "保存", exact: true }).click();

      await expect(rating).toHaveAttribute("aria-valuenow", "5");
      await expect(page.getByLabel("コメント")).toHaveValue("LrC の注");
      await expect(page.getByLabel("タイトル")).toHaveValue("港");
    });

    test("フォルダーを押し直すとパネルも新しい値になる。入力中なら入力を残す", async ({ page }) => {
      const folder = page.getByRole("button", { name: "photos", exact: false }).first();
      await editOutside(page);
      await folder.click();
      await expect(page.getByLabel("コメント")).toHaveValue("LrC の注");

      await page.getByLabel("コメント").fill("書きかけ");
      await page.evaluate(() =>
        (window as any).__editOutside("/photos/0.jpg", { rating: 2, comment: "別の注" }),
      );
      await folder.click();
      // 一覧の読み直しが終わったこと（★2 になる）を待ってから、入力が残っているのを見る
      const tile = page.getByRole("listbox", { name: "写真" }).getByRole("option").first();
      await expect(tile.getByText("★★", { exact: true })).toBeVisible();
      await expect(page.getByLabel("コメント")).toHaveValue("書きかけ");
    });
  });

  /** beforeEach とは別の条件で貼り直し、先頭の写真を情報モードで開く */
  async function openFirst(page: Page, options: StubOptions) {
    await installTauriStub(page, { imageCount: 4, ...options });
    await page.goto("/");
    await page.getByRole("button", { name: "photos", exact: false }).first().click();
    await page.getByRole("listbox", { name: "写真" }).getByRole("option").first().click();
    await page
      .getByRole("navigation", { name: "モード" })
      .getByRole("button", { name: "情報" })
      .click();
    return page.locator('[data-region="right"]');
  }

  test("保存できない写真は欄も無効で、次へは送れる", async ({ page }) => {
    const panel = await openFirst(page, { unwritable: { 0: "壊れているため保存できません" } });
    await expect(panel.getByText("壊れているため保存できません")).toBeVisible();
    await expect(page.getByLabel("タイトル")).toBeDisabled();
    await expect(page.getByLabel("コメント")).toBeDisabled();
    await expect(page.getByRole("slider", { name: "レーティング" })).toHaveAttribute(
      "aria-disabled",
      "true",
    );
    await expect(panel.getByRole("button", { name: "保存", exact: true })).toBeDisabled();

    await panel.getByRole("button", { name: "次の写真へ", exact: true }).click();
    await expect(panel.getByText("photo-0001.jpg")).toBeVisible();
    await expect(page.getByLabel("タイトル")).toBeEnabled();
  });

  test("「保存すると揃います」の写真は、変更が無くても保存できて警告が消える", async ({ page }) => {
    const warning = "他のアプリが書いた別の値があります。保存すると揃います";
    const panel = await openFirst(page, { metadataWarnings: [warning] });
    await panel.getByRole("button", { name: "許可する…" }).click();
    await expect(panel.getByText(warning)).toBeVisible();
    const save = panel.getByRole("button", { name: "保存", exact: true });
    await save.click();
    await expect(panel.getByText(warning)).toHaveCount(0);
    await expect(save).toBeDisabled();
  });

  test("保存の知らせは、留まればパネルに、次へ送れば写真の名前付きの通知に出る", async ({
    page,
  }) => {
    const notice = "IPTC に別の値が残っています";
    const panel = await openFirst(page, { saveNotices: [notice] });
    const toasts = page.getByRole("region", { name: "通知" });
    await panel.getByRole("button", { name: "許可する…" }).click();
    await page.getByLabel("タイトル").fill("a");
    await panel.getByRole("button", { name: "保存", exact: true }).click();
    await expect(panel.getByText(notice)).toBeVisible();
    await expect(toasts.getByText(notice)).toHaveCount(0);
    // 食い違いではないので、保存ボタンは出し続けない
    await expect(panel.getByRole("button", { name: "保存", exact: true })).toBeDisabled();

    await page.getByLabel("タイトル").fill("b");
    await panel.getByRole("button", { name: "保存して次の写真へ" }).click();
    await expect(toasts.getByText(`photo-0000.jpg: ${notice}`)).toBeVisible();
    await expect(panel.getByText(notice)).toHaveCount(0);
  });

  test("タイトル・コメント・★は編集でき、未保存として見える（spec §5-2）", async ({ page }) => {
    const panel = page.locator('[data-region="right"]');
    // 前提条件: 触る前は未保存表示が無いこと。最初から出ていたら
    // 「編集すると出る」は自明に成立する
    await expect(panel.getByText("未保存の変更があります")).toBeHidden();

    await page.getByLabel("タイトル").fill("夕暮れの港");
    await expect(panel.getByText("未保存の変更があります")).toBeVisible();

    await page.getByLabel("コメント").fill("順光。もう少し寄れた");
    await expect(page.getByLabel("コメント")).toHaveValue("順光。もう少し寄れた");

    // ★はキーボードで動かす。個々の星は aria-hidden の装飾で、
    // 支援技術に見えているのは親の role="slider" だけ（Rating.svelte）
    const rating = page.getByRole("slider", { name: "レーティング" });
    await expect(rating).toHaveAttribute("aria-valuenow", "0");
    await rating.focus();
    await rating.press("ArrowRight");
    await rating.press("ArrowRight");
    await expect(rating).toHaveAttribute("aria-valuenow", "2");

    // まだ承認していないので、編集できても保存ボタンは disabled のまま
    await expect(page.getByRole("button", { name: "保存", exact: true })).toBeDisabled();
  });

  test("撮影情報は実データ（get_exif_info）が出る", async ({ page }) => {
    const panel = page.locator('[data-region="right"]');
    // 前提: 見出しはあり、既定では閉じている（開く前は実データが出ていない）
    const heading = panel.getByRole("button", { name: "撮影情報" });
    await expect(heading).toHaveAttribute("aria-expanded", "false");
    await expect(panel.getByText("ILCE-7M4", { exact: false })).toHaveCount(0);
    await heading.click();
    await expect(panel.getByText("ILCE-7M4", { exact: false })).toBeVisible();
    await expect(panel.getByText("FE 35mm F1.4 GM")).toBeVisible();
  });

  test("メタデータモードのグリッドは単一フォーカス（spec §3-2）", async ({ page }) => {
    const grid = page.getByRole("listbox", { name: "写真" });
    await expect(grid).toHaveAttribute("aria-multiselectable", "false");

    await grid.getByRole("option").nth(2).click();
    await expect(grid.getByRole("option").nth(2)).toHaveAttribute("aria-selected", "true");
    await expect(grid.getByRole("option").nth(0)).toHaveAttribute("aria-selected", "false");
    await expect(page.locator('[data-region="right"]').getByText("photo-0002.jpg")).toBeVisible();
  });

  /**
   * spec §2-1: 情報へ入ったら、最後に触った写真に合わせる（1 枚表示のままタブを移ったとき、
   * 見ていた写真が入れ替わって見えないように）。かつての「変換モードのクリックは editingPath を
   * 動かさない」（情報へ戻ると前に情報で開いた写真のまま）とは逆の期待値なので、置き換えた
   */
  test("entering info follows the last touched photo", async ({ page }) => {
    const modes = page.getByRole("navigation", { name: "モード" });
    const grid = page.getByRole("listbox", { name: "写真" });
    const panel = page.locator('[data-region="right"]');

    // 変換で A（0 枚目）は beforeEach で触ってある。情報で B（3 枚目）を開く
    await grid.getByRole("option").nth(3).click();
    // 前提条件: 情報で B を開いた直後は B が出ている
    await expect(panel.getByText("photo-0003.jpg")).toBeVisible();

    await modes.getByRole("button", { name: "変換" }).click();
    await grid.getByRole("option").nth(6).click();
    await modes.getByRole("button", { name: "情報" }).click();

    await expect(panel.getByText("photo-0006.jpg")).toBeVisible();
    await expect(panel.getByText("photo-0003.jpg")).toHaveCount(0);
  });

  test("送り続けても編集対象がグリッドの外へ出ない", async ({ page }) => {
    await installTauriStub(page, { imageCount: 120 });
    await page.goto("/");
    await page.getByRole("button", { name: "photos", exact: false }).first().click();
    await page.getByRole("listbox", { name: "写真" }).getByRole("option").first().click();
    await page
      .getByRole("navigation", { name: "モード" })
      .getByRole("button", { name: "情報" })
      .click();
    await page.locator('[data-region="right"]').getByRole("button", { name: "許可する…" }).click();

    for (let i = 0; i < 30; i++) {
      // 「保存して次の写真へ」は isDirty を要求する（spec の disabled 判定どおり）。
      // 変更が無いままでは 1 回目以降ずっと disabled のままになるので、毎回 1 文字
      // 変える。この検査の主眼は canSave の判定ではなくスクロール追従なので、
      // dirty を保つのが目的で内容そのものに意味は無い
      await page.getByLabel("タイトル").fill(`t${i}`);
      await page.getByRole("button", { name: "保存して次の写真へ" }).click();
    }
    // 選択中のタイルが描画されていて、画面内に見えていること
    const selected = page
      .getByRole("listbox", { name: "写真" })
      .getByRole("option")
      .and(page.locator('[aria-selected="true"]'));
    await expect(selected).toHaveCount(1);
    await expect(selected).toBeInViewport();
  });

  test("未保存のまま別の写真へ移ろうとすると止められる（刷新 spec §3-4）", async ({ page }) => {
    await page.getByLabel("タイトル").fill("書きかけ");
    await page.getByRole("listbox", { name: "写真" }).getByRole("option").nth(1).click();

    await expect(
      page.getByRole("alertdialog", { name: "保存していない変更があります" }),
    ).toBeVisible();
    // 前提条件: まだ移動していない
    await expect(page.locator('[data-region="right"]').getByText("photo-0000.jpg")).toBeVisible();

    await page.getByRole("button", { name: "破棄して移動" }).click();
    await expect(page.locator('[data-region="right"]').getByText("photo-0001.jpg")).toBeVisible();
    await expect(page.getByLabel("タイトル")).toHaveValue("");
  });

  test("キャンセルすると編集内容が残る", async ({ page }) => {
    await page.getByLabel("タイトル").fill("書きかけ");
    await page.getByRole("listbox", { name: "写真" }).getByRole("option").nth(1).click();
    await page.getByRole("button", { name: "キャンセル" }).click();

    await expect(page.getByLabel("タイトル")).toHaveValue("書きかけ");
    await expect(page.locator('[data-region="right"]').getByText("photo-0000.jpg")).toBeVisible();
  });

  test("トップバーのタブで別モードへ移るときもガードが出る", async ({ page }) => {
    await page.getByLabel("タイトル").fill("書きかけ");
    await page
      .getByRole("navigation", { name: "モード" })
      .getByRole("button", { name: "変換" })
      .click();
    await expect(
      page.getByRole("alertdialog", { name: "保存していない変更があります" }),
    ).toBeVisible();
  });

  /**
   * Task 15 裁定 T2: `FolderTree` はハイライトを自分の `$state` ではなく
   * `currentFolder` prop から導く。先に自分の state を動かしていた頃は、
   * ガードでキャンセルしてもツリーのハイライトだけ新しいフォルダーへ移っていた
   * （グリッドと `currentFolder` は元のまま ── ブリーフが `focusedPath` について
   * 警告した失敗モードと同型）。
   */
  test("未保存でフォルダーを変えようとしてキャンセルすると、ツリーのハイライトは元のフォルダーのまま（Task 15 裁定 T2）", async ({
    page,
  }) => {
    const photosRow = page
      .locator(".tree-row")
      .filter({ has: page.getByRole("button", { name: "photos", exact: false }) })
      .first();
    const archiveRow = page
      .locator(".tree-row")
      .filter({ has: page.getByRole("button", { name: "archive", exact: false }) })
      .first();
    // 前提条件: 最初は beforeEach で選んだ photos がハイライトされている
    await expect(photosRow).toHaveClass(/selected/);
    await expect(archiveRow).not.toHaveClass(/selected/);

    await page.getByLabel("タイトル").fill("書きかけ");
    await page.getByRole("button", { name: "archive", exact: false }).first().click();
    await expect(
      page.getByRole("alertdialog", { name: "保存していない変更があります" }),
    ).toBeVisible();

    await page.getByRole("button", { name: "キャンセル" }).click();

    // ハイライトは archive へ移っていない（currentFolder はキャンセルで動いていない）
    await expect(photosRow).toHaveClass(/selected/);
    await expect(archiveRow).not.toHaveClass(/selected/);
  });

  /**
   * 「破棄して移動」でダイアログが解決したら、そのまま変換モードへ入り、
   * ダイアログも閉じたままである（`resumeLeave` が `pendingLeave` を確実に消している）。
   *
   * かつては続けて変換モードのグリッドをクリックし「ダイアログが出ない」まで見ていたが、
   * discard 直後は isDirty が偽になっており、以降 metadata モードへ戻らない限り
   * 再び真にはなり得ない（メタデータの編集 UI は metadata モードにしか無い）ため、
   * その後半 2 行は「変換モードのクリックもガードに通す」欠陥を入れても落ちないことを
   * 欠陥注入 (B) で確認し、削除した。変換モードのクリックが editingPath に触れるかどうかは、
   * 情報へ戻ると `focusedPath` に合わせ直す（spec §2-1）ので外から見える不変条件ではない
   * （情報の外では下書きが dirty にならず、触れても実害は無い）。
   */
  test("破棄して移動すると変換モードへ入り、ダイアログは閉じたまま", async ({ page }) => {
    await page.getByLabel("タイトル").fill("書きかけ");
    const modes = page.getByRole("navigation", { name: "モード" });
    await modes.getByRole("button", { name: "変換" }).click();
    await page.getByRole("button", { name: "破棄して移動" }).click(); // ここは出てよい

    // 変換モードに入った（タイトル欄はもう無い）。discard で isDirty が偽になった直後なので、
    // ここから先で変換モードのグリッドをクリックしても isDirty は再び真になり得ない
    // （メタデータの編集 UI は metadata モードにしか無い）。つまりこの時点で「クリックしても
    // ダイアログが出ない」を検査しても、isDirty が真になる余地が無いぶん、
    // editingPath を変換モードで動かす欠陥を入れても素通りしてしまい検査にならない
    // （欠陥注入 (B) で実測済み。上の doc コメント）。
    await expect(page.getByLabel("タイトル")).toHaveCount(0);
    await expect(page.getByRole("alertdialog")).toBeHidden();
  });

  /**
   * 裁定 R1: `metadataDraft.save()` は「実際に書き込めたか」を `Promise<boolean>` で返す。
   * 早期 return（`path === null` / 保存中 / 保存中に写真が変わった）を「保存できた」と
   * 取り違えると、`handleSaveAndLeave` の `if (await handleSaveMetadata()) resumeLeave();`
   * が黙って離脱してしまう。その手前で先に踏める症状として、保存できていないのに
   * 成功トーストが出る ── これを見る。
   *
   * 「保存して移動」を同じ JS タスク内で 2 回連打すると、1 回目は
   * `metadataDraft` の `saving` フラグをまだセットしていない状態で走り、
   * 2 回目は 1 回目がセットした `saving === true` を必ず踏む
   * （同期処理なので描画やスタブの応答速度に依存しない）。よって書き込みが
   * 実際に起きるのは 1 回だけ、というのは実装の正誤に関わらず成り立つ前提。
   * その上で「成功トーストが 1 回しか出ない」を見ることで、2 回目の早期 return が
   * 「保存できた」に化けていないかを検査する。
   */
  test("裁定R1: 保存して移動を連打しても成功トーストは書き込めた分しか出ない", async ({ page }) => {
    await page.locator('[data-region="right"]').getByRole("button", { name: "許可する…" }).click();
    await page.getByLabel("タイトル").fill("書きかけ");
    await page.getByRole("listbox", { name: "写真" }).getByRole("option").nth(1).click();

    const saveAndLeave = page.getByRole("button", { name: "保存して移動" });
    // 前提条件: 連打する対象のボタンが実在し、クリックできる状態にある
    await expect(saveAndLeave).toBeVisible();

    // Playwright の click() を 2 回連続で await すると、1 回目の描画・状態更新を
    // 待ってしまい「同じタスク内での連打」を再現できない。同期的に 2 回発火させる。
    // Svelte の disabled 反映は次の描画まで遅れるので、2 回目もこの時点では
    // まだ有効な DOM 要素にクリックが通る
    await saveAndLeave.evaluate((el: HTMLElement) => {
      el.click();
      el.click();
    });

    // 前提条件: 実際の書き込みは狙いどおり 1 回しか起きていない
    // （そうでなければ、そもそも「早期 return を成功と取り違える」状況を
    // 作れていない ── これを見ずにトースト回数だけ見ると、再現に失敗しているのか
    // 実装が直っているのかを区別できない）
    await expect
      .poll(() => page.evaluate(() => (window as any).__writeMetadataRequests?.length ?? 0))
      .toBe(1);

    // 本題: 書き込めたのは 1 回なのに、成功トーストが 2 回出ていないか
    // （早期 return を「保存できた」と取り違えていないか）
    await expect(page.getByText("保存しました。")).toHaveCount(1);
  });

  test("未保存の有無が Rust へ伝わる（刷新 spec §3-4）", async ({ page }) => {
    const lastUnsaved = () =>
      page.evaluate(() => {
        const calls = (window as any).__stubCalls as { cmd: string; args: any }[];
        const hits = calls.filter((c) => c.cmd === "set_unsaved_state");
        return hits.length === 0 ? null : hits[hits.length - 1].args.unsaved;
      });

    // 前提条件: 触る前は false（＝「常に true」ではない）
    await expect.poll(lastUnsaved).toBe(false);

    await page.getByLabel("タイトル").fill("書きかけ");
    await expect.poll(lastUnsaved).toBe(true);

    await page.locator('[data-region="right"]').getByRole("button", { name: "許可する…" }).click();
    await page.getByRole("button", { name: "保存", exact: true }).click();
    await expect.poll(lastUnsaved).toBe(false);
  });

  test("未保存の通知は有無が変わったときだけ送る（1 文字ごとに IPC しない）", async ({ page }) => {
    const unsavedCalls = () =>
      page.evaluate(() => {
        const calls = (window as any).__stubCalls as { cmd: string; args: any }[];
        return calls.filter((c) => c.cmd === "set_unsaved_state").map((c) => c.args.unsaved);
      });
    const lastUnsaved = async () => {
      const values = await unsavedCalls();
      return values[values.length - 1];
    };
    // 前提条件: 写真を開いた直後の通知（false）が済んでいる
    await expect.poll(lastUnsaved).toBe(false);
    const before = (await unsavedCalls()).length;

    // fill は 1 回の input で済んでしまうので、1 文字ずつ打つ
    await page.getByLabel("タイトル").pressSequentially("abcdefghij");
    await expect(page.getByLabel("タイトル")).toHaveValue("abcdefghij");

    // 前提条件: 未保存になったことは伝わっている
    await expect.poll(lastUnsaved).toBe(true);
    expect((await unsavedCalls()).slice(before)).toEqual([true]);
  });

  test("写真を選ぶと撮影情報を 1 回だけ取りに行く", async ({ page }) => {
    const exifCalls = (path: string) =>
      page.evaluate(
        (p) =>
          ((window as any).__stubCalls as { cmd: string; args: any }[]).filter(
            (c) => c.cmd === "get_exif_info" && c.args.path === p,
          ).length,
        path,
      );
    const panelThumbnail = (path: string) =>
      page.evaluate(
        (p) =>
          (
            ((window as any).__thumbnailRequests ?? []) as { path: string; maxDimension: number }[]
          ).some((r) => r.path === p && r.maxDimension === 160),
        path,
      );
    const path = "/photos/5.jpg"; // スタブは photo-0005.jpg を /photos/5.jpg として返す
    // 前提条件: まだ一度も開いていない写真（パネルのサムネイルも撮影情報も未取得）
    expect(await exifCalls(path)).toBe(0);
    expect(await panelThumbnail(path)).toBe(false);

    await page
      .getByRole("listbox", { name: "写真" })
      .getByRole("option", { name: /photo-0005/ })
      .click();
    await expect(page.locator('[data-region="right"]').getByText("photo-0005.jpg")).toBeVisible();

    // 前提条件: パネルのサムネイルを取りに行き、それが表示された。
    // 届いたことで撮影情報の取得まで再実行されるなら、この時点で 2 回目が記録されている
    await expect.poll(() => panelThumbnail(path)).toBe(true);
    await expect(page.locator('[data-region="right"] img.thumb')).toBeVisible();
    expect(await exifCalls(path)).toBe(1);
  });

  test("保存した★がグリッドのタイルにも出る（刷新 spec §4-3）", async ({ page }) => {
    const tile = page.getByRole("listbox", { name: "写真" }).getByRole("option").first();
    // 前提条件: この写真はスタブの既定パターンで未評価（＝★が出ていない）。
    // ★は list_images が返すので、付いていれば開いた瞬間から出ている
    await expect(tile.getByText("★", { exact: false })).toBeHidden();

    await page.locator('[data-region="right"]').getByRole("button", { name: "許可する…" }).click();
    const rating = page.getByRole("slider", { name: "レーティング" });
    await rating.focus();
    await rating.press("ArrowRight");
    await rating.press("ArrowRight");
    await rating.press("ArrowRight");
    await page.getByRole("button", { name: "保存", exact: true }).click();

    await expect(tile.getByText("★★★")).toBeVisible();
  });

  test("未保存の写真にタイル上の印が出る", async ({ page }) => {
    const tile = page.getByRole("listbox", { name: "写真" }).getByRole("option").first();
    await expect(tile.getByTitle("未保存の変更があります")).toBeHidden(); // 前提条件
    await page.getByLabel("タイトル").fill("書きかけ");
    await expect(tile.getByTitle("未保存の変更があります")).toBeVisible();
  });

  test("フォルダーを開いた瞬間に★がタイルに出る（保存もモード切替も経由しない）", async ({
    page,
  }) => {
    // beforeEach とは別条件（index 0 に★を仕込む）なのでこのテスト内で貼り直す。
    // ★は `list_images` が返すので、情報モードへ入る必要も保存する必要も無い ──
    // 絞り込み spec §1 の「裁定 X1 の反転」。可視範囲起点の $effect は消えており、
    // この検査はその経路が戻ってこないことの歯止めでもある
    await installTauriStub(page, { imageCount: 12, seedRatings: { 0: 3 } });
    await page.goto("/");

    const tile = page.getByRole("listbox", { name: "写真" }).getByRole("option").first();
    // 前提条件: フォルダーを開く前はタイルそのものが無い
    // （「最初から出ていた」で緑にならないようにする）
    await expect(tile).toHaveCount(0);

    await page.getByRole("button", { name: "photos", exact: false }).first().click();

    // 変換モードのまま。モードは一度も切り替えていない
    await expect(tile.getByText("★★★")).toBeVisible();
  });
});
