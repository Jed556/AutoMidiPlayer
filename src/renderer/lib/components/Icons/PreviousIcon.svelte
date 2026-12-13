<script module lang="ts">
  import { metadata as next } from './NextIcon.svelte';
  export const metadata = { ...next, name: 'Previous' };
</script>

<script lang="ts">
  import type { ComponentProps } from 'svelte';
  import NextIcon from './NextIcon.svelte';
  let props: ComponentProps<typeof NextIcon> = $props();
</script>

<NextIcon {...props} previous />
