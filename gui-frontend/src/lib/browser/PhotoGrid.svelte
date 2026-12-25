<script lang="ts">
  import { tick, untrack } from "svelte";
  import Icon from "../ui/Icon.svelte";
  import {
    computeGridMetrics,
    computeVisibleRange,
    rovingTileIndex,
    scrollTopKeepingAnchor,
    scrollTopToReveal,
    tileLabel,
    tilePosition,
    type GridMetrics,
  } from "./gridMetrics";
  import type { RequestKind } from "./requestQueue";
  import type { ImageEntry } from "../types";

  interface Props {
    /** 絞り込み・並び替えの済んだ一覧。**順序を決めるのは App の `$derived` だけ** */
    images: ImageEntry[];
    /**
     * タイルの目標幅。既定 200px は「サムネイルが小さい」への回答（spec §4-1）。
     * 持ち主は App ── スライダーは `PhotoGrid` の外のヘッダー（`GridHeader`）にある
     */
    tileWidth: number;
    /** multi: 変換モード（複数チェック） / single: メタデータモード（単一フォーカス） */
    selectionMode: "multi" | "single";
    selectedPaths: Set<string>;
    focusedPath: string | null;
    thumbnailFor: (path: string, size: number) => string | undefined;
    onRequestThumbnail: (path: string, size: number, kind: RequestKind, index: number) => void;
    onVisibleRangeChange: (start: number, end: number) => void;
    onToggleSelect: (image: ImageEntry) => void;
    /** Shift を押しながらのクリックと Space。最後に触った写真からここまでを選ぶ */
    onSelectRange: (image: ImageEntry) => void;
    onFocus: (image: ImageEntry) => void;
    /** 未保存の変更があるメタデータの編集対象 */
    unsavedPath: string | null;
    /**
     * スクロール位置。**親が持つ**（spec §3-2「モードの切替では破棄しない
     * ── スクロール位置も保つ」）。フレームモードでは PhotoGrid 自体が
     * unmount されるので、内部 state のままだと戻ったときに先頭へ飛ぶ。
     */
    scrollTop: number;
    /** 1 枚表示へ切り替える（Enter とダブルクリック。spec §2） */
    onOpenLoupe: (image: ImageEntry) => void;
    /**
     * 1 枚表示から戻ったときに可視範囲へ入れる写真（spec §2-4）。
     * 幅と高さが測れてから一度だけ `revealPath` し、`onRevealDone` で親に下ろさせる
     */
    pendingReveal: string | null;
    onRevealDone: () => void;
  }

  let {
    images,
    tileWidth,
    selectionMode,
    selectedPaths,
    focusedPath,
    thumbnailFor,
    onRequestThumbnail,
    onVisibleRangeChange,
    onToggleSelect,
    onSelectRange,
    onFocus,
    unsavedPath,
    scrollTop = $bindable(),
    onOpenLoupe,
    pendingReveal,
    onRevealDone,
  }: Props = $props();

  /** スクロールする箱。一覧の高さは持たない */
  let scroller: HTMLDivElement | undefined = $state();
  /** role="listbox" の箱。一覧全体の高さはこちらに付く */
  let listbox: HTMLDivElement | undefined = $state();
  let containerWidth = $state(0);
  let viewportHeight = $state(0);

  // mount 時に親が持っている位置へ戻す。以降は onscroll が親へ書き戻す。
  //
  // **`$effect.pre` にしてあるのは、state だけを書く経路の受け皿だから。**
  // 一覧の高さの更新（render effect）より後に回すと、一覧が縮んだ総高で
  // ブラウザーがクランプした値が scroll イベント経由で onscroll から書き戻され、
  // 親が書いた位置が DOM へ届く前に潰れる。一覧が縮む turn は実在する
  // （★で絞り込み中に「保存して次の写真へ」→ `revealPath` の doc を見よ）。
  // `revealPath` / `scrollToTop` 自身は DOM も同じ turn で書くのでこの行に頼らないが、
  // 「state だけ書けば DOM も追う」を期待する経路が増えたときはここが最後の砦になる
  $effect.pre(() => {
    if (scroller && scroller.scrollTop !== scrollTop) scroller.scrollTop = scrollTop;
  });

  // 1 枚表示から戻ったときの reveal（spec §2-4）。一度だけ行い、すぐに親へ下ろさせる。
  //
  // **幅と高さがどちらも測れてから。** 幅は `bind:clientWidth` が後から入れるので、mount 直後は
  // 0 のことがあり、そのまま計算すると 1 列として誤った位置を書いて `gridScrollTop` の復元を上書きする。
  // **書くのは新しい列数で一覧の高さが描き直された後。** 高さが伸びる前に `scrollTop` を書くと、
  // ブラウザーが今の（短い）高さでクランプして狙った位置に届かない。`$effect`（`$effect.pre` ではない）
  // にしても、幅が入った同じフラッシュの中ではまだ DOM が古いことを実測した
  // （`scrollHeight` 79,185px のまま。要る高さは約 23 万 px）。`tick()` で描き直しを待ってから書く
  $effect(() => {
    const path = pendingReveal;
    if (path === null || containerWidth <= 0 || viewportHeight <= 0) return;
    untrack(onRevealDone);
    void tick().then(async () => {
      revealPath(path);
      // reveal で描き直されたタイルへ、フォーカスが行き場を失っていたら戻す。
      // 1 枚表示の本体にあったフォーカスは、それが消えた時点で body へ落ちている。
      // 他の要素が持っているなら奪わない
      await tick();
      const active = document.activeElement;
      if (active !== null && active !== document.body) return;
      scroller
        ?.querySelector<HTMLElement>(`[data-index="${rovingIndex}"]`)
        ?.focus({ preventScroll: true });
    });
  });

  let metrics = $derived(computeGridMetrics(containerWidth, tileWidth, images.length));

  /**
   * 列数か行の高さが変わったら（ウィンドウ幅・パネルの開閉・サイズのスライダー）、
   * 先頭に見えていた写真を先頭に保つ。`scrollTop` は px なので、何もしなければ
   * 列数が変わった瞬間に別の写真が先頭に来る。
   *
   * **幅が測れる前の寸法は基準にしない。** mount 直後は幅 0（1 列扱い）で、そこから
   * 実際の幅へ変わるのを「列数の変化」と見ると、親から復元した位置を書き換えてしまう。
   *
   * DOM へは一覧の高さが描き直された後（`tick()`）にも書く。列が減ると総高が伸びるが、
   * 伸びる前に書くとブラウザーが今の高さでクランプして狙いに届かない
   * （`pendingReveal` の `$effect` と同じ理由）
   */
  let laidOut: GridMetrics | null = null;
  $effect.pre(() => {
    const next = metrics;
    if (containerWidth <= 0) return;
    const previous = laidOut;
    laidOut = next;
    if (
      previous === null ||
      (previous.columns === next.columns && previous.rowHeight === next.rowHeight)
    ) {
      return;
    }
    const target = scrollTopKeepingAnchor(
      previous,
      next,
      untrack(() => scrollTop),
    );
    scrollTop = target;
    void tick().then(() => {
      if (scroller && scroller.scrollTop !== target) scroller.scrollTop = target;
    });
  });
  let range = $derived(computeVisibleRange(metrics, scrollTop, viewportHeight, images.length));
  let visible = $derived(
    range.endIndex < range.startIndex ? [] : images.slice(range.startIndex, range.endIndex + 1),
  );

  let focusedIndex = $derived(
    focusedPath === null ? -1 : images.findIndex((img) => img.path === focusedPath),
  );

  /** roving tabindex。見えている 1 枚だけ tabindex="0"（規則は `rovingTileIndex`） */
  let rovingIndex = $derived(rovingTileIndex(metrics, focusedIndex, scrollTop, viewportHeight));

  // 可視範囲が変わるたびにキューへ通知する。可視範囲の持ち主はグリッド側
  // であり、キューがスクロール状態を二重に持つ理由が無い（spec §4-2）
  $effect(() => {
    onVisibleRangeChange(range.startIndex, range.endIndex);
  });

  // 描いているタイルの分だけ要求する。仮想スクロールが可視範囲を持っているので
  // IntersectionObserver は要らない
  $effect(() => {
    const size = metrics.thumbnailSize;
    const start = range.startIndex;
    visible.forEach((image, offset) => {
      onRequestThumbnail(image.path, size, "discardable", start + offset);
    });
  });

  /**
   * グリッド内にフォーカスがあったかを、**DOM が入れ替わる前に**捕まえる。
   *
   * 仮想化でフォーカス中のタイルが取り除かれると、その瞬間に
   * `document.activeElement` は `body` に落ちる。`$effect`（DOM 更新の後）で
   * 見ても「元からグリッドの外にあった」と区別できないため、
   * 退避の判断ができない。`$effect.pre` は DOM 更新の前に走る。
   */
  let focusInside = false;
  $effect.pre(() => {
    void range.startIndex;
    void range.endIndex;
    void rovingIndex;
    const active = document.activeElement;
    focusInside = active instanceof HTMLElement && !!scroller?.contains(active);
  });

  /**
   * roving tabindex の実体（spec §4-1）。**tabindex の出し分けだけでは
   * DOM のフォーカスは動かない**ので、ここで実際に移す。
   *
   * - グリッド内にフォーカスがあったときだけ動かす（外にあるなら奪わない）
   * - `rovingIndex` のタイルが描画範囲にあればそこへ移す
   * - 仮想化で消えていればコンテナへ退避させる（＝従来の退避処理）
   *
   * 退避と移動を別々の `$effect` に分けると、同じ 1 回の範囲変化に対して
   * 両方が走って互いのフォーカスを奪い合うので、1 本にまとめる。
   */
  $effect(() => {
    const target = rovingIndex;
    // 範囲が動いてもタイルの入れ替わりを拾えるよう、明示的に依存させる
    void range.startIndex;
    void range.endIndex;
    if (!scroller || !focusInside) return;
    const tile = scroller.querySelector<HTMLElement>(`[data-index="${target}"]`);
    if (tile) {
      // preventScroll: スクロール位置は scrollIndexIntoView が決める。
      // ブラウザ既定のスクロールが入ると仮想化の行位置と食い違う
      if (tile !== document.activeElement) tile.focus({ preventScroll: true });
    } else if (listbox && document.activeElement !== listbox) {
      listbox.focus();
    }
  });

  function activate(image: ImageEntry, extend: boolean) {
    if (selectionMode === "multi") {
      // 選択のトグル ＋ focusedPath の移動を同時に行う（spec §3-2）
      if (extend) onSelectRange(image);
      else onToggleSelect(image);
    } else {
      onFocus(image);
    }
  }

  function moveFocus(delta: number) {
    if (images.length === 0) return;
    // 枠の見えている写真から動かす。スクロールで離れた後に、触った写真の位置へ引き戻さない
    const next = Math.min(images.length - 1, Math.max(0, rovingIndex + delta));
    onFocus(images[next]);
    scrollIndexIntoView(next);
  }

  // state も同じ turn で揃える。`onscroll` を待つと、その間は枠（`rovingIndex`）が
  // 古い位置で決まり、続けて押したキーが別の写真から数え始める
  function scrollIndexIntoView(index: number) {
    if (!scroller || metrics.rowHeight <= 0) return;
    scroller.scrollTop = scrollTopToReveal(metrics, index, scroller.scrollTop, viewportHeight);
    scrollTop = scroller.scrollTop;
  }

  /** PageUp / PageDown で動く枚数。画面に収まる行の数だけ進む */
  function pageStep(): number {
    return metrics.columns * Math.max(1, Math.floor(viewportHeight / metrics.rowHeight));
  }

  /**
   * 指定の 1 枚を可視範囲へ入れる。呼ぶのは「保存して次の写真へ」と、1 枚表示から戻ったとき（`pendingReveal`）だけ
   * （`focusedPath` の変化を見て自動でスクロールする案は退けた ──
   * 利用者自身のクリックでも動いてしまい、クリックした位置がずれる）。
   *
   * **state と DOM を同じ turn で揃える**（`scrollToTop` / `scrollIndexIntoView` と同じ規則）。
   * この経路は「一覧が縮む turn」と重なる ── `handleSaveMetadata`（`App.svelte`）は
   * 保存した 1 枚の `rating` をその場で書き換えるので、★で絞り込み中なら
   * **保存した写真自身が絞り込みから外れて一覧が 1 枚縮む**。
   * 「未評価だけ」で絞り込んで★を付けながら送る選別作業では毎回必ず起きる。
   * state だけを書くと、一覧の高さが縮んだ瞬間にブラウザーが `scrollTop` を新しい末尾へ
   * クランプし、その `scroll` を `onscroll` が書き戻して最大 1 行分ずれる
   */
  export function revealPath(path: string) {
    const index = images.findIndex((image) => image.path === path);
    if (index < 0) return;
    const next = scrollTopToReveal(metrics, index, scrollTop, viewportHeight);
    scrollTop = next;
    if (scroller) scroller.scrollTop = next;
  }

  /**
   * 先頭へ戻す。呼ぶのは App の「絞り込みと並び順が変わったら先頭へ戻す」だけ。
   *
   * **`scrollTop` への代入だけでは足りず、`scroller` も同じ turn で 0 にする。**
   * 一覧が短くなると高さが縮み、その瞬間にブラウザーが `scrollTop` を
   * 新しい末尾へクランプして `scroll` イベントを撒く。`onscroll` がそれを
   * 書き戻すと、親が state に書いた 0 は DOM へ届く前に消える
   * （実測: 全体 e2e の約半分で「絞り込んだ結果の末尾」が出たまま固定された。
   * `$effect.pre` に寄せてもこの順は保証できない ── 親の書き込みで初めて
   * dirty になった pre effect は、高さの更新より後のフラッシュへ回されうる）。
   * 高さが縮む前にここで DOM を 0 にしておけば、クランプ自体が起きない
   */
  export function scrollToTop() {
    scrollTop = 0;
    if (scroller) scroller.scrollTop = 0;
  }

  function handleKeydown(event: KeyboardEvent) {
    // Space と Enter は、フォーカスの枠が見えているタイルに効かせる。写真に触る前や、
    // 触った写真が画面の外へ出た後は、枠は `focusedIndex` と別のタイルにある
    const tile = (event.target as HTMLElement).closest<HTMLElement>("[data-index]");
    const index = tile ? Number(tile.dataset.index) : rovingIndex;
    const current = images[index] ?? null;
    switch (event.key) {
      case "ArrowRight":
        event.preventDefault();
        moveFocus(1);
        break;
      case "ArrowLeft":
        event.preventDefault();
        moveFocus(-1);
        break;
      case "ArrowDown":
        event.preventDefault();
        moveFocus(metrics.columns);
        break;
      case "ArrowUp":
        event.preventDefault();
        moveFocus(-metrics.columns);
        break;
      // 既定の動作に任せると、写真だけが流れて枠が置いていかれる
      case "PageDown":
        event.preventDefault();
        moveFocus(pageStep());
        break;
      case "PageUp":
        event.preventDefault();
        moveFocus(-pageStep());
        break;
      case "Home":
        event.preventDefault();
        moveFocus(-images.length);
        break;
      case "End":
        event.preventDefault();
        moveFocus(images.length);
        break;
      case " ":
        // Space はクリックと同じ（spec §4-1）
        event.preventDefault();
        if (current) activate(current, event.shiftKey);
        break;
      case "Enter":
        // Enter は 1 枚表示（spec §2）
        event.preventDefault();
        if (current) onOpenLoupe(current);
        break;
    }
  }

  function isSelected(image: ImageEntry): boolean {
    return selectionMode === "multi" ? selectedPaths.has(image.path) : focusedPath === image.path;
  }
