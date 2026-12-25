<script lang="ts">
  import { tick } from "svelte";
  import Icon from "../ui/Icon.svelte";
  import Button from "../ui/Button.svelte";
  import Section from "../ui/Section.svelte";
  import BlockerLine from "./BlockerLine.svelte";
  import type { Blocker, BlockerAction } from "./blockers";
  import Rating from "../ui/Rating.svelte";
  import TextField from "../ui/TextField.svelte";
  import { getExifInfo } from "../api";
  import type { RequestKind } from "../browser/requestQueue";
  import type { ExifInfo, ImageEntry } from "../types";
  import type { createMetadataDraft } from "./metadataDraft.svelte";

  interface Props {
    image: ImageEntry | null;
    draft: ReturnType<typeof createMetadataDraft>;
    /** このフォルダーへの書き込みが承認済みか（ヘッダー部の `書き込み許可済み` 用） */
    canWrite: boolean;
    /** JPEG と JPEG XL 以外は編集できない（Rust 側が弾く） */
    editable: boolean;
    /** 保存できない理由。null なら保存できる（App の `metadataBlocker`。D-3） */
    blocker: Blocker | null;
    onBlockerAction: (action: BlockerAction) => void;
    /** 「保存して次の写真へ」で送る先があるか */
    hasNext: boolean;
    /** 1 枚表示ではサムネイルが写真そのものなので出さない（Task 7） */
    showThumbnail: boolean;
    onSave: () => void | Promise<unknown>;
    /** 次の写真へ移り、続けて欄にフォーカスを置いてよければ true */
    onSaveAndNext: () => Promise<boolean>;
    thumbnailFor: (path: string, size: number) => string | undefined;
    onRequestThumbnail: (path: string, size: number, kind: RequestKind, index: number) => void;
  }

  let {
    image,
    draft,
    canWrite,
    editable,
    blocker,
    onBlockerAction,
    hasNext,
    showThumbnail,
    onSave,
    onSaveAndNext,
    thumbnailFor,
    onRequestThumbnail,
  }: Props = $props();

  // 保存できるかは理由の式（blocker）と同じ判定から導く
  let canSave = $derived(blocker === null);
  // 変更が無ければ保存せずに送るだけなので、保存できない写真（PNG・未許可など）からも進める
  let canGoNext = $derived(hasNext && !draft.saving && (canSave || !draft.isDirty));
  // 保存できないと分かっている写真には入力させない
  let locked = $derived(
    !editable || draft.loading || !draft.loaded || draft.saving || draft.unwritable !== null,
  );

  // --- 次の写真へ送った後のフォーカス ---
  let fields = $state<HTMLElement>();
  let nextButton = $state<HTMLElement>();
  const FIELD = "input, textarea, [role=slider]";
  /** 最後に触っていた欄（`FIELD` の並びの番号）。無ければタイトル */
  let lastField = 0;
  let focusPending = $state(false);

  function rememberField(event: Event) {
    const field = (event.target as Element).closest(FIELD);
    const at = field === null ? -1 : [...fields!.querySelectorAll(FIELD)].indexOf(field);
    if (at >= 0) lastField = at;
  }

  async function goNext() {
    if (await press("saveAndNext", onSaveAndNext)) focusPending = true;
  }

  // 読み込みの間は欄が無効でフォーカスを受けないので、読み終わるのを待つ
  $effect(() => {
    if (!focusPending || draft.loading || draft.path !== (editable ? image?.path : null)) return;
    focusPending = false;
    const canType = !locked;
    void tick().then(() => {
      const all = fields?.querySelectorAll<HTMLElement>(FIELD) ?? [];
      const field = canType ? (all[lastField] ?? all[0]) : undefined;
      (field ?? nextButton?.querySelector("button"))?.focus();
    });
  });

  /**
   * このパネルの中で最後に押した保存ボタン。保存中の文言を替えるのはこのボタンだけ
   * （未保存ガードのダイアログやヘッダーから始まった保存では替えない）。
   * 保存が終わったら必ず戻す ── 残すと、後で別の経路から始まった保存で文言が替わる
   */
  let pressed = $state<"save" | "saveAndNext" | null>(null);

  async function press<T>(which: "save" | "saveAndNext", action: () => T | Promise<T>): Promise<T> {
    pressed = which;
    try {
      return await action();
    } finally {
      pressed = null;
    }
  }

  const THUMB = 160;

  let exif = $state<ExifInfo | null>(null);
  let exifToken = 0;

  // `image` は★の保存や一覧の読み直しで別のオブジェクトになる。パスが同じなら読み直さない
  const imagePath = $derived(image?.path ?? null);

  // パネル先頭のサムネイルはグリッドの index 範囲に入らないので pinned。
  // 撮影情報の取得とは effect を分ける ── 要求はキャッシュの有無を読むので、
  // サムネイルが届くたびに再実行される（同じ effect だと撮影情報まで取り直す）。
  // 再実行されること自体は、LRU で追い出された後の再要求として要る
  $effect(() => {
    const path = imagePath;
    if (path) onRequestThumbnail(path, THUMB, "pinned", -1);
  });

  $effect(() => {
    const path = imagePath;
    if (!path) {
      exif = null;
      return;
    }

    const token = ++exifToken;
    getExifInfo(path)
      .then((info) => {
        if (token === exifToken) exif = info;
      })
      .catch(() => {
        // EXIF は無くても表示は成立するので通知しない
        if (token === exifToken) exif = null;
      });
  });

  let exifRows = $derived(
    exif === null
      ? []
      : [
          ["カメラ", [exif.camera_make, exif.camera_model].filter(Boolean).join(" ")],
          ["レンズ", exif.lens_model ?? ""],
          ["焦点距離", exif.focal_length ?? ""],
          ["F値", exif.f_number ?? ""],
          ["SS", exif.shutter_speed ?? ""],
          ["ISO", exif.iso === null ? "" : String(exif.iso)],
          ["撮影日時", exif.date_taken ?? ""],
        ].filter(([, value]) => value !== ""),
  );
