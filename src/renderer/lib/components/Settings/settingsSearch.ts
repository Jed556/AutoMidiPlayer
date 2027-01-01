export interface SettingEntry {
  sectionId: string;
  section: string;
  label: string;
  details: string;
  target: HTMLElement;
}

/** Closed dropdowns don't mount their menus. Index their localized choices from the same options. */
export function optionText(options: readonly { label: string; description?: string }[]) {
  return options.map(option => [option.label, option.description].filter(Boolean).join(' ')).join(' ');
}

function normalize(text: string) {
  return text.normalize('NFKD').toLowerCase().replace(/\p{M}/gu, '')
    .replace(/['’]/g, '').replace(/[^\p{L}\p{N}]+/gu, ' ').trim();
}

export function findSettings<T extends Pick<SettingEntry, 'label' | 'section' | 'details'>>(entries: T[], query: string) {
  const phrase = normalize(query);
  if (!phrase) return [];
  const terms = phrase.split(' ');
  return entries.flatMap(entry => {
    const label = normalize(entry.label);
    const text = label + ' ' + normalize(entry.details);
    const section = normalize(entry.section);
    // A section can qualify a query ("storage weekly") without matching every child by itself.
    const matches = (source: string, term: string) => term.length < 3 && /^[a-z]+$/.test(term)
      ? source.split(' ').some(word => word.startsWith(term)) : source.includes(term);
    if (!terms.some(term => matches(text, term)) ||
        !terms.every(term => matches(text, term) || matches(section, term))) return [];
    const rank = label === phrase ? 0 : label.startsWith(phrase) ? 1 : label.includes(phrase) ? 2
      : terms.every(term => label.includes(term)) ? 3 : text.includes(phrase) ? 4 : 5;
    return [{ entry, rank }];
  }).sort((a, b) => a.rank - b.rank).map(({ entry }) => entry);
}

// Pair each on-screen label with the row containing its description and controls.
// Read textContent rather than innerText so offscreen cards don't need a layout pass.
const fields = [
  ['.card-title', '.card-header'],
  ['.setting-label', '.setting-group, .font-section'],
  ['.toggle-label', '.toggle-container'],
  ['.stepper-label', '.stepper-row'],
  ['.sub-label', '.sub-setting, .update-frequency-setting'],
  ['.subsection-title', '.hotkey-header, .settings-subsection'],
  ['.threshold-field label', '.threshold-field'],
  ['.overlap-setting .heading .label', '.overlap-setting'],
  ['.option-title', '[data-option]'],
  ['.key-label', '.key-edit-row'],
  ['.control > .wrapping-text, .conversion-actions > div > .wrapping-text', '.control, .conversion-actions > div'],
  ['.sub-group-title', '.sub-group-header'],
  ['.game-name', '.game-path-row'],
  ['[data-system-row] dt', '[data-system-row]'],
  ['.source-row .identity strong', '.source-row'],
  ['.model-actions button', 'button'],
  ['.usage-summary > .wrapping-text', '.storage-usage'],
  ['.version-tag', '.version-info'],
  ['.storage-actions button, .config-actions button, .version-actions button, .log-actions-row button, .debug-buttons-grid button, .font-section > button', 'button'],
  ['.card-header > button, form input[placeholder], form button[aria-label]', 'button, input'],
] as const;

export function readSettings(column: HTMLElement): SettingEntry[] {
  const entries: SettingEntry[] = [];
  for (const card of column.querySelectorAll<HTMLElement>('.settings-card')) {
    const section = card.querySelector('.card-title')?.textContent?.trim() ?? '';
    for (const [labels, row] of fields) {
      for (const el of card.querySelectorAll<HTMLElement>(labels)) {
        let target = el.closest<HTMLElement>(row);
        if (!target) continue;
        if (target.classList.contains('toggle-container') &&
            target.parentElement?.matches('.control, .setting-group, .game-preview-timing')) {
          target = target.parentElement;
        }
        const label = el.getAttribute('aria-label') || el.textContent?.trim() || el.dataset.ampTooltip;
        if (!label) continue;
        if (target.classList.contains('settings-subsection')) target = el;
        const scope = target.closest('[data-view-hotkeys]')?.querySelector('.sub-group-title')?.textContent?.trim()
          ?? target.closest('.hotkey-group')?.querySelector('.subsection-title')?.textContent?.trim();
        const source = target.querySelector('.header-text, .sub-group-title-row') ?? target;
        const details = [source.textContent, target.dataset.searchOptions, target.dataset.ampTooltip, target.title];
        for (const hint of source.querySelectorAll<HTMLElement>('[title], [data-amp-tooltip], [aria-label]')) {
          details.push(hint.title, hint.dataset.ampTooltip, hint.getAttribute('aria-label') ?? '');
        }
        entries.push({ sectionId: card.id, section: scope && scope !== label ? section + ' · ' + scope : section,
          label, target, details: details.join(' ') });
      }
    }
  }
  return entries;
}
