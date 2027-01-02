<script lang="ts">
  let { size = 16 }: { size?: number } = $props();
</script>

<svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor"
  stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  <path d="M3 5h3.4c5.1 0 5.5 7 10.5 7H21M3 12h5m-5 7h3.4c3.25 0 4.6-2.9 6.5-4.9" />
  <path d="M3 3.5v3M3 10.5v3M3 17.5v3M21 10.5v3" stroke-width="2.25" />
</svg>
