<!--
  中央の列（変換・情報）の上端に置く 1 段のヘッダー（spec §2-4・§2-5）。
  一覧と 1 枚表示で共通に使うので `PhotoGrid` の子にはしない。

  左から: 表示の切り替え（`一覧 | 1 枚`）→ 枚数・選択枚数・全解除 → 右寄せで
  検索・並び順・向き・評価・サイズ（一覧のときだけ）→ 右パネルを畳んだときの理由の行と主ボタン。

  **狭いときに減らす順（D-15 に実測で 3 段目を足した）** は、(1) サイズのスライダーを隠す、
  (2) 検索欄をアイコンに畳む、(3) 検索・並び順・向き・評価をまとめて 1 つのアイコンに畳む
  （1100 の窓では (2) までだと入らない）。(2)(3) は `GridFilterBar.svelte` が持つ。
  閾値はヘッダーのうち右寄せの操作に使える幅（コンテナ `filters`。下の `.tools`）で切る。左右のパネルは
  ドラッグで変えられ、主ボタン群は右パネルを畳んだときだけ出るので、窓幅ではこの幅が決まらない。
  値の根拠は計画の実施メモ（Task 6）
-->
<script lang="ts">
  import type { Snippet } from "svelte";
  import Button from "../ui/Button.svelte";
  import SegmentedButton from "../ui/SegmentedButton.svelte";
  import Slider from "../ui/Slider.svelte";
  import BlockerLine from "../panels/BlockerLine.svelte";
  import type { Blocker, BlockerAction } from "../panels/blockers";

  type ViewMode = "grid" | "loupe";

  interface Props {
    viewMode: ViewMode;
    onViewModeChange: (next: ViewMode) => void;
    /** `1 枚` を押せるか（出す写真があるか） */
    loupeAvailable: boolean;
    /** フォルダー未選択のとき。絞り込みとサイズを止める（spec §4-2） */
    disabled: boolean;
    /** いま画面に出ている枚数（絞り込み後） */
    totalCount: number;
    /** フォルダーにある枚数。totalCount と違うときだけ「N / M 枚」に切り替える */
    unfilteredCount: number;
    selectedCount: number;
    /**
     * 選択済みだが絞り込みで画面に出ていない枚数。
     *
     * **これを出さないと「N 枚選択中」が嘘になる。** 絞り込みは表示だけを変えて
     * 選択には触らないので、変換されるのは隠れている分も含めた N 枚である
     */
    hiddenSelectedCount: number;
    selectionMode: "multi" | "single";
    onClearSelection: () => void;
    /** 絞り込みと並び順。状態は App が持つのでここへは snippet で届く */
    filters: Snippet;
    /** サムネイルの目標幅。持ち主は App（`PhotoGrid` へも渡す） */
    tileWidth: number;
    rightPanelCollapsed: boolean;
    /** 右パネルを畳んでいる間の主ボタン（spec §1-3） */
    primaryAction?: Snippet;
    /** 主ボタンが押せない理由。畳んでいる間だけ主ボタンの左に出す（spec §4-1） */
    blocker: Blocker | null;
    onBlockerAction: (action: BlockerAction) => void;
  }

  let {
    viewMode,
    onViewModeChange,
    loupeAvailable,
    disabled,
    totalCount,
    unfilteredCount,
    selectedCount,
    hiddenSelectedCount,
    selectionMode,
    onClearSelection,
    filters,
    tileWidth = $bindable(),
    rightPanelCollapsed,
    primaryAction,
    blocker,
    onBlockerAction,
  }: Props = $props();

  let viewOptions = $derived([
    { value: "grid" as const, label: "一覧" },
    { value: "loupe" as const, label: "1 枚", disabled: !loupeAvailable },
  ]);
</script>

