<script lang="ts">
  import { t } from '../../i18n';
  import { uiStore } from '../../state/uiStore.svelte';
  import Button from '../Common/Button.svelte';
</script>

<Button
  variant="ghost"
  size="icon"
  icon={uiStore.showEmptyTracks ? 'Eye' : 'EyeOff'}
  iconSize={18}
  active={uiStore.showEmptyTracks}
  pressed={uiStore.showEmptyTracks}
  onclick={() => uiStore.showEmptyTracks = !uiStore.showEmptyTracks}
  title={t('tracks.showEmptyTracks')}
  ariaLabel={t('tracks.showEmptyTracks')}
/>
