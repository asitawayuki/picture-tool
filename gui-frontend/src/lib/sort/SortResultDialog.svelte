<script lang="ts">
  import Button from "../ui/Button.svelte";
  import Card from "../ui/Card.svelte";
  import Dialog from "../ui/Dialog.svelte";
  import type { SortReport } from "../types";
  import { countByFolder, keepReasonLabel } from "./sortLabels";

  interface Props {
    report: SortReport;
    onOpenRoot: () => void;
    onClose: () => void;
  }

  let { report, onOpenRoot, onClose }: Props = $props();

  let overwrote = $derived(report.moved.filter((m) => m.overwrote).length);

  /** 写真ごとの警告と全体の警告をまとめる */
  let warnings = $derived([
    ...report.warnings.map((message) => ({ file: "", message })),
    ...report.moved.flatMap((m) => m.warnings.map((message) => ({ file: m.jxl_name, message }))),
    ...report.kept.flatMap((k) => k.warnings.map((message) => ({ file: k.jxl_name, message }))),
  ]);

  let folders = $derived(countByFolder(report.moved));

  let hasIssues = $derived(
    report.kept.length > 0 ||
      report.not_started.length > 0 ||
      report.orphan_jpegs.length > 0 ||
      warnings.length > 0,
  );
</script>

<Dialog title="振り分け結果" {onClose}>
  <p class="headline">
    {report.moved.length} 枚を振り分けました{#if overwrote > 0}（うち上書き {overwrote} 枚）{/if}
  </p>

  {#if !hasIssues}
    <p class="all-ok">受け箱に残った写真はありません。</p>
  {/if}

  <div class="sections">
    {#if folders.length > 0}
      <Card level={1} title="行き先">
        <ul>
          {#each folders as { folder, count } (folder)}
            <li>{folder} — {count} 枚</li>
          {/each}
        </ul>
      </Card>
    {/if}

    {#if report.kept.length > 0}
      <Card level={1} title="受け箱に残った写真 ({report.kept.length})">
        <ul>
          {#each report.kept as k, i (i)}
            <li>{k.jxl_name} — {keepReasonLabel(k.reason)}</li>
          {/each}
        </ul>
      </Card>
    {/if}

    {#if report.not_started.length > 0}
      <Card level={1} title="キャンセルにより未着手 ({report.not_started.length})">
        <p class="note">受け箱に元のまま残っています。</p>
        <ul>
          {#each report.not_started as name, i (i)}
            <li>{name}</li>
          {/each}
        </ul>
      </Card>
    {/if}

    {#if report.orphan_jpegs.length > 0}
      <Card level={1} title="JPEG XL の無い JPEG ({report.orphan_jpegs.length})">
        <p class="note">同じ名前の JPEG XL が無いので、受け箱に残しました。</p>
        <ul>
          {#each report.orphan_jpegs as name, i (i)}
            <li>{name}</li>
          {/each}
        </ul>
      </Card>
    {/if}

    {#if warnings.length > 0}
      <Card level={1} title="警告 ({warnings.length})">
        <ul>
          {#each warnings as w, i (i)}
            <li>{w.file ? `${w.file} — ` : ""}{w.message}</li>
          {/each}
        </ul>
      </Card>
    {/if}
  </div>

  {#snippet actions()}
    <Button variant="text" onclick={onOpenRoot}>ルートを開く</Button>
    <Button variant="filled" onclick={onClose}>閉じる</Button>
  {/snippet}
</Dialog>

<style>
  .headline {
    margin: 0 0 var(--space-4);
    font: var(--md-sys-typescale-title-md);
  }

  .all-ok {
    margin: 0 0 var(--space-4);
  }

  .sections {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  ul {
    margin: 0;
    padding-left: var(--space-5);
  }

  li {
    font: var(--md-sys-typescale-body-sm);
    line-height: 1.7;
    overflow-wrap: anywhere;
  }

  .note {
    margin: 0 0 var(--space-2);
    font: var(--md-sys-typescale-body-sm);
    color: var(--md-sys-color-on-surface-variant);
  }
</style>
