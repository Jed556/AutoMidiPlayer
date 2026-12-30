<script lang="ts">
  import Button from '../Common/Button.svelte';
  import FluentIcon from '../Icons/FluentIcon.svelte';

  let { expanded, label, size = 14, onclick }: {
    expanded: boolean;
    label: string;
    size?: number;
    onclick: (event: MouseEvent) => void;
  } = $props();
</script>

<Button variant="ghost" size="icon" {onclick} title={label} ariaLabel={label}>
  <span class={['chevron-rotator', { rotated: expanded }]}>
    <FluentIcon name="ChevronDown" {size} />
  </span>
</Button>

<style>
  .chevron-rotator {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    transition: transform var(--transition-normal, 0.22s cubic-bezier(0.1, 0.9, 0.2, 1));
    transform-origin: center center;
    will-change: transform;
  }

  .chevron-rotator.rotated {
    transform: rotate(180deg);
  }
</style>
