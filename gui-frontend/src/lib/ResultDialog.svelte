<script lang="ts">
  import Button from "./ui/Button.svelte";
  import Card from "./ui/Card.svelte";
  import Dialog from "./ui/Dialog.svelte";
  import type { ImageEntry, ProcessBatchResponse } from "./types";

  interface Props {
    /** 変換を依頼した画像。キャンセル分は results にも failures にも現れない */
    requested: ImageEntry[];
    response: ProcessBatchResponse;
    /** 利用者がキャンセルした場合、未処理分は「失敗」ではないので区別する */
    cancelled: boolean;
    outputFolder: string;
    /** 元ファイルの削除を頼んだか。頼んだときだけ、消した枚数を出す */
    deleteRequested: boolean;
    onOpenOutput: () => void;
    onClose: () => void;
  }

  let {
    requested,
    response,
    cancelled,
    outputFolder,
    deleteRequested,
    onOpenOutput,
    onClose,
  }: Props = $props();

  function baseName(path: string): string {
    const parts = path.replace(/[/\\]+$/, "").split(/[/\\]/);
    return parts[parts.length - 1] || path;
  }

  let results = $derived(response.results);
  let deletedCount = $derived(results.filter((r) => r.original_deleted).length);

  /**
   * 失敗はバックエンドが理由付きで返す。
   * 依頼したのに成功にも失敗にも現れないものはキャンセルによる未処理。
   */
  let failed = $derived(
    response.failures.map((f) => ({
      name: baseName(f.input_path),
      path: f.input_path,
      error: f.error,
    })),
  );
  let accountedPaths = $derived(
    new Set([...results.map((r) => r.input_path), ...response.failures.map((f) => f.input_path)]),
  );
  let unprocessed = $derived(requested.filter((img) => !accountedPaths.has(img.path)));

  /** 品質を下限まで下げても最大サイズを満たせなかったもの */
  let oversized = $derived(results.filter((r) => r.size_limit_exceeded));

  /** 名前が使われていたので連番にしたもの。見慣れた名前のほうが古い版のことがある */
  let renamed = $derived(results.filter((r) => r.renamed));

  /** 色がずれた写真のうち、同じ写真の JPEG があるもの */
  let paired = $derived(results.filter((r) => r.paired_jpeg !== null));

  /**
   * core が ProcessResult.warnings に積んだ事象（これまで GUI で捨てられていた）。
   * 同じ文は 1 つにまとめて写真の名前を持たせる ── 枚数分並ぶと、ほかの警告が埋もれる
   */
  let warnings = $derived.by(() => {
    const all = [
      ...response.warnings.map((message) => ({ message, name: null })),
      ...results.flatMap((r) =>
        r.warnings.map((message) => ({ message, name: baseName(r.input_path) })),
      ),
    ];
    const grouped: { message: string; names: string[] }[] = [];
    for (const { message, name } of all) {
      let group = grouped.find((g) => g.message === message);
      if (!group) grouped.push((group = { message, names: [] }));
      if (name !== null) group.names.push(name);
    }
    return grouped;
  });

  let hasIssues = $derived(
    failed.length > 0 ||
      unprocessed.length > 0 ||
      oversized.length > 0 ||
      renamed.length > 0 ||
      warnings.length > 0,
  );
</script>

