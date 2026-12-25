<script module lang="ts">
  /** 写真の左右に ‹ › を置く幅（ボタン 48px ＋ 余白）。写真はこの内側に収める */
  const NAV_GUTTER = 64;
  /** 写真の上下の余白 */
  const STAGE_PADDING = 12;
</script>

<!--
  1 枚表示（spec §2・§2-2・§2-3。D-10・D-16）。グリッドの場所（中央の列のヘッダーの下）に出す。
  モーダル（`role="dialog"`・フォーカストラップ・scrim・閉じるボタン）は持たない。

  **キーは本体（この要素）の `onkeydown` だけで受ける。** `window` では受けない ──
  1 枚表示の間もヘッダーの検索欄・評価・カラム幅のハンドル・インスペクターは操作でき、
  それらも ← → Space Esc を使う（spec §2-3）。ダイアログはこの要素の外に描かれるので、
  開いている間のキーはここへ届かない。マウスの移動と離しだけは、写真の外で離しても
  ドラッグを終えられるよう `window` で受ける。

  どの写真を出すか・送り先は App が決める（`loupeNav.ts`）。ここは表示と操作の受け口だけ
-->
<script lang="ts">
  import { onMount } from "svelte";
  import { getFullImage, getImageRegion, getExifInfo } from "../api";
  import { toast, describeError } from "../toasts.svelte";
  import Icon from "../ui/Icon.svelte";
  import { versionOf } from "./imageVersion";
  import FilmStrip from "./FilmStrip.svelte";
  import type { RequestKind } from "./requestQueue";
  import type { ImageEntry, ExifInfo } from "../types";

  interface Props {
    image: ImageEntry;
    /** 絞り込み・並び替えの済んだ一覧（App の `visibleImages`）。ストリップに並べる */
    images: ImageEntry[];
    /** 「n / N」の位置。null は絞り込みの外 */
    position: { index: number; total: number } | null;
    /** multi: 変換モード（選択できる） / single: 情報モード（選択の概念が無い） */
    selectionMode: "multi" | "single";
    selectedPaths: Set<string>;
    thumbnailFor: (path: string, size: number) => string | undefined;
    onRequestThumbnail: (path: string, size: number, kind: RequestKind, index: number) => void;
    onToggleSelect: (image: ImageEntry) => void;
    /** ストリップのクリック。移動だけで選択は変えない */
    onPick: (path: string) => void;
    onStep: (direction: 1 | -1) => void;
    hasPrev: boolean;
    hasNext: boolean;
    /** 一覧へ戻る（ズームしていないときの Esc） */
    onExit: () => void;
  }

  let {
    image,
    images,
    position,
    selectionMode,
    selectedPaths,
    thumbnailFor,
    onRequestThumbnail,
    onToggleSelect,
    onPick,
    onStep,
    hasPrev,
    hasNext,
    onExit,
  }: Props = $props();

  let body: HTMLDivElement | undefined = $state();

  /**
   * フォーカスを本体へ置く。1 枚表示に切り替えたとき（mount）と、情報の 1 枚表示で
   * 保存が成功したとき（App。インスペクターに残ると → が評価に効く。spec §2-1）に使う
   */
  export function focusBody() {
    body?.focus({ preventScroll: true });
  }

  onMount(focusBody);

  let fullImageData = $state<string | null>(null);
  let loading = $state(false);
  /** フル画像を読めなかった。トーストは最初の 1 件だけなので、写真の場所にも出す */
  let failed = $state(false);
  let exifInfo = $state<ExifInfo | null>(null);
  let imageElement: HTMLImageElement | undefined = $state();

  /** 写真を置く領域の実寸。写真の最大寸法をここから決める */
  let stageWidth = $state(0);
  let stageHeight = $state(0);

  // ズーム状態
  let zoomed = $state(false);
  let zoomTransform = $state("");
  /** 拡大した範囲を原寸から取り直した絵と、置く位置。届くまでは引き伸ばした絵を見せる */
  let detail = $state<{ data: string; style: string } | null>(null);
  let detailState = $state<"none" | "loading" | "done" | "failed">("none");
  let detailToken = 0;
  let selecting = $state(false);
  let selStart = $state({ x: 0, y: 0 });
  let selEnd = $state({ x: 0, y: 0 });

  let isSelected = $derived(selectedPaths.has(image.path));

  // 選択矩形（画像要素相対座標）
  let selectionRect = $derived.by(() => {
    if (!selecting) return null;
    const x = Math.min(selStart.x, selEnd.x);
    const y = Math.min(selStart.y, selEnd.y);
    const w = Math.abs(selEnd.x - selStart.x);
    const h = Math.abs(selEnd.y - selStart.y);
    if (w < 2 && h < 2) return null;
    return { x, y, w, h };
  });

  // 矢印キーの高速ナビで、古い画像／EXIF の応答が新しい表示を上書きしないよう
  // リクエストごとにトークンを振り、最新のものだけを state に反映する。
  let loadToken = 0;
  let imageErrorReported = false;

  /**
   * 送りが止まるのを待ってから取りに行く（ms）。フル画像は 1 枚数百 ms のデコードで、
   * キーリピート（約 30 ms 間隔）で通過しただけの写真まで取りに行くと、
   * 止まった先の 1 枚がその後ろに並んで遅れる。単発の送りでは体感できない長さにする
   */
  const NAV_SETTLE_MS = 80;

  // `image` は★の保存や一覧の読み直しで別のオブジェクトになる。同じ写真の同じ版なら読み直さない
  const imagePath = $derived(image.path);
  const imageVersion = $derived(versionOf(image));

  $effect(() => {
    const path = imagePath;
    void imageVersion;
    const token = ++loadToken;
    // 表示は待たずに消す。前の写真が新しい写真の名前のまま残らないように
    loading = true;
    failed = false;
    fullImageData = null;
    exifInfo = null;
    const timer = setTimeout(() => {
      loadFullImage(path, token);
      loadExifInfo(path, token);
    }, NAV_SETTLE_MS);
    return () => clearTimeout(timer);
  });

  $effect(() => {
    void imagePath;
    void imageVersion;
    resetZoom();
  });

  async function loadFullImage(path: string, token: number) {
    try {
      const maxW = Math.min(window.innerWidth - 80, 2560);
      const maxH = Math.min(window.innerHeight - 120, 1600);
      const data = await getFullImage(path, maxW, maxH);
      if (token !== loadToken) return;
      fullImageData = data;
    } catch (e) {
      if (token !== loadToken) return;
      failed = true;
      // 連続ナビで壊れた画像が並ぶとトーストで埋まるため最初の1件だけ通知する
      if (!imageErrorReported) {
        imageErrorReported = true;
        toast.error(`画像を表示できません: ${describeError(e)}`);
      }
    } finally {
      if (token === loadToken) loading = false;
    }
  }

  async function loadExifInfo(path: string, token: number) {
    try {
      const info = await getExifInfo(path);
      if (token !== loadToken) return;
      exifInfo = info;
    } catch {
      // EXIF は無くても表示は成立するので通知しない
    }
  }

  function formatExifLine1(info: ExifInfo): string | null {
    const parts: string[] = [];
    const camera = [info.camera_make, info.camera_model].filter(Boolean).join(" ");
    if (camera) parts.push(camera);
    if (info.lens_model) parts.push(info.lens_model);
    return parts.length > 0 ? parts.join(" | ") : null;
  }

  function formatExifLine2(info: ExifInfo): string | null {
    const parts: string[] = [];
    if (info.focal_length) parts.push(info.focal_length);
    if (info.f_number) parts.push(info.f_number);
    if (info.shutter_speed) parts.push(info.shutter_speed);
    if (info.iso != null) parts.push(`ISO ${info.iso}`);
    return parts.length > 0 ? parts.join("  ") : null;
  }

  /**
   * ‹ › で送る。端へ着くとボタンが消えてフォーカスが body へ落ちるので、
   * 本体へ置き直す（以降の ← → を受けられるように。spec §2-3）
   */
  function stepByButton(direction: 1 | -1) {
    onStep(direction);
    focusBody();
  }

  /** 本体の中で入力を受ける要素。ここでのキーは 1 枚表示の操作にしない（spec §2-3） */
  function isTextEntry(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) return false;
    return (
      target.isContentEditable ||
      target.tagName === "INPUT" ||
      target.tagName === "TEXTAREA" ||
      target.tagName === "SELECT"
    );
  }

  function handleKeydown(e: KeyboardEvent) {
    if (isTextEntry(e.target)) return;
    switch (e.key) {
      case "ArrowLeft":
        e.preventDefault();
        onStep(-1);
        break;
      case "ArrowRight":
        e.preventDefault();
        onStep(1);
        break;
      case "Escape":
        e.preventDefault();
        if (zoomed) {
          resetZoom();
        } else {
          onExit();
        }
        break;
      case " ":
        // 情報モードに「選択」は無い（spec §3-2）
        if (selectionMode !== "multi") return;
        // ボタンにフォーカスがある時はボタン既定の動作に任せる（二重トグル防止）
        if ((e.target as HTMLElement | null)?.tagName === "BUTTON") return;
        e.preventDefault();
        onToggleSelect(image);
        break;
    }
  }

  function formatSize(bytes: number): string {
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)}KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)}MB`;
  }

  function resetZoom() {
    zoomed = false;
    zoomTransform = "";
    selecting = false;
    detailToken += 1;
    detail = null;
    detailState = "none";
  }

  function handleImageMouseDown(e: MouseEvent) {
    if (zoomed || !imageElement) return;
    // 既定の動作（ドラッグと選択）を止めるとフォーカスも動かないので、本体へ置く
    e.preventDefault();
    focusBody();
    const rect = imageElement.getBoundingClientRect();
    const pos = { x: e.clientX - rect.left, y: e.clientY - rect.top };
    selStart = pos;
    selEnd = { ...pos };
    selecting = true;
  }

  function handleMouseMove(e: MouseEvent) {
    if (!selecting || !imageElement) return;
    const rect = imageElement.getBoundingClientRect();
    selEnd = {
      x: Math.max(0, Math.min(e.clientX - rect.left, rect.width)),
      y: Math.max(0, Math.min(e.clientY - rect.top, rect.height)),
    };
  }

  function handleMouseUp(_e: MouseEvent) {
    if (!selecting || !imageElement) return;
    selecting = false;

    const rect = imageElement.getBoundingClientRect();
    const sw = Math.abs(selEnd.x - selStart.x);
    const sh = Math.abs(selEnd.y - selStart.y);

    // ドラッグ距離が小さすぎる場合は無視
    if (sw < 15 || sh < 15) return;

    const sx = Math.min(selStart.x, selEnd.x);
    const sy = Math.min(selStart.y, selEnd.y);

    // コンテナサイズ = 画像の描画サイズ
    const containerW = rect.width;
    const containerH = rect.height;
    const scale = Math.min(containerW / sw, containerH / sh);

    // 選択領域の中心が画面中央に来るように移動
    const selCenterX = sx + sw / 2;
    const selCenterY = sy + sh / 2;
    const tx = containerW / 2 - selCenterX * scale;
    const ty = containerH / 2 - selCenterY * scale;

    zoomTransform = `translate(${tx}px, ${ty}px) scale(${scale})`;
    zoomed = true;
    void loadDetail(containerW, containerH, tx, ty, scale);
  }

  /**
   * 拡大して見えている範囲を、原寸から取り直して重ねる。
   * 見えているのは選んだ範囲より広い（枠の縦横比に合わせるため）ので、枠の側から逆算する
   */
  async function loadDetail(w: number, h: number, tx: number, ty: number, scale: number) {
    const token = ++detailToken;
    detailState = "loading";
    const left = Math.max(0, -tx / scale);
    const top = Math.max(0, -ty / scale);
    const right = Math.min(w, (w - tx) / scale);
    const bottom = Math.min(h, (h - ty) / scale);
    const width = (right - left) * scale;
    const height = (bottom - top) * scale;
    try {
      const data = await getImageRegion(
        imagePath,
        { x: left / w, y: top / h, width: (right - left) / w, height: (bottom - top) / h },
        Math.ceil(width * window.devicePixelRatio),
        Math.ceil(height * window.devicePixelRatio),
      );
      if (token !== detailToken) return;
      detail = {
        data,
        style: `left: ${tx + left * scale}px; top: ${ty + top * scale}px; width: ${width}px; height: ${height}px;`,
      };
      detailState = "done";
    } catch (e) {
      if (token !== detailToken) return;
      detailState = "failed";
      toast.error(`拡大した範囲を読み込めませんでした: ${describeError(e)}`);
    }
  }

  function handleZoomedClick(e: MouseEvent) {
    e.stopPropagation();
    focusBody();
    resetZoom();
  }
</script>

<svelte:window onmousemove={handleMouseMove} onmouseup={handleMouseUp} />

<!-- 本体。キーはここで受ける（上のコメント）。tabindex="-1" はフォーカスを置くため。
     名前付きの領域が子（‹ ›・ストリップの枠）のキーをまとめて受ける形で、PhotoGrid の
     listbox と同じく、子ごとに handler を重ねると同じキーが二重に走る -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  class="loupe"
  role="region"
  aria-label="1 枚表示"
  tabindex="-1"
  bind:this={body}
  onkeydown={handleKeydown}
>
  <div class="stage" bind:clientWidth={stageWidth} bind:clientHeight={stageHeight}>
    {#if selectionMode === "multi"}
      <button
        class="select-btn state-layer"
        class:selected={isSelected}
        onclick={() => onToggleSelect(image)}
      >
        {#if isSelected}
          <span>✓ 選択済み</span>
        {:else}
          <span>選択</span>
        {/if}
      </button>
    {/if}

    {#if exifInfo && (formatExifLine1(exifInfo) || formatExifLine2(exifInfo))}
      <div class="exif-overlay" class:below-select={selectionMode === "multi"}>
        {#if formatExifLine1(exifInfo)}
          <div class="exif-line">{formatExifLine1(exifInfo)}</div>
        {/if}
        {#if formatExifLine2(exifInfo)}
          <div class="exif-line">{formatExifLine2(exifInfo)}</div>
        {/if}
      </div>
    {/if}

    {#if hasPrev}
      <button
        class="nav-btn nav-prev state-layer"
        aria-label="前の写真"
        onclick={() => stepByButton(-1)}
      >
        <Icon name="chevron-left" size={28} />
      </button>
    {/if}
    {#if hasNext}
      <button
        class="nav-btn nav-next state-layer"
        aria-label="次の写真"
        onclick={() => stepByButton(1)}
      >
        <Icon name="chevron-right" size={28} />
      </button>
    {/if}

    <div
      class="image-container"
      class:zoomed
      style:--photo-max-w="{Math.max(0, stageWidth - 2 * NAV_GUTTER)}px"
      style:--photo-max-h="{Math.max(0, stageHeight - 2 * STAGE_PADDING)}px"
    >
      {#if loading}
        <div class="loading">読み込み中...</div>
      {:else if failed}
        <div class="loading">画像を表示できません</div>
      {:else if fullImageData}
        <!-- ズーム操作はポインタ専用の補助機能。画像そのものに手を付けず、
             前面の操作面でマウスイベントを受ける（キーボードからは Escape で解除、
             矢印キーで前後移動できる）。 -->
        {#if zoomed}
          <div class="zoom-surface" role="presentation" onclick={handleZoomedClick}>
            <img
              bind:this={imageElement}
              src="data:image/jpeg;base64,{fullImageData}"
              alt={image.name}
              class="preview-image zoomed"
              style="transform-origin: 0 0; transform: {zoomTransform};"
            />
            {#if detail}
              <img
                class="detail"
                src="data:image/jpeg;base64,{detail.data}"
                alt=""
                style={detail.style}
              />
            {/if}
          </div>
        {:else}
          <div class="zoom-surface" role="presentation" onmousedown={handleImageMouseDown}>
            <img
              bind:this={imageElement}
              src="data:image/jpeg;base64,{fullImageData}"
              alt={image.name}
              class="preview-image"
            />
            {#if selectionRect}
              <div
                class="selection-rect"
                style="left: {selectionRect.x}px; top: {selectionRect.y}px; width: {selectionRect.w}px; height: {selectionRect.h}px;"
              ></div>
            {/if}
          </div>
        {/if}
      {/if}
    </div>
  </div>

  <!-- 写真とストリップの間の 1 行（spec §2-2） -->
  <div class="info-bar">
    <span class="name">{image.name}</span>
    <span>
      {image.width} × {image.height} · {formatSize(image.size_bytes)}{#if exifInfo?.date_taken}
        · {exifInfo.date_taken}{/if}
    </span>
    {#if fullImageData}
      <span class="zoom-hint" role="status">
        {#if !zoomed}ドラッグした範囲を拡大
        {:else if detailState === "loading"}原寸を読み込んでいます…
        {:else if detailState === "failed"}縮小した画像を拡大しています
        {:else}クリックか Esc で戻る{/if}
      </span>
    {/if}
    <span class="position">
      {#if position}{position.index + 1} / {position.total}{:else}絞り込みの外{/if}
    </span>
  </div>

  <div class="strip-area">
    <FilmStrip
      {images}
      currentPath={image.path}
      selectedPaths={selectionMode === "multi" ? selectedPaths : undefined}
      {thumbnailFor}
      {onRequestThumbnail}
      {onPick}
      label="フィルムストリップ"
    />
  </div>
</div>

<style>
  .loupe {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
    background: var(--md-sys-color-surface);
  }

  .loupe:focus {
    outline: none;
  }

  /* 写真を置く領域。写真の下地は面の中でいちばん暗い段にする（暗室） */
  .stage {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow: hidden;
    display: flex;
    align-items: center;
    justify-content: center;
    background: var(--md-sys-color-surface-container-lowest);
  }

  /* 写真の上に浮く操作は「地の色を持つチップ」にする ── 写真の明暗に関わらず
     読めるのは inverse-surface / inverse-on-surface の対だけ */
  .select-btn,
  .nav-btn,
  .loading,
  .exif-overlay {
    background: var(--md-sys-color-inverse-surface);
    color: var(--md-sys-color-inverse-on-surface);
    border: none;
  }

  .select-btn {
    position: absolute;
    top: var(--space-3);
    left: var(--space-3);
    z-index: 2;
    padding: var(--space-2) var(--space-3);
    border-radius: var(--shape-control);
    font: var(--md-sys-typescale-label-lg);
    cursor: pointer;
  }

  .select-btn.selected {
    background: var(--md-sys-color-primary);
    color: var(--md-sys-color-on-primary);
  }

  .nav-btn {
    position: absolute;
    top: 50%;
    transform: translateY(-50%);
    z-index: 2;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 48px;
    height: 48px;
    border-radius: var(--md-sys-shape-corner-full);
    cursor: pointer;
    padding: 0;
  }

  .nav-prev {
    left: var(--space-2);
  }

  .nav-next {
    right: var(--space-2);
  }

  .image-container {
    position: relative;
    z-index: 1;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .image-container.zoomed {
    overflow: hidden;
  }

  /* 画像の描画ボックスにぴったり重なるよう縮小し、選択矩形の基準にもする */
  .zoom-surface {
    position: relative;
    display: flex;
  }

  .preview-image {
    max-width: var(--photo-max-w);
    max-height: var(--photo-max-h);
    object-fit: contain;
    cursor: crosshair;
    user-select: none;
    -webkit-user-drag: none;
  }

  .preview-image.zoomed {
    cursor: zoom-out;
  }

  /* 引き伸ばした絵の上に、同じ位置・同じ大きさで重ねる。クリックは下の操作面で受ける */
  .detail {
    position: absolute;
    pointer-events: none;
  }

  .selection-rect {
    position: absolute;
    border: 2px dashed var(--md-sys-color-primary);
    pointer-events: none;
  }

  /* 内側の薄い塗りと外側の暗転。不透明度を疑似要素側に持たせることで、
     破線そのものは実線の primary のまま残る（要素に opacity を掛けると
     枠まで薄くなって見えなくなる） */
  .selection-rect::before,
  .selection-rect::after {
    content: "";
    position: absolute;
    inset: 0;
  }

  .selection-rect::before {
    background: var(--md-sys-color-primary-container);
    opacity: 0.2;
  }

  .selection-rect::after {
    box-shadow: 0 0 0 9999px var(--md-sys-color-scrim);
    opacity: 0.4;
  }

  .loading {
    padding: var(--space-2) var(--space-4);
    border-radius: var(--shape-control);
    font: var(--md-sys-typescale-body-md);
  }

  .exif-overlay {
    position: absolute;
    top: var(--space-3);
    left: var(--space-3);
    z-index: 2;
    padding: var(--space-2) var(--space-3);
    border-radius: var(--md-sys-shape-corner-sm);
    pointer-events: none;
  }

  /* 変換では選択のボタンの下へずらす */
  .exif-overlay.below-select {
    top: 60px;
  }

  .exif-line {
    font: var(--md-sys-typescale-body-sm);
  }

  .info-bar {
    display: flex;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-2) var(--space-4);
    border-top: 1px solid var(--md-sys-color-outline-variant);
    background: var(--md-sys-color-surface-container);
    font: var(--md-sys-typescale-body-sm);
    color: var(--md-sys-color-on-surface-variant);
    white-space: nowrap;
  }

  .name {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .position {
    font-variant-numeric: tabular-nums;
  }

  .strip-area {
    background: var(--md-sys-color-surface-container);
  }
</style>
