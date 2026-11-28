<script lang="ts">
  import Icon from "../ui/Icon.svelte";
  import IconButton from "../ui/IconButton.svelte";
  import { MODES, canCollapseRight, type AppMode } from "./modes";
  import { THEME_ICONS, themeHint, type ThemePreference } from "./theme";

  interface Props {
    mode: AppMode;
    onModeChange: (mode: AppMode) => void;
    theme: ThemePreference;
    onThemeCycle: () => void;
    rightCollapsed: boolean;
    onToggleRight: () => void;
  }

  let { mode, onModeChange, theme, onThemeCycle, rightCollapsed, onToggleRight }: Props =
    $props();
</script>

<!-- data-region は Tab 順の検査（spec §7-3）の目印。AppShell の 3 カラムと対になる。
     テーマと開閉はモードではないので <nav> の外（右端）に置く -->
<div class="topbar" data-region="topbar">
  <nav class="modes" aria-label="モード">
    {#each MODES as m (m.value)}
      {@const selected = mode === m.value}
      <button
        class="tab state-layer"
        class:selected
        type="button"
        aria-current={selected ? "page" : undefined}
        onclick={() => onModeChange(m.value)}
      >
        <Icon name={m.icon} />
        <span class="label">{m.label}</span>
      </button>
    {/each}
  </nav>

  <div class="actions">
    <IconButton label={themeHint(theme)} icon={THEME_ICONS[theme]} onclick={onThemeCycle} />
    {#if canCollapseRight(mode)}
      <!-- 開閉ボタンはパネルの外に置く。中にあると畳んだ瞬間に消える（spec §3-1） -->
      <IconButton
        label={rightCollapsed ? "右パネルを開く" : "右パネルを畳む"}
        icon={rightCollapsed ? "panel-open" : "panel-close"}
        toggle
        pressed={rightCollapsed}
        onclick={onToggleRight}
      />
    {/if}
  </div>
</div>

<style>
  .topbar {
    display: flex;
    align-items: stretch;
    justify-content: space-between;
    /* トップバー固有の寸法 */
    height: 40px;
    flex-shrink: 0;
    padding: 0 var(--space-2);
    background: var(--md-sys-color-surface);
    border-bottom: 1px solid var(--md-sys-color-outline-variant);
  }

  .modes {
    display: flex;
    align-items: stretch;
    gap: var(--space-1);
  }

  .tab {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: 0 var(--space-3);
    background: none;
    border: none;
    /* 選択の下線。非選択も同じ太さの透明で持っておくと選択で高さが動かない */
    border-bottom: 2px solid transparent;
    cursor: pointer;
    color: var(--md-sys-color-on-surface-variant);
    font: var(--md-sys-typescale-body-md);
    white-space: nowrap;
  }

  .tab.selected {
    color: var(--md-sys-color-on-surface);
    border-bottom-color: var(--md-sys-color-primary);
  }

  .label {
    white-space: nowrap;
  }

  .actions {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    flex-shrink: 0;
  }

  /* ボタンは 40px 角だが、バーの高さが 40px なので縮めて収める */
  .actions :global(.icon-btn) {
    width: 32px;
    height: 32px;
  }
</style>
