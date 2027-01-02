<script lang="ts">
  let { size = 20, class: className = '', style = '', title }: {
    size?: number; class?: string; style?: string; title?: string;
  } = $props();
</script>

<svg width={size} height={size} viewBox="0 0 24 24" class="fluent-system-icon {className}" {style}
  stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"
  fill="none" role="img" aria-hidden={title ? undefined : 'true'}>
  {#if title}<title>{title}</title>{/if}
  <path d="M12.15 5.1 11 4.5a1.65 1.65 0 0 0-1.55 0L3.4 7.85A1.7 1.7 0 0 0 2.5 9.35v6.7c0 .68.35 1.22.95 1.56l6.05 3.37c.5.27 1.07.27 1.57 0l6.1-3.37a1.7 1.7 0 0 0 .88-1.56v-3.4" />
  <path d="m3.1 8.35 7.2 4.05 4.23-2.38M10.3 12.4v8.45" />
  <path fill="currentColor" stroke-width="1.05" d="M17.9 2.05c.62 2.87 1.37 3.63 4.22 4.27-2.85.66-3.6 1.4-4.22 4.25-.66-2.85-1.4-3.59-4.26-4.25 2.86-.64 3.6-1.4 4.26-4.27Z" />
</svg>

<style>
  svg { display: inline-block; vertical-align: middle; flex-shrink: 0; }
</style>
