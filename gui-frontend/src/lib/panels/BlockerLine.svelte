<script lang="ts">
  import Button from "../ui/Button.svelte";
  import { BLOCKER_ACTION_LABELS, type Blocker, type BlockerAction } from "./blockers";

  interface Props {
    blocker: Blocker | null;
    onAction: (action: BlockerAction) => void;
  }

  let { blocker, onAction }: Props = $props();
</script>

<!-- message が null の理由（実行中・変更なしなど）は、無効でも行を出さない（spec §4-1） -->
{#if blocker?.message}
  <p class="blocker" data-testid="blocker-line">
    <span>{blocker.message}</span>
    {#if blocker.action}
      {@const action = blocker.action}
      <Button variant="text" onclick={() => onAction(action)}
        >{BLOCKER_ACTION_LABELS[action]}</Button
      >
    {/if}
  </p>
{/if}

<style>
  .blocker {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-1) var(--space-2);
    margin: 0;
    font: var(--md-sys-typescale-body-sm);
    color: var(--md-sys-color-on-surface-variant);
  }
</style>
