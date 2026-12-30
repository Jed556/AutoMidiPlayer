<script lang="ts">
  import { onDestroy } from 'svelte';
  import { createArtworkSweep } from '../../ui/artworkSweep.svelte';
  import { gameStore } from '../../state/gameStore.svelte';
  import FluentIcon from '../Icons/FluentIcon.svelte';

  interface Props {
    size?: number | string;
    borderRadius?: number | string;
    objectFit?: 'cover' | 'contain';
    running?: boolean;
    placeholderSize?: number;
    class?: string;
    GrayscaleInactiveGame?: boolean;
    grayscaleInactiveGame?: boolean;
  }

  let {
    size = '100%',
    borderRadius = 'inherit',
    objectFit = 'cover',
    running = undefined,
    placeholderSize = 18,
    class: className = '',
    GrayscaleInactiveGame = true,
    grayscaleInactiveGame = undefined,
  }: Props = $props();

  let shouldGrayscale = $derived(
    grayscaleInactiveGame !== undefined
      ? grayscaleInactiveGame
      : (GrayscaleInactiveGame ?? true)
  );

  const sweep = createArtworkSweep<{ src: string; name: string; running?: boolean }>();
  const previousGame = $derived(sweep.previous);
  let currentSrc = $state('');
  let currentHasError = $state(false);
  let lastGameId: string | null = null;
  let transitionRevision = 0;

  function getGameImageCandidates(game: typeof gameStore.activeGame): string[] {
    if (!game) return ['images/games/Genshin_Impact.png'];
    const candidates: string[] = [];
    if (game.iconUrl) candidates.push(game.iconUrl);
    if (game.imageFileName) candidates.push(`images/games/${game.imageFileName}`);
    candidates.push('images/games/Genshin_Impact.png');
    return [...new Set(candidates)];
  }

  function loadFirstValidImage(candidates: string[]): Promise<string> {
    return new Promise((resolve) => {
      let index = 0;
      function tryNext() {
        if (index >= candidates.length) {
          resolve('images/games/Genshin_Impact.png');
          return;
        }
        const src = candidates[index++];
        const img = new Image();
        img.onload = () => {
          img.decode().then(() => resolve(src)).catch(() => resolve(src));
        };
        img.onerror = () => {
          tryNext();
        };
        img.src = src;
        if (img.complete && img.naturalWidth > 0) {
          img.decode().then(() => resolve(src)).catch(() => resolve(src));
        }
      }
      tryNext();
    });
  }

  // Preload all registered game icons into browser cache
  $effect(() => {
    if (gameStore.games && gameStore.games.length > 0) {
      for (const game of gameStore.games) {
        const candidates = getGameImageCandidates(game);
        for (const src of candidates) {
          const img = new Image();
          img.src = src;
        }
      }
    }
  });

  $effect(() => {
    const current = gameStore.activeGame;
    if (!current?.id || current.id === lastGameId) return;

    const previousId = lastGameId;
    lastGameId = current.id;
    const revision = ++transitionRevision;
    const previous = gameStore.games.find(game => game.id === previousId);

    // Decode before swapping, and ignore slow loads after another selection.
    void loadFirstValidImage(getGameImageCandidates(current)).then(src => {
      if (revision !== transitionRevision) return;
      if (previousId !== null) {
        sweep.start({
          src: currentHasError || previous?.isMissing ? '' : currentSrc,
          name: previous?.displayName || previous?.name || 'Game',
          running: previous?.isRunning,
        });
      }
      currentSrc = src;
      currentHasError = false;
    });
  });

  onDestroy(() => { transitionRevision++; });

  let isRunningResolved = $derived(running !== undefined ? running : Boolean(gameStore.activeGame?.isRunning));
  let currentDisplayName = $derived(
    gameStore.activeGame?.displayName || gameStore.activeGame?.name || 'Game'
  );
  let currentIsMissing = $derived(Boolean(gameStore.activeGame?.isMissing));

  let sizeStyle = $derived(
    typeof size === 'number' ? `${size}px` : size
  );
  let radiusStyle = $derived(
    typeof borderRadius === 'number' ? `${borderRadius}px` : borderRadius
  );
</script>

<div
  class="game-icon-container {className}"
  class:running={isRunningResolved}
  class:grayscale-inactive={shouldGrayscale}
  class:no-grayscale={!shouldGrayscale}
  style:width={sizeStyle}
  style:height={sizeStyle}
  style:border-radius={radiusStyle}
>
  {#if previousGame}
    <div class="game-icon-layer game-icon-prev artwork-sweep-out" aria-hidden="true">
      {#if previousGame.src}
        <img
          class="game-icon-img"
          class:running={previousGame.running}
          style:object-fit={objectFit}
          src={previousGame.src}
          alt={previousGame.name}
          draggable="false"
        />
      {:else}
        <div class="game-icon-placeholder" class:running={previousGame.running}>
          <FluentIcon name="Games" size={placeholderSize} />
        </div>
      {/if}
    </div>
  {/if}

  <div class="game-icon-layer game-icon-curr" class:artwork-sweep-in={previousGame !== null}>
    {#if !currentHasError && !currentIsMissing && currentSrc}
      <img
        class="game-icon-img"
        class:running={isRunningResolved}
        style:object-fit={objectFit}
        src={currentSrc}
        alt={currentDisplayName}
        draggable="false"
        onerror={() => { currentHasError = true; }}
      />
    {:else}
      <div class="game-icon-placeholder" class:running={isRunningResolved}>
        <FluentIcon name="Games" size={placeholderSize} />
      </div>
    {/if}
  </div>
</div>

<style>
  .game-icon-container {
    position: relative;
    overflow: hidden;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .game-icon-layer {
    position: relative;
    width: 100%;
    height: 100%;
    border-radius: inherit;
    overflow: hidden;
  }

  .game-icon-img {
    width: 100%;
    height: 100%;
    border-radius: inherit;
    filter: grayscale(1);
    transition: filter var(--transition-normal);
    display: block;
    user-select: none;
  }

  .game-icon-container.running .game-icon-img,
  .game-icon-img.running,
  .game-icon-container.no-grayscale .game-icon-img,
  .game-icon-container:not(.grayscale-inactive) .game-icon-img {
    filter: none;
  }

  .game-icon-placeholder {
    width: 100%;
    height: 100%;
    border-radius: inherit;
    background: var(--bg-hover, rgba(255, 255, 255, 0.08));
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-tertiary);
    transition: color var(--transition-normal);
  }

  .game-icon-container.running .game-icon-placeholder,
  .game-icon-placeholder.running,
  .game-icon-container.no-grayscale .game-icon-placeholder,
  .game-icon-container:not(.grayscale-inactive) .game-icon-placeholder {
    color: var(--accent);
  }

  .game-icon-layer.artwork-sweep-out,
  .game-icon-layer.artwork-sweep-in {
    position: absolute;
    inset: 0;
  }
</style>