</script>

<div class="panel">
  {#if !image}
    <p class="empty-center">グリッドで写真を 1 枚選んでください</p>
  {:else}
    {@const thumb = thumbnailFor(image.path, THUMB)}
    <div class="scroll">
      <!-- ヘッダー部: サムネイル（任意）・ファイル名・寸法・未保存の印・許可済みの印 -->
      <div class="head">
        {#if showThumbnail}
          {#if thumb}
            <img class="thumb" src="data:image/jpeg;base64,{thumb}" alt="" />
          {:else}
            <div class="thumb placeholder" aria-hidden="true"><Icon name="image" size={32} /></div>
          {/if}
        {/if}
        <div class="head-text">
          <p class="name">{image.name}</p>
          <p class="dims">{image.width}×{image.height}</p>
          {#if draft.isDirty}
            <p class="unsaved">未保存の変更があります</p>
          {/if}
          {#if canWrite}
            <p class="granted">書き込み許可済み</p>
          {/if}
        </div>
      </div>

      <!-- 節の外に置く。保存できない理由は、どの節を畳んでいても見える必要がある -->
      <div class="mismatch" aria-live="polite">
        <!-- 警告文字列自体をキーにしない。Rust が同一文言の警告を2つ返すと
             キー重複で Svelte が実行時エラーを投げる -->
        {#each draft.warnings as warning, index (index)}
          <p class="warning">{warning}</p>
        {/each}
        {#each draft.notices as notice, index (index)}
          <p class="warning">{notice}</p>
        {/each}
      </div>

      <!-- ★はマウスで押してもフォーカスを受けない（Rating.svelte）ので、押した欄も覚える -->
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="fields"
        bind:this={fields}
        onfocusin={rememberField}
        onpointerdown={rememberField}
      >
        <Section id="metadata.text" title="タイトルとコメント">
          <TextField
            bind:value={draft.values.title}
            label="タイトル"
            placeholder="未設定"
            disabled={locked}
          />
          <div class="sub">
            <TextField
              bind:value={draft.values.comment}
              label="コメント"
              multiline
              rows={4}
              placeholder="未設定"
              disabled={locked}
            />
          </div>
        </Section>

        <Section id="metadata.rating" title="レーティング">
          <Rating bind:value={draft.values.rating} disabled={locked} />
        </Section>
      </div>

      <!-- 撮影情報（読み取り専用。既定で閉） -->
      <Section id="metadata.exif" title="撮影情報">
        {#if exifRows.length === 0}
          <p class="empty">Exif がありません。</p>
        {:else}
          <dl>
            {#each exifRows as [key, value] (key)}
              <dt>{key}</dt>
              <dd>{value}</dd>
            {/each}
          </dl>
        {/if}
      </Section>
    </div>

    <!-- 連続して付けていく作業が主なので、次へ送りを主ボタンに置く（spec §5-2） -->
    <div class="action">
      <BlockerLine {blocker} onAction={onBlockerAction} />
      <div bind:this={nextButton}>
        <Button variant="filled" full disabled={!canGoNext} onclick={goNext}>
          {#if draft.saving && pressed === "saveAndNext"}
            保存しています…
          {:else}
            {draft.isDirty ? "保存して次の写真へ" : "次の写真へ"}
          {/if}
        </Button>
      </div>
      <Button variant="outlined" full disabled={!canSave} onclick={() => press("save", onSave)}>
        {draft.saving && pressed === "save" ? "保存しています…" : "保存"}
      </Button>
    </div>
  {/if}
</div>

<style>
  /* .panel / .scroll / .sub / .action は ConvertPanel と同じ骨格（spec §5-1）。
     .action だけはボタンを縦に 2 つ積むので下で上書きする */
  .panel {
    display: flex;
    flex-direction: column;
    height: 100%;
    /* モードの切替は 150ms のフェードのみ（spec §3-3） */
    animation: fade-in var(--md-sys-motion-duration-short) var(--md-sys-motion-easing-standard);
  }

  @keyframes fade-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-3);
  }

  .fields {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .sub {
    margin-top: var(--space-3);
  }

  .head {
    display: flex;
    gap: var(--space-3);
  }

  .empty-center {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    margin: 0;
    padding: var(--space-3);
    text-align: center;
    font: var(--md-sys-typescale-body-sm);
    color: var(--md-sys-color-on-surface-variant);
  }

  .granted {
    margin: var(--space-1) 0 0;
    font: var(--md-sys-typescale-body-sm);
    color: var(--md-sys-color-on-surface-variant);
  }

  .thumb {
    width: 64px;
    height: 80px;
    flex-shrink: 0;
    object-fit: cover;
    border-radius: var(--md-sys-shape-corner-sm);
    background: var(--md-sys-color-surface-container-high);
  }

  .placeholder {
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .head-text {
    min-width: 0;
  }

  .name {
    margin: 0;
    font: var(--md-sys-typescale-title-sm);
    overflow-wrap: anywhere;
  }

  .dims,
  .empty {
    margin: 0;
    font: var(--md-sys-typescale-body-sm);
    color: var(--md-sys-color-on-surface-variant);
  }

  .unsaved {
    margin: var(--space-1) 0 0;
    font: var(--md-sys-typescale-body-sm);
    color: var(--md-sys-color-caution);
  }

  .mismatch:empty {
    display: none;
  }

  .warning {
    margin: var(--space-2) 0 0;
    font: var(--md-sys-typescale-body-sm);
    color: var(--md-sys-color-on-surface-variant);
  }

  dl {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: var(--space-1) var(--space-3);
    margin: 0;
    font: var(--md-sys-typescale-body-sm);
  }

  dt {
    color: var(--md-sys-color-on-surface-variant);
  }

  dd {
    margin: 0;
    overflow-wrap: anywhere;
  }

  .action {
    flex-shrink: 0;
    padding: var(--space-3);
    border-top: 1px solid var(--md-sys-color-outline-variant);
    background: var(--md-sys-color-surface-container);
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
</style>
