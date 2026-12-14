<!--
  グリッドの絞り込みと並び順の操作。

  状態そのものは `App.svelte` が持つ。ここに持たせられない ── 一覧の順序は
  情報モードの「次の写真」・サムネイル要求・変換対象の 3 箇所が同じ配列を
  index で参照する前提なので、決めるのは App の `$derived` 1 箇所だけである
  （`gridFilter.ts` のモジュールコメント）。

  **1 段のヘッダーに載せるので、見出しは値の中に入れる**（`並び順: 名前`・`評価: すべて`。
  検索はプレースホルダーの `ファイル名`）。可視ラベルは見た目だけ隠し、アクセシブルな名前
  （`検索` / `並び順` / `評価`）は保つ。
-->
<script lang="ts">
  import { tick } from "svelte";
  import TextField from "../ui/TextField.svelte";
  import Select from "../ui/Select.svelte";
  import IconButton from "../ui/IconButton.svelte";
  import {
    DEFAULT_RATING_PRESET,
    RATING_PRESETS,
    SORT_LABELS,
    type GridSort,
    type RatingPresetId,
    type SortKey,
  } from "./gridFilter";

  interface Props {
    query: string;
    /**
     * 並び順。**`bind:` ではなくプロパティを直接書き換える**
     * （`$state` のプロキシなので親まで届く）。ConvertPanel の config と同じ扱い
     */
    sort: GridSort;
    /** ★の絞り込み。7 択の id。対応表は `gridFilter.ts` が持つ */
    ratingPreset: RatingPresetId;
    /** フォルダー未選択のとき（spec §4-2）。並べる写真が無いので操作を全部止める */
    disabled?: boolean;
  }

  let {
    query = $bindable(),
    sort = $bindable(),
    ratingPreset = $bindable(),
    disabled = false,
  }: Props = $props();

  const SORT_OPTIONS = (Object.keys(SORT_LABELS) as SortKey[]).map((value) => ({
    value,
    label: `並び順: ${SORT_LABELS[value]}`,
  }));

  // **対応表を写さない。** ラベルも値も `gridFilter.ts` の 1 箇所から取る
  const RATING_OPTIONS = RATING_PRESETS.map((preset) => ({
    value: preset.id,
    label: `評価: ${preset.label}`,
  }));

  // 日時は「新しい順」から見たいが名前は A→Z から見たい。キーを変えたときの
  // 向きの既定をここで揃える（利用者が明示的に反転させた向きは、そのキーに
  // 留まっている限り保つ）
  function handleKeyChange() {
    sort.desc = sort.key !== "name";
  }

  /**
   * 狭いヘッダーでの畳み（D-15 の 2 段目と、実測で足した 3 段目）。
   *
   * - 2 段目: 検索欄をアイコンに畳み、押すとポップオーバーで出す
   * - 3 段目: 検索・並び順・向き・評価をまとめて 1 つのアイコンに畳む
   *
   * どの段かは CSS のコンテナクエリ（コンテナ `filters`。`GridHeader.svelte` の `.tools`）が決め、
   * ここが持つのはポップオーバーの開閉だけ。**入力欄と選択欄は 1 組だけ持ち、畳んだときは
   * 置き場所を変える** ── 2 組持つと `getByLabel("検索")` が 2 件に一致し、片方への入力が
   * もう片方に映らない
   */
  let searchOpen = $state(false);
  let allOpen = $state(false);
  let root: HTMLDivElement | undefined = $state();

  /** 絞り込みが掛かっているか。畳んだアイコンを押下状態にして「掛かっている」ことを見せる */
  let filtering = $derived(query !== "" || ratingPreset !== DEFAULT_RATING_PRESET);

  async function focusSearch() {
    await tick();
    root?.querySelector<HTMLInputElement>(".search input")?.focus();
  }

  function toggleSearch() {
    searchOpen = !searchOpen;
    if (searchOpen) void focusSearch();
  }

  function toggleAll() {
    allOpen = !allOpen;
    if (allOpen) void focusSearch();
  }

  // Esc で閉じ、開いたボタンへフォーカスを戻す（ポップオーバーの中に取り残さない）
  function handleKeydown(event: KeyboardEvent) {
    if (event.key !== "Escape" || !(searchOpen || allOpen)) return;
    const toggle = root?.querySelector<HTMLElement>(
      allOpen ? ".all-toggle button" : ".search-toggle button",
    );
    searchOpen = false;
    allOpen = false;
    toggle?.focus();
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="filters" bind:this={root} onkeydown={handleKeydown}>
  <!-- 名前に「検索」「並び順」「評価」を含めない。`getByLabel` は部分一致なので、
       入力欄・選択欄とこのボタンの 2 件に一致する -->
  <span class="all-toggle" data-part="filters-toggle">
    <IconButton
      label="絞り込みと並べ替え"
      icon="filter"
      toggle
      pressed={filtering}
      {disabled}
      onclick={toggleAll}
    />
  </span>
  <span class="search-toggle" data-part="search-toggle">
    <IconButton
      label="ファイル名で絞り込む"
      icon="search"
      toggle
      pressed={query !== ""}
      {disabled}
      onclick={toggleSearch}
    />
  </span>
  <div class="fields" class:open={allOpen}>
    <div class="search" class:open={searchOpen} data-part="search">
      <TextField label="検索" labelHidden bind:value={query} placeholder="ファイル名" {disabled} />
    </div>
    <!-- data-part は e2e が部品ごとの実幅を測る目印（GridHeader と同じ） -->
    <div class="rest">
      <span data-part="sort">
        <Select
          label="並び順"
          labelHidden
          bind:value={sort.key}
          options={SORT_OPTIONS}
          onchange={handleKeyChange}
          {disabled}
        />
      </span>
      <span data-part="direction">
        <IconButton
          label={sort.desc ? "降順（クリックで昇順）" : "昇順（クリックで降順）"}
          icon={sort.desc ? "arrow-down" : "arrow-up"}
          toggle
          pressed={sort.desc}
          {disabled}
          onclick={() => (sort.desc = !sort.desc)}
        />
      </span>
      <span data-part="rating">
        <Select
          label="評価"
          labelHidden
          bind:value={ratingPreset}
          options={RATING_OPTIONS}
          {disabled}
        />
      </span>
    </div>
  </div>
</div>

<style>
  .filters {
    /* ポップオーバーの位置の基準 */
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .fields,
  .rest,
  .rest > span {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  /* 検索欄の幅は部品固有の寸法。選択肢の文言で幅が決まる Select と違い、
     input の内在幅は文字の大きさ次第で揺れるので固定する */
  .search {
    width: 168px;
  }

  .all-toggle,
  .search-toggle {
    display: none;
  }

  /*
   * 閾値は「その段で出ている部品の自然幅の和 ＋ 余裕 16px」（実測。計画の実施メモ Task 6）:
   *   検索 168 ＋ 並び順 132 ＋ 向き 40 ＋ 評価 202 ＋ 間 8×3 = 566 → 582
   *   検索アイコン 40 ＋ 並び順・向き・評価 ＋ 間 = 438 → 454
   * `@container` の条件に CSS 変数は使えないので数値で書く。
   * サイズのスライダー（1 段目）の閾値は `GridHeader.svelte` にある
   */
  @container filters (max-width: 581.98px) {
    .search-toggle {
      display: block;
    }

    .search {
      display: none;
      position: absolute;
      top: calc(100% + var(--space-3));
      right: 0;
      width: 240px;
      padding: var(--space-2);
      border: 1px solid var(--md-sys-color-outline-variant);
      border-radius: var(--shape-control);
      background: var(--md-sys-color-surface-container-high);
      box-shadow: var(--md-sys-elevation-shadow-2);
    }

    /* **`:focus-within` でも出したままにする。** 打っている途中に枚数群が伸びて
       （検索で選択が隠れ、注記が出る）この段へ移ると、入力欄が消えてフォーカスと入力が
       途切れる。同じ要素なので、フォーカスを保ったままポップオーバーへ移るだけで済む */
    .search.open,
    .search:focus-within {
      display: block;
    }
  }

  @container filters (max-width: 453.98px) {
    .search-toggle {
      display: none;
    }

    .all-toggle {
      display: block;
    }

    .fields {
      display: none;
      position: absolute;
      top: calc(100% + var(--space-3));
      right: 0;
      flex-direction: column;
      align-items: stretch;
      padding: var(--space-2);
      border: 1px solid var(--md-sys-color-outline-variant);
      border-radius: var(--shape-control);
      background: var(--md-sys-color-surface-container-high);
      box-shadow: var(--md-sys-elevation-shadow-2);
    }

    /* 2 段目と同じ理由で、中にフォーカスがある間は出したままにする */
    .fields.open,
    .fields:focus-within {
      display: flex;
    }

    /* 3 段目では検索欄もまとめたポップオーバーの中に普通に並べる */
    .search,
    .search.open {
      display: block;
      position: static;
      width: auto;
      padding: 0;
      border: none;
      background: none;
      box-shadow: none;
    }
  }
</style>
