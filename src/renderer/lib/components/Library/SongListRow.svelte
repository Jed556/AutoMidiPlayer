<script lang="ts">
  import type { Snippet } from 'svelte';
  import { fromAction } from 'svelte/attachments';
  import type { MidiFile } from '$shared/types/midi';
  import { t } from '../../i18n';
  import { popupScaleIn, popupScaleOut } from '../../utils/transitions';
  import { portal } from '../../actions/portal';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import PlayPauseIcon from '../Icons/PlayPauseIcon.svelte';
  import EqualizerControl from './EqualizerControl.svelte';
  import RollingIndex from '../Text/RollingIndex.svelte';
  import OverflowText from '../Text/OverflowText.svelte';
  import { songKey, songDate, songDuration } from './songDisplay';

  interface Props {
    song: MidiFile;
    visIndex: number;
    displayIndex: number;
    isSelected: boolean;
    isCurrentSong: boolean;
    isPlaying: boolean;
    isDragging: boolean;
    isOrigin: boolean;
    showDropBefore: boolean;
    showDropAfter: boolean;
    isMenuOpen: boolean;
    isAutoplay?: boolean;
    menu: Snippet;
    onclick: (e: MouseEvent) => void;
    onpointerdown: (e: PointerEvent) => void;
    oncontextmenu: (e: MouseEvent) => void;
    ondblclick: () => void;
    onplayclick: (e: MouseEvent) => void;
    onmenuclick: (e: MouseEvent) => void;
    onclosemenu?: () => void;
  }

  let {
    song,
    visIndex,
    displayIndex,
    isSelected,
    isCurrentSong,
    isPlaying,
    isDragging,
    isOrigin,
    showDropBefore,
    showDropAfter,
    isMenuOpen,
    isAutoplay = false,
    menu,
    onclick,
    onpointerdown,
    oncontextmenu,
    ondblclick,
    onplayclick,
    onmenuclick,
    onclosemenu
  }: Props = $props();

  let isActivelyPlaying = $derived(isCurrentSong && isPlaying);
  let menuBtnEl = $state<HTMLButtonElement | null>(null);
  let brokenArtUrl = $state<string | null>(null);
  $effect(() => {
    if (!song.coverArtUrl) brokenArtUrl = null;
  });

  function applyRowMenuLayout(node: HTMLElement) {
    if (!menuBtnEl) return;
    const rect = menuBtnEl.getBoundingClientRect();
    const width = node.offsetWidth || 180;
    const height = node.offsetHeight || 260;
    const margin = 8;
    const gap = 4;
    const spaceBelow = window.innerHeight - rect.bottom - margin;
    const spaceAbove = rect.top - margin;
    const openUpward = spaceBelow < height + gap && spaceAbove > spaceBelow;
    const left = Math.max(margin, Math.min(rect.right - width, window.innerWidth - width - margin));
    const top = Math.max(
      margin,
      Math.min(openUpward ? rect.top - height - gap : rect.bottom + gap, window.innerHeight - height - margin)
    );
    node.style.left = `${left}px`;
    node.style.top = `${top}px`;
    node.style.transformOrigin = openUpward ? 'bottom right' : 'top right';
  }

  function positionRowMenu(node: HTMLElement) {
    const unmount = portal(node);
    applyRowMenuLayout(node);
    const onResize = () => applyRowMenuLayout(node);
    window.addEventListener('resize', onResize);
    return {
      destroy() {
        window.removeEventListener('resize', onResize);
        unmount();
      }
    };
  }

  function prefersReducedMotion(): boolean {
    return typeof window !== 'undefined'
      && typeof window.matchMedia === 'function'
      && window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  }

  function rowMenuIn(node: Element) {
    return prefersReducedMotion() ? { duration: 0 } : popupScaleIn(node);
  }

  function rowMenuOut(node: Element) {
    return prefersReducedMotion() ? { duration: 0 } : popupScaleOut(node);
  }

</script>

<div
  class={['table-row', {
    selected: isSelected,
    current: isCurrentSong,
    'drop-before': showDropBefore,
    'drop-after': showDropAfter,
    'is-drag-origin': isOrigin,
    'is-playing-row': isActivelyPlaying,
    'is-autoplay-row': isAutoplay
  }]}
  data-vis-idx={visIndex}
  {onclick}
  {onpointerdown}
  {oncontextmenu}
  {ondblclick}
  role="row"
  tabindex="0"
  onkeydown={(e) => {
    if (e.key === 'Enter') ondblclick();
  }}