<Dialog title="変換結果" {onClose}>
  <div class="summary">
    <Card level={2} padding="var(--space-3)">
      <span class="value">{results.length}</span>
      <span class="key">成功</span>
    </Card>
    <Card level={2} padding="var(--space-3)">
      <span class="value" class:danger={failed.length > 0}>{failed.length}</span>
      <span class="key">失敗</span>
    </Card>
    {#if unprocessed.length > 0}
      <Card level={2} padding="var(--space-3)">
        <span class="value">{unprocessed.length}</span>
        <span class="key">{cancelled ? "未処理" : "不明"}</span>
      </Card>
    {/if}
    <Card level={2} padding="var(--space-3)">
      <span class="value">{requested.length}</span>
      <span class="key">対象</span>
    </Card>
    {#if deleteRequested}
      <Card level={2} padding="var(--space-3)">
        <span class="value">{deletedCount}</span>
        <span class="key">元を削除</span>
      </Card>
    {/if}
  </div>

  <p class="output">出力先: {outputFolder}</p>

  {#if !hasIssues}
    <p class="all-ok">すべて正常に変換しました。</p>
  {/if}

  <!-- Card は自分の外側の余白を持たない（padding だけ）。積むと角丸が
       噛み合って 1 枚に見えるので、間隔はここで持つ -->
  <div class="sections">
    {#if failed.length > 0}
      <Card level={1} title="変換できなかったファイル ({failed.length})">
        <ul>
          {#each failed as f (f.path)}
            <li>{f.name} — {f.error}</li>
          {/each}
        </ul>
      </Card>
    {/if}

    {#if unprocessed.length > 0}
      <Card
        level={1}
        title="{cancelled
          ? 'キャンセルにより未処理'
          : '結果が返らなかったファイル'} ({unprocessed.length})"
      >
        <ul>
          {#each unprocessed as img (img.path)}
            <li>{img.name}</li>
          {/each}
        </ul>
      </Card>
    {/if}

    {#if oversized.length > 0}
      <Card level={1} title="最大サイズに収まらなかったファイル ({oversized.length})">
        <p class="note">品質を下限まで下げても指定サイズを超えています。</p>
        <ul>
          {#each oversized as r (r.input_path)}
            <li>{baseName(r.input_path)} — {r.final_size_mb.toFixed(2)}MB</li>
          {/each}
        </ul>
      </Card>
    {/if}

    {#if renamed.length > 0}
      <Card level={1} title="同じ名前があったので別名にした写真 ({renamed.length})">
        <p class="note">番号の無い名前のほうは、前に変換したものか、別の写真です。</p>
        <ul>
          {#each renamed as r (r.input_path)}
            <li>{baseName(r.input_path)} → {baseName(r.output_path)}</li>
          {/each}
        </ul>
      </Card>
    {/if}

    {#if paired.length > 0}
      <Card level={1} title="色がずれた写真と同じ写真の JPEG ({paired.length})">
        <p class="note">こちらの JPEG から変換すると、正しい色になります。</p>
        <ul>
          {#each paired as r (r.input_path)}
            <li>{baseName(r.input_path)} — {r.paired_jpeg}</li>
          {/each}
        </ul>
      </Card>
    {/if}

    {#if warnings.length > 0}
      <Card level={1} title="警告 ({warnings.length})">
        <ul>
          {#each warnings as w (w.message)}
            <li>
              {#if w.names.length > 1}
                <details>
                  <summary>{w.names.length} 枚 — {w.message}</summary>
                  <span>{w.names.join("、")}</span>
                </details>
              {:else}
                {w.names.length === 1 ? `${w.names[0]} — ` : ""}{w.message}
              {/if}
            </li>
          {/each}
        </ul>
      </Card>
    {/if}
  </div>

  {#snippet actions()}
    <Button variant="text" onclick={onOpenOutput}>出力先を開く</Button>
    <Button variant="filled" onclick={onClose}>閉じる</Button>
  {/snippet}
</Dialog>

<style>
  .summary {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(88px, 1fr));
    gap: var(--space-2);
    margin-bottom: var(--space-4);
    text-align: center;
  }

  .value {
    display: block;
    font: var(--md-sys-typescale-title-md);
    font-variant-numeric: tabular-nums;
  }

  .value.danger {
    color: var(--md-sys-color-error);
  }

  .key {
    display: block;
    font: var(--md-sys-typescale-body-sm);
    color: var(--md-sys-color-on-surface-variant);
  }

  .output {
    margin: 0 0 var(--space-4);
    font: var(--md-sys-typescale-body-sm);
    color: var(--md-sys-color-on-surface-variant);
    overflow-wrap: anywhere;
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
