<script module lang="ts">
  export const hasFilledVariant = true;
</script>

<script lang="ts">
  let { size = 20, filled = false, class: className = '', style = '', title }: {
    size?: number; filled?: boolean; class?: string; style?: string; title?: string;
  } = $props();
</script>

<svg width={size} height={size} viewBox="0 0 24 24" class="fluent-system-icon {className}" {style}
  stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"
  fill={filled ? 'currentColor' : 'none'} role="img" aria-hidden={title ? undefined : 'true'}>
  {#if title}<title>{title}</title>{/if}
  <path d="M5 3v10m0 4v4M12 3v4m0 4v10M19 3v9m0 4v5" />
  <rect x="2.75" y="13" width="4.5" height="4" rx="1.35" />
  <rect x="9.75" y="7" width="4.5" height="4" rx="1.35" />
  <rect x="16.75" y="12" width="4.5" height="4" rx="1.35" />
</svg>

<style>
  svg { display: inline-block; vertical-align: middle; flex-shrink: 0; }
</style>
