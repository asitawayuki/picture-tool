<script lang="ts">
  import Button from "./ui/Button.svelte";
  import Dialog from "./ui/Dialog.svelte";

  interface Props {
    name: string;
    onCancel: () => void;
    onConfirm: () => void;
  }

  let { name, onCancel, onConfirm }: Props = $props();
</script>

<!-- 破壊的操作なので alertdialog にし、初期フォーカスはキャンセル側に置く -->
<Dialog title="プリセットを削除します" danger initialFocus="footer button" onClose={onCancel}>
  <p>プリセット「{name}」を削除します。元に戻せません。</p>
  {#snippet actions()}
    <Button variant="text" onclick={onCancel}>キャンセル</Button>
    <Button variant="filled" danger onclick={onConfirm}>削除</Button>
  {/snippet}
</Dialog>
