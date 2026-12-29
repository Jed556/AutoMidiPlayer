<script module lang="ts">
  import { metadata as folder } from './FolderIcon.svelte';
  export const metadata = {
    ...folder, name: 'Folder Link',
    description: 'The link stretches and returns as the folder opens. Clicking replays just the link.',
    animationParamId: undefined
  };
</script>

<script lang="ts">
  import type { ComponentProps } from 'svelte';
  import FolderIcon from './FolderIcon.svelte';
  let props: ComponentProps<typeof FolderIcon> = $props();
</script>

<FolderIcon {...props} linked />
