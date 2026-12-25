<script lang="ts">
  import Button from "../ui/Button.svelte";
  import type { SortPlan } from "../types";
  import { keepReasonLabel, listSummary } from "./sortLabels";

  interface Props {
    plan: SortPlan | null;
    registered: boolean;
    /** 登録したフォルダーが今は見つからない */
    missing: boolean;
    loading: boolean;
    /** 計画を立てられなかった理由 */
    error: string | null;
    onRefresh: () => void;
  }

  let { plan, registered, missing, loading, error, onRefresh }: Props = $props();
</script>

<div class="list">
  <header>
    <p class="summary">
      {#if plan}
        {@const s = listSummary(plan)}
        {s.total} 件 · 移す {s.move} · 残す {s.keep} · 上書き
        <span class="caution">{s.overwrite}</span>
      {/if}
    </p>
    <Button variant="outlined" disabled={!registered || loading} onclick={onRefresh}>
      読み直す
    </Button>
  </header>

  {#if plan && plan.orphan_jpegs.length > 0}
    <details class="orphans">
      <summary>
        JPEG XL の無い JPEG が {plan.orphan_jpegs.length} 枚あります。動かさずに受け箱に残します
      </summary>
      <ul>
        {#each plan.orphan_jpegs as name, i (i)}
          <li>{name}</li>
        {/each}
      </ul>
    </details>
  {/if}

  <div class="scroll">
    {#if !registered}
      <p class="empty">受け箱とルートを登録すると、ここに振り分けの一覧が出ます。</p>
    {:else if missing}
      <p class="empty">
        受け箱かルートが見つかりません。ドライブがつながっているか確かめてください。登録は残っています。
      </p>
    {:else if error}
      <p class="empty error">一覧を作れませんでした: {error}</p>
    {:else if plan === null}
      <p class="empty">読み込み中...</p>
    {:else if plan.items.length === 0}
      <p class="empty">受け箱に振り分ける写真がありません。</p>
    {:else}
      <table aria-label="振り分けの一覧" aria-busy={loading}>
        <thead>
          <tr>
            <th scope="col">ファイル名</th>
            <th scope="col">撮影日時</th>
            <th scope="col">行き先</th>
            <th scope="col">JPEG</th>
            <th scope="col">状態</th>
          </tr>
        </thead>
        <tbody>
          {#each plan.items as item, i (i)}
            {@const action = item.action}
            <tr class:kept={action.kind === "keep"}>
              <td class="name">{item.jxl_name}</td>
              <td class="time">{item.taken_at ?? "—"}</td>
              {#if action.kind === "move"}
                <td class="dest">{action.folder}</td>
                <td>
                  {action.jpeg === "paired" ? "JPEG を移す" : "JPEG を作る"}
                  {#if item.stale_pair}
                    <span
                      class="caution"
                      title="JPEG XL より 1 時間を超えて前に書き出した JPEG です。前の書き出しの残りかもしれません"
                    >
                      JPEG が古い
                    </span>
                  {/if}
                </td>
                <td>
                  {#if action.overwrite}
                    <span class="mark" title="行き先の同名の JPEG を置き換えます">上書き</span>
                    {#if item.drops_metadata}
                      <span
                        class="caution"
                        title="行き先の古い版にだけ付いている★・タイトル・コメントが外れます"
                      >
                        ★などが外れる
                      </span>
                    {/if}
                  {:else}
                    <span class="moved">移動</span>
                  {/if}
                </td>
              {:else}
                <td class="dest muted">受け箱に残す</td>
                <td class="muted">—</td>
                <td class="muted reason">{keepReasonLabel(action.reason)}</td>
              {/if}
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  </div>
</div>

<style>
  .list {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-width: 0;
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

  header {
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    border-bottom: 1px solid var(--md-sys-color-outline-variant);
  }

  .summary {
    margin: 0;
    min-width: 0;
    font: var(--md-sys-typescale-body-sm);
    color: var(--md-sys-color-on-surface-variant);
    font-variant-numeric: tabular-nums;
  }

  .caution {
    color: var(--md-sys-color-caution);
  }

  .orphans {
    flex-shrink: 0;
    padding: var(--space-2) var(--space-4);
    border-bottom: 1px solid var(--md-sys-color-outline-variant);
    font: var(--md-sys-typescale-body-sm);
  }

  .orphans summary {
    color: var(--md-sys-color-caution);
    cursor: pointer;
  }

  .orphans ul {
    max-height: 30vh;
    margin: var(--space-2) 0 0;
    padding-left: var(--space-5);
    overflow-y: auto;
  }

  .orphans li {
    overflow-wrap: anywhere;
  }

  .moved {
    color: var(--md-sys-color-on-surface-variant);
  }

  .scroll {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }

  .empty {
    margin: var(--space-6) var(--space-4);
    text-align: center;
    color: var(--md-sys-color-on-surface-variant);
  }

  .empty.error {
    color: var(--md-sys-color-error);
  }

  table {
    width: 100%;
    border-collapse: collapse;
    font: var(--md-sys-typescale-body-md);
  }

  th,
  td {
    padding: var(--space-2) var(--space-3);
    text-align: left;
    vertical-align: baseline;
  }

  th:first-child,
  td:first-child {
    padding-left: var(--space-4);
  }

  thead th {
    position: sticky;
    top: 0;
    z-index: 1;
    font: var(--md-sys-typescale-label-lg);
    color: var(--md-sys-color-on-surface-variant);
    background: var(--md-sys-color-surface);
    border-bottom: 1px solid var(--md-sys-color-outline-variant);
  }

  tbody tr {
    border-bottom: 1px solid var(--md-sys-color-outline-variant);
  }

  .name {
    overflow-wrap: anywhere;
  }

  .time,
  .dest {
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }

  .muted {
    color: var(--md-sys-color-on-surface-variant);
  }

  .reason {
    overflow-wrap: anywhere;
  }

  /* 置き換える行は見落とさせない。破壊的な操作の色（error）を、面の薄い側で使う */
  .mark {
    display: inline-block;
    padding: 0 var(--space-2);
    border-radius: var(--md-sys-shape-corner-xs);
    font: var(--md-sys-typescale-label-lg);
    color: var(--md-sys-color-on-error-container);
    background: var(--md-sys-color-error-container);
  }
</style>
