<script lang="ts">
  import { renderExifFramePreview } from "../api";
  import FilmStrip from "../browser/FilmStrip.svelte";
  import type { RequestKind } from "../browser/requestQueue";
  import { describeError, toast } from "../toasts.svelte";
  import type { ExifFrameConfig, ImageEntry } from "../types";

  interface Props {
    config: ExifFrameConfig | null;
    bgColor: "white" | "black";
    /** 見本の写真（App の `samplePath`） */
    imagePath: string | null;
    /** フォルダーが開かれているか。見本が無い理由の文言を分ける（D-12） */
    folderOpen: boolean;
    /** 見本のストリップに並べる写真（`visibleImages`） */
    images: ImageEntry[];
    thumbnailFor: (path: string, size: number) => string | undefined;
    onRequestThumbnail: (path: string, size: number, kind: RequestKind, index: number) => void;
    /** ストリップで見本を選ぶ。見本だけを動かす（選択・フォーカスは動かさない） */
    onPickSample: (path: string) => void;
  }

  let {
    config,
    bgColor,
    imagePath,
    folderOpen,
    images,
    thumbnailFor,
    onRequestThumbnail,
    onPickSample,
  }: Props = $props();

  /** 表示中の絵の縦横比。img の枠を絵に沿わせて中央いっぱいに広げるのに使う */
  let ratio = $state(1);

  let src = $state("");
  let loading = $state(false);

  let debounceTimer: ReturnType<typeof setTimeout>;
  let requestToken = 0;
  /** プレビューは設定を触るたびに再生成されるため、同じ警告を毎回出さないよう記録する */
  // 画面に出さない内部の記録なので、リアクティブにしない
  // eslint-disable-next-line svelte/prefer-svelte-reactivity
  const reportedWarnings = new Set<string>();

  $effect(() => {
    // 依存は $effect の同期フェーズで読む必要がある。
    // 非同期コールバック内でしか参照しないと依存として追跡されない
    const snapshot = config === null ? null : $state.snapshot(config);
    const bg = bgColor;
    const path = imagePath;
    if (!path || !snapshot) return;

    // **loading は debounce の前に立てる。** 後ろ（setTimeout の中）で立てると、
    // 待っている 300ms のあいだ `!loading && !src` になり、まだ 1 度も要求して
    // いないのに「生成できませんでした」が出る（フレームモードへ入った直後の
    // 300ms がそれに当たる）
    loading = true;
    clearTimeout(debounceTimer);
    // 設定を変えるたびに進める。応答は依頼した順に返るとは限らないので、
    // 最新の依頼の応答だけを画面に入れる
    const token = ++requestToken;
    debounceTimer = setTimeout(async () => {
      try {
        const preview = await renderExifFramePreview(path, snapshot, bg);
        if (token !== requestToken) return;
        src = preview.data_url;
        // アセット由来の警告（カスタム model_map の不備など）は返ってくるので
        // 従来どおり toast する。フレーム描画由来の警告は Rust 側で捨てている
        // （プレビューは実出力より小さい長辺で描くので偽陽性になるため。spec §5-3）
        for (const warning of preview.warnings) {
          if (reportedWarnings.has(warning)) continue;
          reportedWarnings.add(warning);
          toast.error(warning);
        }
      } catch (e) {
        if (token !== requestToken) return;
        // 前の絵を残すと、いまの写真・設定の見本に見える
        src = "";
        toast.error(`プレビューの生成に失敗しました: ${describeError(e)}`);
      } finally {
        if (token === requestToken) loading = false;
      }
    }, 300);
    return () => clearTimeout(debounceTimer);
  });
</script>

<div class="preview">
  <div class="stage" data-frame-stage>
    {#if !folderOpen}
      <p class="status">変換か情報でフォルダーを開くと、見本を選べます</p>
    {:else if !imagePath}
      <p class="status">下のストリップから見本の写真を選んでください</p>
    {:else if loading && !src}
      <p class="status">読み込み中...</p>
    {:else if src}
      <img
        {src}
        alt="Exif フレームのプレビュー"
        class:stale={loading}
        style:--ratio={ratio}
        onload={(e) => {
          const { naturalWidth: w, naturalHeight: h } = e.currentTarget as HTMLImageElement;
          if (w > 0 && h > 0) ratio = w / h;
        }}
      />
    {:else}
      <p class="status">プレビューを生成できませんでした。</p>
    {/if}
  </div>
  {#if folderOpen && images.length > 0}
    <FilmStrip
      {images}
      currentPath={imagePath}
      {thumbnailFor}
      {onRequestThumbnail}
      onPick={onPickSample}
      label="見本の写真"
    />
  {/if}
</div>

<style>
  .preview {
    display: flex;
    flex-direction: column;
    height: 100%;
    background: var(--md-sys-color-surface);
  }

  /* 絵を置く領域。余白を引いた内寸が cq 単位の基準になる（container-type: size） */
  .stage {
    flex: 1;
    min-height: 0;
    margin: var(--space-5);
    container-type: size;
    display: grid;
    place-items: center;
  }

  /* 領域いっぱいに縦横比を保って広げる。幅か高さのどちらかが内寸と一致する */
  img {
    width: min(100cqw, calc(100cqh * var(--ratio)));
    aspect-ratio: var(--ratio);
    height: auto;
    border-radius: var(--md-sys-shape-corner-sm);
    box-shadow: var(--md-sys-elevation-shadow-2);
    transition: opacity var(--md-sys-motion-duration-short) var(--md-sys-motion-easing-standard);
  }

  /* 再生成中も直前の絵を出したままにする。消すとちらつく */
  img.stale {
    opacity: 0.6;
  }

  .status {
    margin: 0;
    color: var(--md-sys-color-on-surface-variant);
  }
</style>