>
  <!-- # Column: Number, Equalizer when actively playing, or Play/Pause button on hover (CSS-driven) -->
  <div class="col-num">
    <!-- Play button revealed purely via CSS hover -->
    <button
      type="button"
      class="row-play-btn"
      onclick={onplayclick}
      ondblclick={(e) => { e.stopPropagation(); e.preventDefault(); }}
      title={isActivelyPlaying ? t('player.pause') : t('player.play')}
      aria-label={isActivelyPlaying ? t('player.pause') : t('player.play')}
    >
      <PlayPauseIcon playing={isActivelyPlaying} size={12} />
    </button>

    <!-- Normal index or playing equalizer indicator (hidden when row is hovered via CSS) -->
    <div class="col-num-indicator">
      {#if isActivelyPlaying}
        <span class="eq-wrap" aria-label={t('player.playing') || 'Playing'}>
          <EqualizerControl isPlaying={true} size={14} />
        </span>
      {:else}
        <span class={['index-display', { accent: isCurrentSong }]}>
          {displayIndex}
        </span>
      {/if}
    </div>
  </div>

  <!-- Title Column: 40x40 thumbnail box + Title + Artist stacked -->
  <div class="col-title">
    <div class="art-box">
      {#if song.coverArtUrl && song.coverArtUrl !== brokenArtUrl}
        <img
          src={song.coverArtUrl}
          alt={song.title}
          class="art-img"
          decoding="async"
          draggable="false"
          loading="lazy"
          onerror={() => (brokenArtUrl = song.coverArtUrl ?? null)}
        />
      {:else}
        <FluentIcon name="MusicNote2" size={18} class="art-fallback-icon" />
      {/if}
    </div>
    <div class="title-artist-stack">
      <span class={['song-title', { accent: isCurrentSong }]}>
        <OverflowText text={song.title} hoverTarget=".table-row" showTooltip="overflow" followCursor={false} />
      </span>
      <span class="song-artist">
        <OverflowText text={song.artist || t('player.unknownArtist')} hoverTarget=".table-row" showTooltip="overflow" followCursor={false} />
      </span>
    </div>
  </div>

  <!-- Album -->
  <div class="col-album">
    <OverflowText text={String((song as any).album || t('songs.singles'))} hoverTarget=".table-row" />
  </div>

  <!-- Key -->
  <div class="col-key">
    <OverflowText text={songKey(song)} hoverTarget=".table-row" />
  </div>

  <!-- BPM -->
  <div class="col-bpm">
    <OverflowText text={String(Math.round(song.bpm || 120))} hoverTarget=".table-row" />
  </div>

  <!-- Transpose -->
  <div class="col-transpose">
    <OverflowText text={String(song.transposeMode || 'Smart')} hoverTarget=".table-row" />
  </div>

  <!-- Date Added -->
  <div class="col-date">
    <OverflowText text={songDate(song.dateAdded)} hoverTarget=".table-row" />
  </div>

  <!-- Duration -->
  <div class="col-duration">
    {songDuration(song)}
  </div>

  <!-- 3-dot Menu Button & Inline Flyout -->
  <div class="col-menu">
    <button
      bind:this={menuBtnEl}
      type="button"
      class={['menu-btn', { visible: isMenuOpen }]}
      onclick={onmenuclick}
      ondblclick={(e) => { e.stopPropagation(); e.preventDefault(); }}
      title={t('songs.moreOptions')}
    >
      <FluentIcon name="MoreHorizontal" size={16} />
    </button>

    {#if isMenuOpen}
      <div
        class="row-context-menu"
        role="menu"
        tabindex="-1"
        {@attach fromAction(positionRowMenu)}
        in:rowMenuIn
        out:rowMenuOut
        onclick={(e) => e.stopPropagation()}
        onkeydown={(e) => { if (e.key === 'Escape') onclosemenu?.(); }}
      >
        {@render menu()}
      </div>
    {/if}
  </div>
</div>

<style>
  .table-row {
    display: flex;
    align-items: center;
    height: 56px;
    min-height: 56px;
    border-radius: 4px;
    background: transparent;
    transition: background var(--transition-fast, 0.12s ease),
                opacity 0.28s ease,
                margin-top 0.28s cubic-bezier(0.16, 1, 0.3, 1),
                margin-bottom 0.28s cubic-bezier(0.16, 1, 0.3, 1);
    cursor: default;
    color: var(--text-primary);
    user-select: none;
    -webkit-user-select: none;
    position: relative;
    box-sizing: border-box;
  }

  .table-row:hover {
    background: var(--bg-hover, rgba(255, 255, 255, 0.07));
  }

  .table-row.selected {
    background: var(--card-highlight, rgba(255, 255, 255, 0.14));
  }

  .table-row.selected:hover {
    background: var(--bg-selected-hover, rgba(255, 255, 255, 0.18));
  }

  .table-row.current .song-title {
    color: var(--accent-color, var(--accent, #1DB954));
    font-weight: 600;
  }

  /* When dragging origin row: immediately gone, no moving up or shrinking animation */
  .table-row.is-drag-origin {
    display: none !important;
  }

  /* When hovering slot: allot 58px space */
  .table-row.drop-before {
    margin-top: 58px !important;
  }

  .table-row.drop-after {
    margin-bottom: 58px !important;
  }

  :global(.song-list-container.is-committing) .table-row {
    transition: none !important;
  }

  :global(.song-list-container.is-dragging) .table-row {
    pointer-events: none;
  }

  :global(.song-list-container.is-dragging) .table-row:hover {
    background: transparent !important;
  }

  /* # Column Styling */
  .col-num {
    position: relative;
  }

  .col-num-indicator {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 100%;
    height: 100%;
  }

  .index-display {
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }

  .index-display.accent {
    color: var(--accent-color, var(--accent, #1DB954));
    font-weight: 600;
  }

  /* Play button: hidden by default, shown purely via CSS :hover on .table-row */
  .row-play-btn {
    display: none;
    width: 24px;
    height: 24px;
    border-radius: 50%;
    background: transparent;
    border: none;
    color: var(--text-primary);
    cursor: pointer;
    align-items: center;
    justify-content: center;
    padding: 0;
    transition: transform 0.1s ease, color 0.1s ease;
  }

  .row-play-btn:hover {
    transform: scale(1.15);
    color: var(--accent-color, var(--accent, #1DB954));
  }

  .table-row:hover .row-play-btn {
    display: flex;
  }

  .table-row:hover .col-num-indicator {
    display: none;
  }

  .eq-wrap {
    display: flex;
    align-items: center;
    justify-content: center;
  }

  /* Title Column */
  .art-box {
    width: 40px;
    height: 40px;
    min-width: 40px;
    min-height: 40px;
    border-radius: 4px;
    background: var(--card-bg, #282828);
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
    flex-shrink: 0;
  }

  .art-img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  :global(.art-fallback-icon) {
    opacity: 0.35;
  }

  .title-artist-stack {
    flex: 1;
    display: flex;
    flex-direction: column;
    justify-content: center;
    min-width: 0;
    overflow: hidden;
    gap: 3px;
  }

  .song-title,
  .song-artist {
    width: fit-content;
    max-width: 100%;
  }

  .song-title {
    font-size: 13.5px;
    font-weight: 500;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
  }

  .song-artist {
    font-size: 12px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
  }

  /* 3-dot Menu Button: CSS hover reveals it */
  .menu-btn {
    width: 28px;
    height: 28px;
    border-radius: 4px;
    background: transparent;
    border: none;
    color: var(--text-secondary);
    cursor: pointer;
    display: flex;
    align-items: center;
    justify-content: center;
    opacity: 0;
    transition: opacity 0.15s ease, color 0.15s ease;
  }

  .menu-btn:hover {
    color: var(--text-primary);
  }

  .table-row:hover .menu-btn,
  .menu-btn.visible {
    opacity: 1;
  }

  /* Context Menu Dropdown Flyout */
  .row-context-menu {
    position: fixed;
    transform-origin: top right;
    will-change: transform, opacity;
    background: var(--bg-dialog, #282828);
    border: 1px solid var(--border-subtle, rgba(255, 255, 255, 0.1));
    border-radius: 6px;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.5);
    z-index: 2147483646;
    min-width: 170px;
    padding: 4px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
</style>