</script>

<div class="photo-grid">
  <!-- **スクロールする箱と listbox を分ける。** 一覧全体の高さは内側の listbox が持ち、
       スクロールと可視高は外側の箱が持つ。高さを持つ要素の clientHeight を bind しては
       ならない ── 測る対象と変える対象が同じになり、描画範囲と高さが互いを動かして振動する。
       spec §4-1 の「スペーサー要素を listbox の直接の子にしてはならない」も
       これで満たされている（listbox の子は option だけ）。

       **タイルは 1 枚ずつ絶対位置に置く。CSS の grid に並べさせない。**
       出荷先の WebKitGTK（2.54）は、grid の先頭に行を足した直後の 1 フレームだけ、残りのタイルを
       1 行下に置く。スクロールで描画範囲が入れ替わるたびに写真が跳ねてちらつく
       （実測: 420 フレーム中 44。余白を transform に替えても、grid-area で行と列を
       明示しても残り、絶対位置で 0 になった）。Chromium では起きないので e2e は検知できない -->
  <div
    class="scroller"
    bind:this={scroller}
    bind:clientHeight={viewportHeight}
    onscroll={(e) => (scrollTop = e.currentTarget.scrollTop)}
  >
    <div
      class="grid"
      role="listbox"
      aria-label="写真"
      aria-multiselectable={selectionMode === "multi"}
      tabindex="-1"
      bind:this={listbox}
      bind:clientWidth={containerWidth}
      onkeydown={handleKeydown}
      style:height="{metrics.contentHeight}px"
    >
      {#each visible as image, offset (image.path)}
        {@const index = range.startIndex + offset}
        {@const position = tilePosition(metrics, index)}
        {@const thumb = thumbnailFor(image.path, metrics.thumbnailSize)}
        {@const stars = image.rating}
        {@const unsaved = unsavedPath === image.path}
        <!-- キーボードは listbox（親）側の onkeydown が composite widget として
             一括で受ける。ARIA の listbox/option ではそれが正しい形で、
             option ごとに handler を重ねると同じキーが二重に走る。
             svelte は role="option" を対話的と見なさないので誤検出になる -->
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div
          class="tile state-layer"
          class:selected={isSelected(image)}
          class:focused={focusedPath === image.path}
          role="option"
          aria-selected={isSelected(image)}
          aria-setsize={images.length}
          aria-posinset={index + 1}
          aria-label={tileLabel(image.name, stars, unsaved)}
          tabindex={index === rovingIndex ? 0 : -1}
          data-index={index}
          style:top="{position.top}px"
          style:left="{position.left}px"
          style:width="{metrics.tileWidth}px"
          style:height="{metrics.tileHeight}px"
          onclick={(e) => {
            // tabindex="-1" の要素はクリックでフォーカスされるが、エンジンによって
            // 挙動が違う（出荷先は WebKitGTK）。上の $effect が「グリッド内に
            // フォーカスがある」を前提にしているので、ここで確実に入れておく
            e.currentTarget.focus({ preventScroll: true });
            activate(image, e.shiftKey);
          }}
          ondblclick={(e) => {
            e.preventDefault();
            onOpenLoupe(image);
          }}
        >
          <div class="thumb">
            {#if thumb}
              <img src="data:image/jpeg;base64,{thumb}" alt="" />
            {:else}
              <div class="placeholder" aria-hidden="true"><Icon name="image" size={32} /></div>
            {/if}
            {#if selectionMode === "multi" && selectedPaths.has(image.path)}
              <span class="check" aria-hidden="true"><Icon name="check" size={14} /></span>
            {/if}
          </div>
          <span class="filename">{image.name}</span>
          <!-- ★と未保存の印の行。**どちらも無くても場所を取る**（gridMetrics.ts の LABEL_LINE） -->
          <span class="marks" aria-hidden="true">
            {#if unsaved}
              <span class="unsaved-mark" title="未保存の変更があります">●</span>
            {/if}
            {#if stars}
              <span class="stars">{"★".repeat(stars)}</span>
            {/if}
          </span>
        </div>
      {/each}
    </div>
  </div>
</div>

<style>
  /* 親（App の `.browser`）は縦の flex で、上にヘッダーが載る。残りの高さを取る */
  .photo-grid {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
    overflow: hidden;
    background: var(--md-sys-color-surface);
  }

  /* スクロールする箱。**ここに padding を付けないこと**（上のコメント） */
  .scroller {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    /* ブラウザーのスクロールアンカリングを切る。タイルが入れ替わるたびに
       ブラウザーが独自に scrollTop を補正し、行位置の計算と食い違う
       （位置を保つのは PhotoGrid の $effect.pre が受け持つ） */
    overflow-anchor: none;
  }

  .grid {
    position: relative;
    /* Shift+クリックの範囲選択で、ファイル名の文字まで反転させない */
    user-select: none;
    -webkit-user-select: none;
  }

  /* 位置と大きさは gridMetrics.ts が決める（中身の高さに任せない） */
  .tile {
    position: absolute;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-1);
    padding: var(--space-1);
    border-radius: var(--md-sys-shape-corner-sm);
    cursor: pointer;
    color: var(--md-sys-color-on-surface);
    /* 選択とフォーカスの枠がタイル幅を変えないよう、常に同じ太さの枠を持つ。
       枠・padding・gap は gridMetrics.ts の TILE_INSET / TILE_INNER_GAP と同じ値であること */
    border: 2px solid transparent;
    min-height: 0;
    overflow: hidden;
  }

  /* 最後に触った写真。変換では、選択を外した写真や見ただけの写真にも付くので、
     選択と違う色にする。情報では触った写真＝選択なので、下の選択の色になる（spec §4-3） */
  .tile.focused {
    border-color: var(--md-sys-color-outline);
    box-shadow: var(--md-sys-elevation-shadow-2);
  }

  .tile.selected {
    border-color: var(--md-sys-color-primary);
  }

  /* 高さは行の残り（JS が 4:5 になるよう行の高さを決めている） */
  .thumb {
    position: relative;
    flex: 1 1 0;
    min-height: 0;
    width: 100%;
    overflow: hidden;
    border-radius: var(--shape-thumb);
    background: var(--md-sys-color-surface-container-high);
  }

  .thumb img {
    width: 100%;
    height: 100%;
    object-fit: contain;
  }

  .placeholder {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 100%;
    height: 100%;
    color: var(--md-sys-color-on-surface-variant);
    font-size: 24px;
  }

  /* サムネイルの選択チェックは PhotoGrid のローカル実装（spec §2）。
     写真の上に乗る円形マークで、汎用の部品にする理由が無い */
  .check {
    position: absolute;
    top: var(--space-1);
    right: var(--space-1);
    display: flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    border-radius: var(--md-sys-shape-corner-full);
    background: var(--md-sys-color-primary);
    color: var(--md-sys-color-on-primary);
    font: var(--md-sys-typescale-body-sm);
    font-weight: 700;
  }

  /* 2 行とも高さは gridMetrics.ts の LABEL_LINE */
  .filename,
  .marks {
    flex: none;
    height: 16px;
    line-height: 16px;
  }

  .marks {
    display: flex;
    gap: var(--space-1);
  }

  .filename {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font: var(--md-sys-typescale-body-sm);
    color: var(--md-sys-color-on-surface-variant);
  }

  .stars {
    color: var(--md-sys-color-rating);
    font: var(--md-sys-typescale-body-sm);
  }

  .unsaved-mark {
    color: var(--md-sys-color-caution);
  }
</style>
