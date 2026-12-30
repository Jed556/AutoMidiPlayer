<script lang="ts">
  import { onDestroy } from 'svelte';
  import type { KeyChangeMarker } from '$shared/types/midi';
  import type { RollSource } from './rollSource';
  import MarkerActionPopup from './MarkerActionPopup.svelte';

  let { editor, getX, placement }: {
    editor: Extract<RollSource, { kind: 'song' }>['transport'];
    getX: (marker: KeyChangeMarker) => number;
    placement: 'above' | 'below';
  } = $props();

  let marker = $state.raw<KeyChangeMarker | null>(null);
  let overPopup = false;
  let hideTimer: ReturnType<typeof setTimeout> | undefined;

  function cancelHide() {
    clearTimeout(hideTimer);
    hideTimer = undefined;
  }

  export function hide() {
    cancelHide();
    overPopup = false;
    marker = null;
  }

  // Allow the pointer to cross the space between the badge and its actions.
  export function hover(badge: KeyChangeMarker | null) {
    if (badge && !editor.isPlaying && !editor.isScrubbing && editor.activeSong) {
      cancelHide();
      marker = badge;
    } else if (marker && !overPopup && hideTimer === undefined) {
      hideTimer = setTimeout(hide, 180);
    }
  }

  $effect(() => {
    if (editor.isPlaying || editor.isScrubbing || !editor.activeSong) hide();
  });
  onDestroy(cancelHide);
</script>

{#if marker}
  <MarkerActionPopup
    {marker}
    {placement}
    x={getX(marker)}
    y={placement === 'above' ? 4 : 20}
    isSelected={editor.selectedMarkerId === marker.id}
    onDelete={id => {
      editor.deleteKeyMarker(id);
      hide();
    }}
    onEdit={m => editor.toggleMarker(m)}
    onmouseenter={() => {
      overPopup = true;
      cancelHide();
    }}
    onmouseleave={() => {
      overPopup = false;
      hover(null);
    }}
  />
{/if}