<div class="grid-header" class:multi={selectionMode === "multi"} data-testid="grid-header">
  <div class="view" data-part="view">
    <SegmentedButton
      bind:value={() => viewMode, (next) => onViewModeChange(next)}
      label="表示"
      options={viewOptions}
    />
  </div>

  <div class="status" data-part="status">
    <!-- 絞り込み中は分母も出す。「3 枚」だけだとフォルダーが空なのか
         絞り込んだ結果なのか区別できない -->
    <span class="count" data-part="count">
      {#if unfilteredCount !== totalCount}{totalCount} / {unfilteredCount} 枚{:else}{totalCount} 枚{/if}
    </span>

    {#if selectionMode === "multi" && selectedCount > 0}
      <!-- 3,000 枚あれば選択中の写真は画面外に出る。✓ だけでは全容が分からないので
           ここに枚数と全解除を置く（spec §5-1） -->
      <span class="selected" data-part="selected">
        {selectedCount} 枚選択中{#if hiddenSelectedCount > 0}<span class="hidden-note"
            >（{hiddenSelectedCount} 枚は非表示）</span
          >{/if}
      </span>
      <span class="clear" data-part="clear"><Button variant="text" onclick={onClearSelection}>全解除</Button></span>
    {/if}
  </div>

  <!-- 右寄せの操作。**畳みの閾値はこの箱の幅で切る**（コンテナ `filters`）。
       幅は「ヘッダー − 切り替え − 枚数群 − 主ボタン」なので、主ボタンの有無も自動で効く -->
  <div class="tools">
    <div class="filters-area" data-part="filters">{@render filters()}</div>

    {#if viewMode === "grid"}
      <div class="size" data-part="size">
        <Slider bind:value={tileWidth} label="サイズ" min={96} max={512} step={8} suffix="px" {disabled} />
      </div>
    {/if}
  </div>

  {#if rightPanelCollapsed && primaryAction}
    <div class="primary" data-part="primary">
      <BlockerLine {blocker} onAction={onBlockerAction} />
      {@render primaryAction()}
    </div>
  {/if}
</div>

<style>
  /**
   * **1 段の flex。** 部品は縮ませない（`flex: none`）── 縮めると中身が潰れても
   * `scrollWidth` に現れない（memory: overflow-tests-miss-flex-shrink）。
   * 空きは `.tools` が全部受け取り、足りなければ `.tools` の中で部品を畳む（D-15）
   */
  .grid-header {
    /* 検索のポップオーバーを下の一覧より上に出す */
    position: relative;
    z-index: 1;
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    border-bottom: 1px solid var(--md-sys-color-outline-variant);
    background: var(--md-sys-color-surface);
    font: var(--md-sys-typescale-body-sm);
    color: var(--md-sys-color-on-surface-variant);
    /* 桁が変わったり選択枚数が出たりしても行を増やさない */
    white-space: nowrap;
  }

  .view,
  .primary {
    flex: none;
  }

  .status,
  .primary {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .status {
    flex: none;
  }

  /*
   * **変換モードでは枚数群の幅を予約する。** 予約しないと、写真を選ぶ・検索で選択が隠れる
   * たびに枚数群が伸び、右の `.tools` が縮んで畳みの段が変わる ── 検索欄に打っている途中で
   * 欄が畳まれて入力が途切れる（実測: 選択 0→1 枚で +148px、隠れた注記で さらに +118px）。
   * 予約は「1 枚選んだ状態」の実測 184px に余裕を足した値。超えた分は選択枚数の文を省略記号で切る。
   * 縮めてよい（`flex-shrink: 1`）のは、`.tools` が最小（アイコン 1 つ）まで畳んでも入らない
   * ときだけ ── `.tools` の基準幅は 0 なので、それまでは空きを `.tools` が受け取る
   */
  .multi .status {
    flex: 0 1 200px;
    min-width: 0;
  }

  .count,
  .clear {
    flex: none;
  }

  .selected {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--md-sys-color-primary);
  }

  /* 主張は控えめに。選択枚数そのものより一段落とす */
  .hidden-note {
    color: var(--md-sys-color-on-surface-variant);
  }

  .tools {
    container: filters / inline-size;
    flex: 1 1 0;
    /* 全部畳んだときのアイコン 1 つ分。これより狭くはしない */
    min-width: 40px;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-3);
  }

  .filters-area,
  .size {
    flex: none;
  }

  /* 部品固有の寸法。ラベルと値（`サイズ 200px`）が 1 行に収まる幅 */
  .size {
    width: 120px;
  }

  /* D-15 の 1 段目: サイズのスライダーを隠す。
     閾値 = 絞り込み群の自然幅 566px ＋ 間 12px ＋ スライダー 120px ＋ 余裕 16px（実測。計画の実施メモ Task 6） */
  @container filters (max-width: 713.98px) {
    .size {
      display: none;
    }
  }
</style>
