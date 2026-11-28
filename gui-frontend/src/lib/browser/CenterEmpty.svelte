<!--
  中央（変換・情報）の空の状態（spec §4-2）。ヘッダーは出したまま、その下の一覧の場所に出す。
  文言は呼ぶ側（App）が条件ごとに渡す。
-->
<script lang="ts">
  interface Props {
    title: string;
    /** 次の一手の説明（フォルダー未選択のときの「左の一覧から…」など） */
    detail?: string;
  }

  let { title, detail }: Props = $props();
</script>

<div class="center-empty">
  <p class="title">{title}</p>
  {#if detail}<p class="detail">{detail}</p>{/if}
</div>

<style>
  .center-empty {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    padding: var(--space-5);
    text-align: center;
    background: var(--md-sys-color-surface);
  }

  p {
    margin: 0;
  }

  .title {
    font: var(--md-sys-typescale-title-md);
    color: var(--md-sys-color-on-surface);
  }

  .detail {
    font: var(--md-sys-typescale-body-md);
    color: var(--md-sys-color-on-surface-variant);
  }
</style>
