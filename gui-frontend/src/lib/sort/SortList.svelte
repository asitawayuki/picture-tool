<script lang="ts">
  import Button from "../ui/Button.svelte";
  import type { SortPlan } from "../types";
  import { keepReasonLabel } from "./sortLabels";

  interface Props {
    plan: SortPlan | null;
    /** 登録済みの受け箱（表示用）。未登録なら null */
    inbox: string | null;
    registered: boolean;
    loading: boolean;
    /** 計画を立てられなかった理由 */
    error: string | null;
    onRefresh: () => void;
  }

  let { plan, inbox, registered, loading, error, onRefresh }: Props = $props();
</script>

<div class="list">
  <header>
    <div class="where">
      <span class="key">受け箱</span>
      <span class="path" title={inbox ?? undefined}>{inbox ?? "未登録"}</span>
    </div>
    <Button variant="outlined" disabled={!registered || loading} onclick={onRefresh}>
      読み直す
    </Button>
  </header>

  {#if plan && plan.warnings.length > 0}
    <ul class="warnings" aria-label="警告">
      {#each plan.warnings as w, i (i)}
        <li>{w}</li>
      {/each}
    </ul>
  {/if}

  <div class="scroll">
    {#if !registered}
      <p class="empty">受け箱とルートを登録すると、ここに振り分けの一覧が出ます。</p>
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
          {#each plan.items as item (item.jxl_name)}
            {@const action = item.action}
            <tr class:kept={action.kind === "keep"}>
              <td class="name">{item.jxl_name}</td>
              <td class="time">{item.taken_at ?? "—"}</td>
              {#if action.kind === "move"}
                <td class="dest">{action.folder}</td>
                <td>{action.jpeg === "paired" ? "JPEG を移す" : "JPEG を作る"}</td>
                <td>
                  {#if action.overwrite}
                    <span class="mark" title="行き先の同名の JPEG を置き換えます">上書き</span>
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

  .where {
    display: flex;
    align-items: baseline;
    gap: var(--space-2);
    min-width: 0;
  }

  .key {
    flex-shrink: 0;
    font: var(--md-sys-typescale-body-sm);
    color: var(--md-sys-color-on-surface-variant);
  }

  .path {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font: var(--md-sys-typescale-title-sm);
  }

  .warnings {
    flex-shrink: 0;
    margin: 0;
    padding: var(--space-2) var(--space-4) var(--space-2) var(--space-6);
    font: var(--md-sys-typescale-body-sm);
    color: var(--md-sys-color-on-surface-variant);
    background: var(--md-sys-color-surface-container-low);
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
