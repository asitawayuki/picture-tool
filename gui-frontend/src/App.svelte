<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import AppShell from "./lib/shell/AppShell.svelte";
  import { createLayout } from "./lib/shell/layout.svelte";
  import { createTheme } from "./lib/shell/theme.svelte";
  import type { AppMode } from "./lib/shell/modes";
  import FolderTree from "./lib/browser/FolderTree.svelte";
  import { createFolderTree } from "./lib/browser/folderTreeState.svelte";
  import PhotoGrid from "./lib/browser/PhotoGrid.svelte";
  import GridHeader from "./lib/browser/GridHeader.svelte";
  import CenterEmpty from "./lib/browser/CenterEmpty.svelte";
  import Loupe from "./lib/browser/Loupe.svelte";
  import { loupePosition, neighborPath } from "./lib/browser/loupeNav";
  import {
    convertBlocker,
    frameBlocker as frameBlockerOf,
    metadataBlocker as metadataBlockerOf,
    sortBlocker as sortBlockerOf,
    type Blocker,
    type BlockerAction,
  } from "./lib/panels/blockers";
  import ConvertPanel from "./lib/panels/ConvertPanel.svelte";
  import MetadataPanel from "./lib/panels/MetadataPanel.svelte";
  import PresetList from "./lib/panels/PresetList.svelte";
  import FramePreview from "./lib/panels/FramePreview.svelte";
  import FramePanel from "./lib/panels/FramePanel.svelte";
  import Button from "./lib/ui/Button.svelte";
  import ProgressOverlay from "./lib/ProgressOverlay.svelte";
  import DeleteOriginalsDialog from "./lib/DeleteOriginalsDialog.svelte";
  import DeletePresetDialog from "./lib/DeletePresetDialog.svelte";
  import UnsavedChangesDialog from "./lib/UnsavedChangesDialog.svelte";
  import ResultDialog from "./lib/ResultDialog.svelte";
  import SortList from "./lib/sort/SortList.svelte";
  import SortPanel from "./lib/sort/SortPanel.svelte";
  import SortResultDialog from "./lib/sort/SortResultDialog.svelte";
  import { countByFolder } from "./lib/sort/sortLabels";
  import { createSortRun } from "./lib/sort/sortRun.svelte";
  import Toast from "./lib/Toast.svelte";
  import { toast, describeError } from "./lib/toasts.svelte";
  import { listImages, setUnsavedState } from "./lib/api";
  import { createThumbnailQueue } from "./lib/browser/thumbnailQueue.svelte";
  import GridFilterBar from "./lib/browser/GridFilterBar.svelte";
  import {
    DEFAULT_RATING_PRESET,
    DEFAULT_SORT,
    arrangeImages,
    hiddenSelectedCount,
    ratingFilterOf,
    sortImages,
    type GridSort,
    type RatingPresetId,
  } from "./lib/browser/gridFilter";
  import { createPresetStore } from "./lib/panels/presets.svelte";
  import { createConvertRun } from "./lib/panels/convertRun.svelte";
  import { createFrameDraft } from "./lib/panels/frameDraft.svelte";
  import { createMetadataDraft } from "./lib/panels/metadataDraft.svelte";
  import { createGrantStore } from "./lib/panels/grants.svelte";
  import { isEditableImage } from "./lib/panels/metadataValues";
  import { parentFolder, sameFolder } from "./lib/panels/grants";
  import { isOutputName } from "./lib/browser/outputName";
  import { sameNameCount } from "./lib/browser/sameName";
  import type { ImageEntry } from "./lib/types";

  // --- 状態 ---
  // App が持つのは「モード」「フォルダー」「選択」「フォーカス」の 4 状態と
  // パネルの差し替えだけ（spec §3-5）。それ以外は下のストアとパネルが持つ。
  let mode = $state<AppMode>("convert");

  // 全モードで共有。モードの切替では破棄しない
  let currentFolder = $state("");
  let images = $state<ImageEntry[]>([]);
  /**
   * `loadFolder` の応答待ち。これが無いと、開いた直後の 0 枚（応答前）を
   * 「このフォルダーには写真がありません」と誤って出す（spec §4-2）
   */
  let loadingFolder = $state(false);

  // 最後にクリックした 1 枚。フレームの見本写真の出所（spec §3-2）
  let focusedPath = $state<string | null>(null);
  /**
   * フレームの見本の写真（spec §5-3）。`focusedPath` と分けてある ── ストリップで動かしても
   * 情報のグリッドの太枠（`focusedPath` で決まる）が編集中の写真とずれない。
   * 書くのはハンドラーの中だけ（`applyModeChange`・`loadFolder`・`refreshFolder`・ストリップの選択。D-11）
   */
  let samplePath = $state<string | null>(null);

  // メタデータの編集対象。未保存ガードはこれの変更にだけ掛かる。
  let editingPath = $state<string | null>(null);

  // 未保存のまま離れようとしたときに保留する操作。
  // 3 経路（写真の切替 / モードの移動 / フォルダーの変更）をここへ集める
  let pendingLeave = $state<(() => void) | null>(null);
  /** フレームの下書きが未保存のまま離れようとしたときに保留している操作（別のプリセット・＋）。
   *  モードの移動では保留しない（下書きはモードを跨いで保たれる） */
  let pendingFrameLeave = $state<(() => void) | null>(null);

  /** 削除の確認を出しているプリセット */
  let deletingPreset = $state<string | null>(null);

  // 変換モード専用の選択。常に今のフォルダーの写真だけを持つ（変換の対象が画面外へ広がらない）
  const selectedPaths = new SvelteSet<string>();
  /** 離れたフォルダーの選択。戻ったら復元する。アプリを閉じるまで。画面には出さない */
  // eslint-disable-next-line svelte/prefer-svelte-reactivity
  const leftSelections = new Map<string, string[]>();
  /** 開いたフォルダーで復元する選択。一覧が届いたら使い、null に戻す */
  let selectionToRestore: string[] | null = null;

  /**
   * グリッドの絞り込みと並び順。**フォルダーを変えても保つ** ── 「★を付けた
   * 写真を探して回る」ような使い方では、フォルダーごとに打ち直すことになる。
   * 選択は絞り込みで変えない（絞り込みは表示の話）。隠れた選択の枚数は
   * ヘッダーに出す
   */
  let searchQuery = $state("");
  let gridSort = $state<GridSort>({ ...DEFAULT_SORT });
  /** ★の絞り込み。7 択の id を持つ（対応表は `gridFilter.ts`） */
  let ratingPreset = $state<RatingPresetId>(DEFAULT_RATING_PRESET);
  let ratingFilter = $derived(ratingFilterOf(ratingPreset));

  /**
   * グリッドのスクロール位置。**App が持つ**（spec §3-2）。
   * フレームモードでは PhotoGrid が unmount されるので、
   * グリッド内部の state に置くと戻ったときに先頭へ飛ぶ。
   */
  let gridScrollTop = $state(0);
  /** サムネイルの目標幅。スライダーはヘッダー、使うのは PhotoGrid（既定 200px。spec §7-2） */
  let tileWidth = $state(200);
  /**
   * 一覧 ⇄ 1 枚（spec §2）。変換と情報で共有し、永続化しない。
   * **`grid` に戻すのはハンドラーの中だけ**（`loadFolder`・`refreshFolder`・`applyModeChange`。D-11）。
   * `$effect` で `images` を見て書き戻すと、フラッシュの順序に依存する（下の「絞り込み設定は
   * effect の中から書かない」と同じ理由）
   */
  let viewMode = $state<"grid" | "loupe">("grid");
  /** 直近の読み込みが失敗した。次の読み込みの開始で下ろす（0 枚と言い違えない） */
  let loadFailed = $state(false);
  /** 1 枚表示から一覧へ戻ったときに可視範囲へ入れる写真。PhotoGrid が幅を測れてから一度だけ使う（spec §2-4） */
  let pendingReveal = $state<string | null>(null);
  /** `revealPath` を呼ぶための PhotoGrid インスタンス（Step 6b） */
  let grid = $state<ReturnType<typeof PhotoGrid> | undefined>();
  /** 保存の後にフォーカスを本体へ戻すための 1 枚表示のインスタンス（spec §2-1） */
  let loupe = $state<ReturnType<typeof Loupe> | undefined>();

  const layout = createLayout();
  const theme = createTheme();
  const thumbnails = createThumbnailQueue();
  const tree = createFolderTree();
  const presets = createPresetStore();
  const convert = createConvertRun(presets);
  const sort = createSortRun();
  // 下書きは一覧を読み書きするのでプリセットストアを渡す
  const frame = createFrameDraft(presets);
  const metadata = createMetadataDraft();
  const grants = createGrantStore();

  // --- 派生状態 ---
  /**
   * 画面に出す一覧。**順序を決めるのはここ 1 箇所だけ。**
   * 下の `nextImagePath`・★の要求・`PhotoGrid` は同じ配列を index で参照する。
   * 2 箇所で順序を決めると index がずれ、そのまま「別の写真を処理する」になる
   */
  let visibleImages = $derived(arrangeImages(images, searchQuery, ratingFilter, gridSort));
  /**
   * 変換対象。**絞り込みでは減らさない** ── 選択は表示と独立しているので、
   * 隠れている分も含めて変換する（その枚数はヘッダーに出す）。
   * 並び順だけは画面に合わせる。進捗に出るファイル名の順が画面と食い違わない
   */
  let selectedImages = $derived(
    sortImages(
      images.filter((img) => selectedPaths.has(img.path)),
      gridSort,
    ),
  );
  /** まとめて選ぶ写真。前に変換した出力は入れない（もう一度変換すると、帯が 2 本付くなどする） */
  let selectableImages = $derived(visibleImages.filter((img) => !isOutputName(img.name)));
  let hiddenSelected = $derived(hiddenSelectedCount(visibleImages, selectedPaths));
  let editingImage = $derived(
    editingPath === null ? null : (images.find((img) => img.path === editingPath) ?? null),
  );
  /**
   * 1 枚表示に出す写真（spec §2-1）。変換は `focusedPath`、情報は `editingPath`。
   * 絞り込みから外れても出し続ける（「未評価だけ」で★を付けて保存すると、その写真自身が外れる）
   */
  let loupePath = $derived(
    mode === "convert" ? focusedPath : mode === "metadata" ? editingPath : null,
  );
  let loupeImage = $derived(
    loupePath === null ? null : (images.find((img) => img.path === loupePath) ?? null),
  );
  let showLoupe = $derived(viewMode === "loupe" && loupeImage !== null);
  let loupePrev = $derived(
    loupePath === null ? null : neighborPath(images, visibleImages, gridSort, loupePath, -1),
  );
  let loupeNext = $derived(
    loupePath === null ? null : neighborPath(images, visibleImages, gridSort, loupePath, 1),
  );
  // 選択（App）と変換の設定（convert）にまたがるのでここで導く
  let convertBlock = $derived(
    convertBlocker({
      processing: convert.processing,
      sorting: sort.running,
      selectedCount: selectedImages.length,
      outputFolder: convert.outputFolder,
    }),
  );
  let canProcess = $derived(convertBlock === null);
  // 変換の実行中かどうかは App が渡す（sort は変換側を知らない。D-3）
  let sortBlock = $derived(
    sortBlockerOf({
      registered: sort.registered,
      missing: sort.missing,
      running: sort.running,
      converting: convert.processing,
      loading: sort.loading,
      plan: sort.plan,
    }),
  );

  let editingFolder = $derived(editingPath === null ? "" : parentFolder(editingPath));
  let canWriteEditing = $derived(editingPath !== null && grants.allows(editingPath));
  let editingIsEditable = $derived(editingImage !== null && isEditableImage(editingImage.name));
  // 情報の主ボタンの可否と理由は 1 つの式から導く（D-3）。写真が無いときは
  // 理由を出さず、無効にだけする（パネルは空の状態を出し、ヘッダーは行を出さない）
  let metadataBlock = $derived<Blocker | null>(
    editingImage === null
      ? { message: null, action: null }
      : metadataBlockerOf({
          editable: editingIsEditable,
          canWrite: canWriteEditing,
          loading: metadata.loading,
          loaded: metadata.loaded,
          unwritable: metadata.unwritable,
          saving: metadata.saving,
          dirty: metadata.isDirty,
          mismatched: metadata.warnings.length > 0,
        }),
  );
  // フレームの「保存」の可否と理由も 1 つの式から導く（D-3）。変更が無ければ無効
  let frameBlock = $derived<Blocker | null>(
    frame.draft === null
      ? { message: null, action: null }
      : frameBlockerOf({
          saving: frame.saving,
          nameEmpty: frame.draft.name.trim() === "",
          conflict: frame.nameConflict,
          dirty: frame.isDirty,
        }),
  );
  // ヘッダーの `保存` が自分で押されたときだけ文言を替える
  let headerSavePressed = $state(false);
  // 「次へ」は**画面に出ている並び**を辿る。絞り込みの外へ飛ぶと、送った先が
  // グリッドに無い（選択枠も付かない）状態になる。編集中の写真が絞り込みで
  // 隠れている場合（「未評価だけ」で★を保存した直後など）は、並び順で後ろの写真へ進む
  let nextImagePath = $derived(
    editingPath === null ? null : neighborPath(images, visibleImages, gridSort, editingPath, 1),
  );

  // 編集対象が変わったら読み込む
  $effect(() => {
    // 編集できない形式では読みに行かない。read_image_metadata は readable_editable_image で
    // PNG / WebP / AVIF を弾くので、無条件に呼ぶと情報モードで PNG をクリックするたびに
    // エラートーストが出る（グリッドは PNG / WebP / AVIF も並べる）
    const target = editingPath !== null && editingIsEditable ? editingPath : null;
    // `untrack` で囲む ── `load` はストアの $state を書くので、
    // 囲まないと自分の書き込みで再実行されうる
    untrack(() => {
      metadata.load(target).catch((e) => {
        toast.error(`メタデータを読めませんでした: ${describeError(e)}`);
      });
    });
  });

  // 未保存の有無が変わるたびに Rust へ伝える。Tauri の外（vite dev）では
  // invoke が必ず reject するので、そこだけ握りつぶす。本番で失敗すると
  // Rust 側の unsaved が false のまま取り残され、終了時に未保存のまま
  // 黙って閉じてしまう（このガードが防ぎたいことそのもの）ので、
  // 本番では最低限コンソールに痕跡を残す（利用者に見せるほどではないので toast は出さない）
  $effect(() => {
    const dirty = metadata.isDirty || frame.isDirty;
    untrack(() => {
      void setUnsavedState(dirty).catch((e) => {
        if (import.meta.env.DEV) return;
        console.error("未保存状態の通知に失敗", e);
      });
    });
  });

  // 絞り込みと並び順が変わったら先頭へ戻す。前のスクロール位置は別の写真を
  // 指しており、そのままだと「絞り込んだのに何も出ない」（一覧より下に居る）。
  // ★を足さないと、一覧が短くなったぶん scrollTop がクランプされて末尾が出る
  //
  // **`$effect.pre` でなければならない。** 仮想化の余白が縮む前に位置を 0 にしないと、
  // ブラウザーが先に scrollTop を新しい末尾へクランプして scroll イベントを撒き、
  // `PhotoGrid` の onscroll がそのクランプ値を書き戻して 0 を潰す
  // （実測: 全体実行の約 50% で「絞り込んだ結果の末尾」が出たまま固定された）
  //
  // **絞り込み設定（`searchQuery` / `gridSort` / `ratingPreset`）は、effect の中からでは
  // なくハンドラーから書くこと。** この pre effect が余白の更新より先に走るのは
  // 「ツリー順で `PhotoGrid` の template effect より前」かつ「フラッシュ開始時点で
  // dirty」だから。effect の中から絞り込み設定を書く実装が入ると、この pre effect は
  // 既に訪問済みで次フラッシュ送りになり、余白の縮みに負ける形が復活する
  $effect.pre(() => {
    // 読むだけで依存を張る（値は使わない）
    /* eslint-disable @typescript-eslint/no-unused-expressions */
    searchQuery;
    gridSort.key;
    gridSort.desc;
    // **依存は絞り込み設定そのもの。`visibleImages` に張ってはならない** ──
    // 保存 → その場で★を書き換え → グリッドから消える、でもスクロールが飛ぶ
    ratingFilter.min;
    ratingFilter.includeUnrated;
    /* eslint-enable @typescript-eslint/no-unused-expressions */
    untrack(() => {
      gridScrollTop = 0;
      // **state だけでは足りない。** scrollTop の state を見て DOM を動かす
      // PhotoGrid 側の effect は、ここでの書き込みで初めて dirty になるため、
      // 余白の更新より後のフラッシュへ回されうる（実測で両方の順が出た）。
      // グリッドが居るなら DOM も同じ turn で 0 にする → `scrollToTop` の説明
      grid?.scrollToTop();
    });
  });

  // --- イベントリスナー ---
  onMount(() => {
    const unsubscribe = convert.subscribeProgress();
    const unsubscribeSort = sort.subscribeProgress();
    // OS のテーマ追従。Linux では Rust が portal を見ている（gui/src/theme.rs）
    const unwatchTheme = theme.start();
    // 前回選んでいたプリセットの名前を戻してから、一覧と照らし合わせる
    const restored = convert.restore().then(presets.reload);
    void restored.then(() => frame.reselectIfPristineFallback(presets.selectedName));
    // キャッシュ上限を実測で決める（Task 15 / spec §7-2）ための窓口。
    // import.meta.env.DEV で囲んであるので本番バンドルには残らない
    if (import.meta.env.DEV) {
      (window as unknown as Record<string, unknown>).__thumbnailStats = thumbnails.stats;
    }
    return () => {
      unsubscribe();
      unsubscribeSort();
      unwatchTheme();
    };
  });

  // --- ハンドラー ---
  // フォルダー連打で古い listImages の応答が新しい一覧を上書きしないようトークンで守る
  let listImagesToken = 0;
  /** 応答が届いた最後のトークン。`listImagesToken` と違えば、一覧の応答を待っている */
  let listSettledToken = 0;

  // 未保存のまま離れようとしたときに保留していた操作を実行する
  function guarded(action: () => void) {
    if (metadata.isDirty) {
      pendingLeave = action;
      return;
    }
    action();
  }

  function resumeLeave() {
    const action = pendingLeave;
    pendingLeave = null;
    action?.();
  }

  function handleDiscardAndLeave() {
    metadata.discard();
    resumeLeave();
  }

  /**
   * 保存した写真から離れるときに、その保存の知らせを通知で出す。
   * パネルの知らせは写真を移ると消えるので、読む機会が無い
   */
  function announceNotices() {
    const name = editingImage?.name ?? "";
    for (const notice of metadata.notices) toast.warning(`${name}: ${notice}`);
  }

  async function handleSaveAndLeave() {
    // await をまたぐ前に「いま同意を取ろうとしている」保留アクションを固定する
    // （Task 15 裁定 T3）。`resumeLeave()` のように await 後の pendingLeave を
    // 読み直すと、保存が往復している間に別の pendingLeave へ差し替わっていた場合
    // ユーザーが答えていない新しいダイアログを勝手に解決してしまう
    const action = pendingLeave;
    const didSave = await handleSaveMetadata();
    // **失敗したらダイアログは閉じない。** 閉じてしまうと「移動しなかった」ことが
    // トーストからしか分からず、未保存の変更を抱えたまま元の画面に戻される
    if (!didSave) return;
    announceNotices();
    pendingLeave = null;
    action?.();
  }

  function frameGuarded(action: () => void) {
    if (frame.isDirty) {
      pendingFrameLeave = action;
      return;
    }
    action();
  }

  function handleFrameDiscardAndLeave() {
    const action = pendingFrameLeave;
    pendingFrameLeave = null;
    action?.();
  }

  async function handleFrameSaveAndLeave() {
    // 保留中の操作は await の前に固定する（`handleSaveAndLeave` と同じ理由）
    const action = pendingFrameLeave;
    const didSave = await frame.save();
    // 失敗したらダイアログは閉じず、移動もしない。移ると編集が消える
    if (!didSave) return;
    pendingFrameLeave = null;
    action?.();
  }

  function handleDeletePreset() {
    const name = deletingPreset;
    deletingPreset = null;
    if (name !== null) void frame.remove(name);
  }

  async function loadFolder(path: string) {
    // 復元の前に離れたときは、覚えてある選択がまだ正しい（空で上書きしない）
    if (currentFolder !== "" && selectionToRestore === null) {
      leftSelections.set(currentFolder, [...selectedPaths]);
    }
    selectionToRestore = leftSelections.get(path) ?? [];
    currentFolder = path;
    gridScrollTop = 0;
    // 前のフォルダーの写真を出し続けない（spec §2）
    viewMode = "grid";
    pendingReveal = null;
    // フォルダーを変えたら最後に触った写真・編集対象は無効
    focusedPath = null;
    samplePath = null;
    editingPath = null;
    // 選択は常に現在のフォルダー内に閉じる。画面外の選択を可視化・解除する窓口が
    // 無いので、前のフォルダーの分は変換の対象にしない（spec §3-2 / §5-1）
    selectedPaths.clear();
    // 前のフォルダーの一覧は応答を待たずに消す。残しておくと、待っている間に
    // 押した写真が新しいフォルダーの選択・編集対象として持ち越される
    images = [];
    loadingFolder = true;
    loadFailed = false;
    // 初回 1 画面分の目安。正確な可視枚数は PhotoGrid が出すが、
    // ここでは「上から順に流す枚数」の見積もりで足りる
    thumbnails.resetForFolder(30);
    const token = ++listImagesToken;
    try {
      const result = await listImages(path);
      if (token !== listImagesToken) return;
      adoptImages(result);
    } catch (e) {
      if (token !== listImagesToken) return;
      images = [];
      loadingFolder = false;
      loadFailed = true;
      toast.error(`フォルダーを開けませんでした: ${describeError(e)}`);
    }
  }

  function adoptImages(result: ImageEntry[]) {
    thumbnails.dropChanged(result);
    images = result;
    loadingFolder = false;
    listSettledToken = listImagesToken;
    if (selectionToRestore === null) return;
    const present = new Set(result.map((img) => img.path));
    for (const path of selectionToRestore) if (present.has(path)) selectedPaths.add(path);
    selectionToRestore = null;
  }

  /**
   * 一覧を読み直す（変換・振り分けの後、窓に戻ったとき、フォルダーの押し直し）。元ファイルを消す設定なら写真が減り、
   * 出力先が同じフォルダーなら増える。フォルダーは変わっていないので、
   * 残っている写真の選択・フォーカスは保ち、消えた写真の分だけ外す
   */
  async function refreshFolder() {
    if (currentFolder === "") return;
    // **トークンを進めるので、待っている `loadFolder` の応答は捨てられる。** その応答が
    // 下ろすはずだった `loadingFolder` は、ここが代わりに下ろす（下ろさないと中央が空白のまま固着する）
    const token = ++listImagesToken;
    try {
      const result = await listImages(currentFolder);
      if (token !== listImagesToken) return;
      // 入力中の写真が外で改名・削除されても、入力は消さない。写し取れるように画面へ残す
      const lost =
        metadata.isDirty && !result.some((img) => img.path === editingPath) ? editingImage : null;
      if (lost !== null) {
        result.push(lost);
        toast.warning(
          `${lost.name} はフォルダーからなくなりました。入力した内容は、写真を移るまで残します。`,
        );
      }
      adoptImages(result);
      const present = new Set(result.map((img) => img.path));
      // 1 枚表示に出していた写真が消えたか。**消す前の `loupePath` で見る。** 消した後に
      // `loupePath === null` で判定すると、フレーム・振り分けへ移っている間（出す写真が
      // モードとして無い）にも一覧へ戻してしまい、往復で 1 枚表示に戻る約束（spec §2）を破る。
      // フレームなどに居る間に消えた分は、戻ったときに `applyModeChange` が一覧へ戻す
      const shownRemoved = loupePath !== null && !present.has(loupePath);
      for (const path of [...selectedPaths]) {
        if (!present.has(path)) selectedPaths.delete(path);
      }
      if (focusedPath !== null && !present.has(focusedPath)) focusedPath = null;
      if (samplePath !== null && !present.has(samplePath)) samplePath = null;
      if (editingPath !== null && !present.has(editingPath)) editingPath = null;
      // 一覧の★だけが新しくなり、パネルが古い値のまま残らないようにする
      // （写真が消えていれば読むものが無い）
      if (editingPath !== null) {
        metadata.reload().catch((e) => {
          toast.error(`メタデータを読み直せませんでした: ${describeError(e)}`);
        });
      }
      // 出していた写真が消えたときだけ一覧へ戻す（絞り込みで外れただけなら出し続ける。spec §2-1）
      if (shownRemoved) viewMode = "grid";
    } catch (e) {
      if (token !== listImagesToken) return;
      loadingFolder = false;
      listSettledToken = token;
      toast.error(`フォルダーを読み直せませんでした: ${describeError(e)}`);
    }
  }

  function handleSelectFolder(path: string) {
    // 開いているフォルダーをもう一度押したら、選択や編集を保ったまま読み直す
    if (path === currentFolder && !loadFailed) {
      thumbnails.resetForFolder(30);
      void refreshFolder();
      return;
    }
    guarded(() => void loadFolder(path));
  }

  /**
   * 窓に戻ったら読み直す（LrC などで書き出してから戻ってきたとき）。変換・振り分けの間は、
   * 作りかけのファイルを拾うので読まない（終わったときに読み直す）
   */
  function handleWindowFocus() {
    if (convert.processing || sort.running) return;
    if (mode === "sort") void sort.recheck();
    if (loadingFolder || loadFailed) return;
    void refreshFolder();
  }

  function handleVisibleRangeChange(start: number, end: number) {
    thumbnails.setVisibleRange(start, end);
  }

  // クリックは「選択のトグル ＋ focusedPath の移動」を同時に行う（spec §3-2）
  function handleToggleSelect(image: ImageEntry) {
    if (selectedPaths.has(image.path)) selectedPaths.delete(image.path);
    else selectedPaths.add(image.path);
    handleFocus(image);
  }

  /** 最後に触った写真から押した写真までを、画面の並びで選択に足す */
  function handleSelectRange(image: ImageEntry) {
    const to = visibleImages.findIndex((img) => img.path === image.path);
    const anchor = visibleImages.findIndex((img) => img.path === focusedPath);
    const from = anchor < 0 ? to : anchor;
    for (const img of visibleImages.slice(Math.min(from, to), Math.max(from, to) + 1)) {
      selectedPaths.add(img.path);
    }
    handleFocus(image);
  }

  function selectVisible() {
    for (const img of selectableImages) selectedPaths.add(img.path);
  }

  /** 変換の一覧では、Ctrl+A を「画面の文字を選ぶ」ではなく「写真をすべて選ぶ」にする */
  function handleWindowKeydown(event: KeyboardEvent) {
    if (!(event.ctrlKey || event.metaKey) || event.shiftKey || event.altKey) return;
    if (event.key.toLowerCase() !== "a" || mode !== "convert" || showLoupe) return;
    const target = event.target as Element;
    if (target.closest?.("input:not([type=range], [type=checkbox], [type=radio]), textarea"))
      return;
    if (document.querySelector('[aria-modal="true"]')) return;
    event.preventDefault();
    selectVisible();
  }

  /**
   * 写真を移る。`then` は移れたときだけ続けて行う操作（1 枚表示への切り替え）。
   * 情報で未保存ガードのダイアログをキャンセルしたら呼ばれない
   */
  function handleFocus(image: ImageEntry, then?: () => void) {
    if (mode === "metadata") {
      // 編集中のタイルを再クリックしただけなら何も動かさない。保留する操作が
      // 同じ値の再代入で無意味な上、未保存のまま再クリックするたびにダイアログが
      // 出てしまう（Task 15 裁定 T4 Minor#1）
      if (image.path === editingPath) {
        then?.();
        return;
      }
      // **`focusedPath` の代入もガードの内側に入れる。** 外に出すと、
      // ダイアログでキャンセルしてもグリッドの選択だけが移動する
      guarded(() => {
        focusedPath = image.path;
        editingPath = image.path;
        then?.();
      });
      return;
    }
    // 変換モードのクリックは focusedPath と selectedPaths にしか触らない（spec §3-2）。
    // ここで editingPath を動かすと、変換モードで写真をチェックするたびに
    // 未保存ガードが誤発火する
    focusedPath = image.path;
    then?.();
  }

  /** タイルのダブルクリックと Enter（spec §2）。押した写真へ移ってから 1 枚表示にする */
  function handleOpenLoupe(image: ImageEntry) {
    handleFocus(image, () => (viewMode = "loupe"));
  }

  function handleViewModeChange(next: "grid" | "loupe") {
    if (next === "grid") exitLoupe();
    else if (loupeImage !== null) viewMode = "loupe";
  }

  /** 1 枚 → 一覧。出していた写真を一覧の可視範囲へ入れる（spec §2-4） */
  function exitLoupe() {
    pendingReveal = loupePath;
    viewMode = "grid";
  }

  /** ← → と ‹ ›・ストリップのクリック。移る先は `handleFocus`（情報では未保存ガードを通る） */
  function handleLoupePick(path: string | null) {
    const image = path === null ? undefined : images.find((img) => img.path === path);
    if (image) handleFocus(image);
  }

  /** 情報の 1 枚表示で保存できたら、フォーカスを本体へ戻す（→ で次へ進めるように。spec §2-1） */
  function focusLoupeAfterSave(didSave: boolean) {
    if (didSave && showLoupe) loupe?.focusBody();
  }

  function handleModeChange(next: AppMode) {
    // メタデータモードから出るときだけガードする。入るときは失うものが無い
    if (mode === "metadata" && next !== "metadata") {
      guarded(() => applyModeChange(next));
      return;
    }
    applyModeChange(next);
  }

  function applyModeChange(next: AppMode) {
    mode = next;
    // 振り分けは開くたびに受け箱を読み直す（spec §8）
    if (next === "sort") void sort.load();
    // 情報へ入ったら、最後に触った 1 枚があれば常にそれに合わせる（spec §2-1）。
    // 1 枚表示のままタブを移ったとき、見ていた写真が入れ替わって見えないように。
    // 下書きを気にしなくてよいのは、情報を出るときに必ず未保存ガードを通るから
    if (next === "metadata" && focusedPath !== null) editingPath = focusedPath;
    // 変換・情報で出す写真が無ければ一覧へ（先頭を勝手に開かない）。フレーム・振り分けでは
    // `viewMode` に触れない ── 変換 → フレーム → 変換と往復すると 1 枚表示に戻る（spec §2）
    if ((next === "convert" || next === "metadata") && loupePath === null) viewMode = "grid";
    // 下書きはモードを跨いで保つ。null のときだけ、いま選ばれているプリセットから起こす
    // フレームへ入ったら、最後に触った写真があれば見本をそれに合わせる（spec §5-3）
    if (next === "frame" && focusedPath !== null) samplePath = focusedPath;
    if (next === "frame" && frame.draft === null) {
      frame.select(presets.selectedName);
    }
  }

  function handleConvertBlockerAction(action: BlockerAction) {
    if (action === "pick-output") void pickOutput();
  }

  async function pickOutput() {
    await convert.pickOutput(currentFolder);
    // ダイアログの中で作ったフォルダーを、ツリーにも出す
    tree.reload(parentFolder(convert.outputFolder));
  }

  /** 済んだ写真は選択から外し、失敗と未処理だけを残す（押し直せば残りだけを変換できる） */
  function closeResult() {
    for (const done of convert.result?.response.results ?? []) {
      selectedPaths.delete(done.input_path);
    }
    // 出力先が無くなっていれば、変換が作り直している
    tree.reload(parentFolder(convert.outputFolder));
    convert.dismissResult();
    void refreshFolder();
  }

  function handleMetadataBlockerAction(action: BlockerAction) {
    if (action === "grant") void handleGrant();
  }

  async function handleHeaderSave() {
    headerSavePressed = true;
    try {
      focusLoupeAfterSave(await handleSaveMetadata());
    } finally {
      headerSavePressed = false;
    }
  }

  function handleProcess() {
    if (canProcess) convert.request(selectedImages, presets.active);
  }

  /** 振り分けは受け箱から写真を動かす。開いているフォルダーがそこなら一覧が古くなるので、
   *  途中で失敗したときも含めて読み直す */
  async function handleSort() {
    const report = await sort.run();
    void refreshFolder();
    const root = sort.settings?.root;
    if (!root) return;
    // 新しくできた日付フォルダーと、その中の `jpeg` をツリーにも出す
    tree.reload(root);
    for (const { folder } of countByFolder(report?.moved ?? [])) tree.reload(`${root}/${folder}`);
  }

  async function handleGrant() {
    if (editingFolder === "") return;
    try {
      const approved = await grants.request(editingFolder);
      if (!approved) toast.warning("書き込みは許可されませんでした。");
    } catch (e) {
      toast.error(`許可を求められませんでした: ${describeError(e)}`);
    }
  }

  async function handleSaveMetadata(): Promise<boolean> {
    try {
      const didSave = await metadata.save();
      if (didSave) {
        toast.success("保存しました。");
        // ★の出所は `list_images` なので、**保存した 1 枚だけその場で書き換える**。
        // `listImages` を呼び直すとスクロール位置と選択が飛ぶ。
        //
        // **値は保存の応答（＝書いた後のファイルの実際の中身）から採る。**
        // `metadataDraft.save()` は応答を `values` に入れている。送信した下書きの
        // 値を採ると Rust 側の正規化（★の範囲外 → None）と食い違い、
        // グリッドの★がディスクに無い値になる
        const savedPath = metadata.path!;
        const stars = metadata.values.rating === 0 ? null : metadata.values.rating;
        images = images.map((img) => (img.path === savedPath ? { ...img, rating: stars } : img));
        // 読み直しの応答を待っていたら、保存前の★が載って戻りうるので、読み直しをやり直す
        if (listSettledToken !== listImagesToken) void refreshFolder();
      }
      return didSave;
    } catch (e) {
      toast.error(`保存できませんでした: ${describeError(e)}`);
      return false;
    }
  }

  /** 変更があれば保存してから、無ければそのまま、次の写真へ移る。移れたら true */
  async function handleSaveAndNext(): Promise<boolean> {
    const next = nextImagePath;
    if (metadata.isDirty) {
      if (!(await handleSaveMetadata())) return false;
      announceNotices();
    }
    editingPath = next;
    // **グリッドの選択も動かし、スクロールも追従させる。**
    // 単一選択モードの `aria-selected` と太枠は `focusedPath` で決まる
    // （`PhotoGrid.svelte` の `isSelected`）ので、落とすと
    // 「パネルは次の写真・グリッドの枠は前の写真」になる。
    // 送り続けると可視範囲の外へ出るので `revealPath` も呼ぶ（Step 6b）
    if (next !== null) {
      focusedPath = next;
      grid?.revealPath(next);
    }
    return true;
  }
