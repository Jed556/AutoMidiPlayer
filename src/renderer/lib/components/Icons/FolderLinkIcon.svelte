<script module lang="ts">
  import { metadata as folder } from './FolderIcon.svelte';
  export const metadata = { ...folder, name: 'Folder Link' };
</script>

<script lang="ts">
  import type { ComponentProps } from 'svelte';
  import FolderIcon from './FolderIcon.svelte';
  let props: ComponentProps<typeof FolderIcon> = $props();
</script>

<FolderIcon {...props} linked />