</script>

<svelte:window onfocus={handleWindowFocus} onkeydown={handleWindowKeydown} />

<AppShell
  {mode}
  onModeChange={handleModeChange}
  {layout}
  {theme}
  rightCollapsed={layout.rightPanelCollapsed}
  onToggleRight={() => (layout.rightPanelCollapsed = !layout.rightPanelCollapsed)}
>
  {#snippet left()}
    {#if mode === "frame"}
      <PresetList
        presets={presets.presets}
        editingName={frame.editingName}
        unsavedName={frame.isDirty && frame.editingName !== "" ? frame.editingName : null}
        onSelect={(name) => {
          // 編集中のプリセットの押し直しは何もしない（D-13）
          if (name !== frame.editingName) frameGuarded(() => frame.select(name));
        }}
        onBeforeRename={(name, start) => {
          if (name === frame.editingName) return start();
          frameGuarded(() => {
            frame.select(name);
            start();
          });
        }}
        onRename={frame.rename}
        onCreate={() => frameGuarded(frame.createNew)}
        onDelete={(name) => (deletingPreset = name)}
      />
    {:else if mode === "sort"}
      <!-- 振り分けは左カラムを出さない（AppShell）。ここへは来ない -->
    {:else}
      <FolderTree {tree} {currentFolder} onSelectFolder={handleSelectFolder} />
    {/if}
  {/snippet}

  {#snippet center()}
    {#if mode === "frame"}
      <FramePreview
        config={frame.draft}
        bgColor={convert.config.bg_color}
        imagePath={samplePath}
        folderOpen={currentFolder !== ""}
        images={visibleImages}
        thumbnailFor={thumbnails.get}
        onRequestThumbnail={thumbnails.request}
        onPickSample={(path) => (samplePath = path)}
      />
    {:else if mode === "sort"}
      <SortList
        plan={sort.plan}
        registered={sort.registered}
        missing={sort.missing}
        loading={sort.loading}
        error={sort.planError}
        onRefresh={() => void sort.refresh()}
      />
    {:else}
      <!-- ヘッダーは一覧と 1 枚表示・空の状態で共通に、中央の列の上端に置く（spec §2-4） -->
      <div class="browser">
        <GridHeader
          viewMode={showLoupe ? "loupe" : "grid"}
          onViewModeChange={handleViewModeChange}
          loupeAvailable={loupeImage !== null}
          disabled={currentFolder === ""}
          totalCount={visibleImages.length}
          unfilteredCount={images.length}
          selectedCount={selectedPaths.size}
          hiddenSelectedCount={hiddenSelected}
          selectionMode={mode === "convert" ? "multi" : "single"}
          onClearSelection={() => selectedPaths.clear()}
          filters={gridFilters}
          bind:tileWidth
          rightPanelCollapsed={layout.rightPanelCollapsed}
          primaryAction={layout.rightPanelCollapsed ? collapsedPrimaryAction : undefined}
          blocker={mode === "convert" ? convertBlock : metadataBlock}
          onBlockerAction={mode === "convert"
            ? handleConvertBlockerAction
            : handleMetadataBlockerAction}
        />
        {#if currentFolder === ""}
          <CenterEmpty
            title="フォルダーを開いてください"
            detail="左の一覧からフォルダーを選ぶと、写真がここに並びます"
          />
        {:else if loadingFolder}
          <!-- 応答待ちの間は何も出さない（0 枚と言い切れない） -->
        {:else if loadFailed}
          <CenterEmpty title="フォルダーを開けませんでした" />
        {:else if images.length === 0}
          <CenterEmpty title="このフォルダーには写真がありません" />
        {:else if showLoupe && loupeImage !== null}
          <!-- 絞り込みの外の写真も出し続けるので「条件に合う写真がありません」より先に見る（spec §2-1） -->
          <Loupe
            bind:this={loupe}
            image={loupeImage}
            images={visibleImages}
            position={loupePosition(visibleImages, loupeImage.path)}
            selectionMode={mode === "convert" ? "multi" : "single"}
            {selectedPaths}
            thumbnailFor={thumbnails.get}
            onRequestThumbnail={thumbnails.request}
            onToggleSelect={handleToggleSelect}
            onPick={handleLoupePick}
            onStep={(direction) => handleLoupePick(direction === 1 ? loupeNext : loupePrev)}
            hasPrev={loupePrev !== null}
            hasNext={loupeNext !== null}
            onExit={exitLoupe}
          />
        {:else if visibleImages.length === 0}
          <CenterEmpty title="条件に合う写真がありません" />
        {:else}
          <PhotoGrid
            bind:this={grid}
            images={visibleImages}
            {tileWidth}
            selectionMode={mode === "convert" ? "multi" : "single"}
            {selectedPaths}
            {focusedPath}
            thumbnailFor={thumbnails.get}
            onRequestThumbnail={thumbnails.request}
            onVisibleRangeChange={handleVisibleRangeChange}
            bind:scrollTop={gridScrollTop}
            onToggleSelect={handleToggleSelect}
            onSelectRange={handleSelectRange}
            onFocus={handleFocus}
            onOpenLoupe={handleOpenLoupe}
            {pendingReveal}
            onRevealDone={() => (pendingReveal = null)}
            unsavedPath={metadata.isDirty ? editingPath : null}
          />
        {/if}
      </div>
    {/if}
  {/snippet}

  {#snippet right()}
    {#if mode === "convert"}
      <!-- convert.config は getter しか持たないので bind: は使えない。
           ConvertPanel はプロパティを直接書き換える（$state のプロキシなので
           ストアまで届く）。値そのものを差し替える exifFrameEnabled だけ
           setter を持たせて bind: にしてある -->
      <ConvertPanel
        config={convert.config}
        outputFolder={convert.outputFolder}
        selectedCount={selectedPaths.size}
        selectableCount={showLoupe || selectableImages.every((img) => selectedPaths.has(img.path))
          ? 0
          : selectableImages.length}
        convertedCount={visibleImages.length - selectableImages.length}
        sameNameCount={sameNameCount(selectedImages.map((img) => img.name))}
        outputIsSource={convert.outputFolder !== "" &&
          sameFolder(convert.outputFolder, currentFolder)}
        onSelectVisible={selectVisible}
        blocker={convertBlock}
        bind:exifFrameEnabled={convert.exifFrameEnabled}
        presetNames={presets.presets.map((p) => p.name)}
        frameUnsaved={frame.isDirty && presets.selectedName === frame.editingName}
        bind:selectedPresetName={presets.selectedName}
        onPickOutputFolder={() => void pickOutput()}
        onBlockerAction={handleConvertBlockerAction}
        onProcess={handleProcess}
        onEditFrame={() => handleModeChange("frame")}
      />
    {:else if mode === "metadata"}
      <MetadataPanel
        image={editingImage}
        draft={metadata}
        canWrite={canWriteEditing}
        editable={editingIsEditable}
        blocker={metadataBlock}
        onBlockerAction={handleMetadataBlockerAction}
        hasNext={nextImagePath !== null}
        showThumbnail={!showLoupe}
        onSave={async () => focusLoupeAfterSave(await handleSaveMetadata())}
        onSaveAndNext={async () => {
          const moved = await handleSaveAndNext();
          focusLoupeAfterSave(moved);
          // 1 枚表示では本体へ戻す（→ で次へ進めるように）ので、欄へは移さない
          return moved && !showLoupe;
        }}
        thumbnailFor={thumbnails.get}
        onRequestThumbnail={thumbnails.request}
      />
    {:else if mode === "sort"}
      <SortPanel
        settings={sort.settings}
        plan={sort.plan}
        blocker={sortBlock}
        onOptionsChange={() => void sort.saveOptions()}
        onPickFolder={(target) => void sort.pickFolder(target)}
        onRun={handleSort}
      />
    {:else if mode === "frame"}
      <!-- frame.draft は getter しか持たず、型も ExifFrameConfig | null なので
           bind:config は使えない。{@const} で絞ってから非 bind: で渡す。
           FramePanel 側は $bindable() で受けてプロパティを直接書き換える
           （$state のプロキシなので親まで届く） -->
      {@const draft = frame.draft}
      {#if draft}
        <FramePanel
          config={draft}
          bind:bgColor={convert.config.bg_color}
          isNew={frame.isNew}
          isRenamed={frame.isRenamed}
          blocker={frameBlock}
          canDelete={frame.canDelete}
          convertMode={convert.config.mode}
          exifFrameEnabled={convert.exifFrameEnabled}
          onEnableFrame={() => {
            convert.config.mode = "pad";
            convert.exifFrameEnabled = true;
          }}
          onSave={() => void frame.save()}
          onDelete={() => (deletingPreset = frame.editingName)}
        />
      {/if}
    {/if}
  {/snippet}
</AppShell>

<!-- 右パネルを畳んでいる間、主導線はグリッドヘッダーへ移る（spec §3-1）。
     畳むボタンがパネルの中にあると、畳んだ瞬間に開くボタンごと消える -->
<!-- 絞り込みと並び順。状態は App が持ち（`visibleImages` の出所）、
     見た目は GridHeader へ snippet で降ろす -->
{#snippet gridFilters()}
  <GridFilterBar
    bind:query={searchQuery}
    bind:sort={gridSort}
    bind:ratingPreset
    disabled={currentFolder === ""}
  />
{/snippet}

<!-- 理由の行は GridHeader が主ボタンの左に出す（`blocker` / `onBlockerAction`） -->
{#snippet collapsedPrimaryAction()}
  {#if mode === "convert"}
    <Button variant="filled" disabled={!canProcess} onclick={handleProcess}>
      {selectedPaths.size} 枚を変換
    </Button>
  {:else if mode === "metadata"}
    <Button variant="filled" disabled={metadataBlock !== null} onclick={handleHeaderSave}>
      {metadata.saving && headerSavePressed ? "保存しています…" : "保存"}
    </Button>
  {/if}
{/snippet}

<ProgressOverlay progress={convert.progress} onCancel={convert.cancel} />
<ProgressOverlay
  progress={sort.progress}
  onCancel={sort.cancel}
  title="振り分け中..."
  label="振り分けの進捗"
/>

{#if sort.result}
  <SortResultDialog
    report={sort.result}
    onOpenRoot={() => void sort.openRoot()}
    onClose={sort.dismissResult}
  />
{/if}

{#if convert.confirming !== null}
  <DeleteOriginalsDialog
    count={convert.confirming}
    onCancel={convert.dismissConfirm}
    onConfirm={convert.confirm}
  />
{/if}

{#if convert.result}
  <ResultDialog
    requested={convert.result.requested}
    response={convert.result.response}
    cancelled={convert.result.cancelled}
    outputFolder={convert.result.outputFolder}
    deleteRequested={convert.result.deleteRequested}
    onOpenOutput={() => void convert.openOutput()}
    onClose={closeResult}
  />
{/if}

{#if deletingPreset !== null}
  <DeletePresetDialog
    name={deletingPreset}
    onCancel={() => (deletingPreset = null)}
    onConfirm={handleDeletePreset}
  />
{/if}

{#if pendingFrameLeave !== null}
  <UnsavedChangesDialog
    name={frame.draft?.name ?? ""}
    canSave={frame.canSave}
    saving={frame.saving}
    onCancel={() => (pendingFrameLeave = null)}
    onDiscard={handleFrameDiscardAndLeave}
    onSave={handleFrameSaveAndLeave}
  />
{/if}

{#if pendingLeave !== null}
  <UnsavedChangesDialog
    name={editingImage?.name ?? ""}
    canSave={canWriteEditing &&
      editingIsEditable &&
      metadata.loaded &&
      metadata.unwritable === null}
    saving={metadata.saving}
    onCancel={() => (pendingLeave = null)}
    onDiscard={handleDiscardAndLeave}
    onSave={handleSaveAndLeave}
  />
{/if}

<Toast />

<style>
  /* 中央の列（変換・情報）。上にヘッダー、残りの高さに一覧か空の状態 */
  .browser {
    display: flex;
    flex-direction: column;
    height: 100%;
  }
</style>
