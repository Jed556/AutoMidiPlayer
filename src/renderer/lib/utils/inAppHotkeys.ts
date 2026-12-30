import type { AppSettings, HotkeyGroup, KeyBinding, ViewHotkeyBinding } from '$shared/types/settings';
import { hotkeyBindingFromEvent } from '../../../shared/utils/hotkeyBindings.ts';

// Older global bindings use Windows names ("Right", "P", "1") while
// keyboard recording uses physical codes ("ArrowRight", "KeyP", "Digit1").
const aliases: Record<string, string> = {
  esc: 'escape', return: 'enter', del: 'delete', ins: 'insert', pgup: 'pageup', pgdn: 'pagedown',
  '-': 'minus', '=': 'equal', '[': 'bracketleft', ']': 'bracketright', '\\': 'backslash',
  ';': 'semicolon', "'": 'quote', ',': 'comma', '.': 'period', '/': 'slash', '`': 'backquote',
};

function normalizedKey(key: string) {
  const lower = key.trim().toLowerCase();
  if (/^key[a-z]$/.test(lower)) return lower.slice(3);
  if (/^digit\d$/.test(lower)) return lower.slice(5);
  if (lower.startsWith('arrow')) return lower.slice(5);
  return aliases[lower] ?? lower;
}

export function sameHotkey(a: KeyBinding, b: KeyBinding): boolean {
  if (a.ctrl !== b.ctrl || a.alt !== b.alt || a.shift !== b.shift || !!a.meta !== !!b.meta) return false;
  const key = normalizedKey(a.key);
  return !!key && key === normalizedKey(b.key);
}

// Roll and Sheet are mutually exclusive. Both share the transport and OS shortcuts.
export function hotkeyGroupsOverlap(a: HotkeyGroup, b: HotkeyGroup) {
  return a === b || a === 'hotkeys' || b === 'hotkeys' || a === 'inAppHotkeys' || b === 'inAppHotkeys';
}

const zoomKeys: Partial<Record<ViewHotkeyBinding['action'], string>> = {
  RollZoomInX: 'Equal', RollZoomOutX: 'Minus', RollResetZoomX: 'Digit0',
  RollZoomInY: 'Equal', RollZoomOutY: 'Minus', RollFitHeight: 'Digit0',
  SheetZoomIn: 'Equal', SheetZoomOut: 'Minus', SheetFitWidth: 'Digit0',
};

function standardZoom(binding: ViewHotkeyBinding) {
  const vertical = binding.action === 'RollFitHeight' || binding.action.endsWith('Y');
  return zoomKeys[binding.action] === binding.key && !binding.meta && !binding.shift
    && binding.alt === vertical && binding.ctrl === !vertical;
}

/** Preserve keyboard-layout, numpad and Command variants only for the original bindings. */
function alternateKey(binding: ViewHotkeyBinding, pressed: KeyBinding, key: string) {
  if (binding.action === 'RollDeleteMarker' && binding.key === 'Delete' && pressed.key === 'Backspace') {
    return !binding.ctrl && !binding.alt && !binding.shift && !binding.meta
      && !pressed.ctrl && !pressed.alt && !pressed.shift && !pressed.meta;
  }
  if (!standardZoom(binding) || binding.alt !== pressed.alt ||
      binding.ctrl !== (pressed.ctrl || !!pressed.meta) || (pressed.meta && pressed.ctrl)) return false;
  if (binding.key === 'Equal') return key === '+' || key === '=' || pressed.key === 'Equal' || pressed.key === 'NumpadAdd';
  if (binding.key === 'Minus') return key === '-' || key === '_' || pressed.key === 'Minus' || pressed.key === 'NumpadSubtract';
  return key === '0' || (!pressed.shift && (pressed.key === 'Digit0' || pressed.key === 'Numpad0'));
}

export function matchViewHotkey(event: KeyboardEvent, bindings: ViewHotkeyBinding[]) {
  if (event.defaultPrevented || event.isComposing || !document.hasFocus() ||
      controlUsesKey(document.activeElement, event.key)) return;
  const pressed = hotkeyBindingFromEvent(event);
  if (!pressed) return;
  // An explicitly assigned combination always wins over a convenience alias.
  return (bindings.find(binding => sameHotkey(binding, pressed))
    ?? bindings.find(binding => alternateKey(binding, pressed, event.key)))?.action;
}

export function formatKeyDisplay({ key: k, action }: KeyBinding & { action?: string }): string {
  if (!k) return '';
  if (k === 'Equal' && action?.includes('ZoomIn')) return '+';
  const map: Record<string, string> = {
    'Space': 'Space',
    'ArrowUp': 'Up',
    'ArrowDown': 'Down',
    'ArrowLeft': 'Left',
    'ArrowRight': 'Right',
    'Escape': 'Esc',
    'Enter': 'Enter',
    'Tab': 'Tab',
    'Backspace': 'Backspace',
    'Delete': 'Del',
    'Insert': 'Ins',
    'Home': 'Home',
    'End': 'End',
    'PageUp': 'PgUp',
    'PageDown': 'PgDn',
    'Control': 'Ctrl',
    'Shift': 'Shift',
    'Alt': 'Alt',
    'Meta': 'Win'
  };
  if (k === 'Meta') return /Mac|iPhone|iPad/.test(navigator.platform) ? 'Cmd' : 'Super';
  if (/^Key[A-Z]$/.test(k)) return k.slice(3);
  if (/^Digit[0-9]$/.test(k)) return k.slice(5);
  const punctuation: Record<string, string> = { Minus: '-', Equal: '=', BracketLeft: '[',
    BracketRight: ']', Backslash: '\\', Semicolon: ';', Quote: "'", Comma: ',', Period: '.', Slash: '/', Backquote: '`' };
  return punctuation[k] || map[k] || (k.length === 1 ? k.toUpperCase() : k);
}

export function viewHotkeyTitle(settings: Pick<AppSettings, 'inAppHotkeysEnabled' | 'sheetHotkeys' | 'pianoRollHotkeys'>,
  action: ViewHotkeyBinding['action'], label: string, wheel?: string) {
  const bindings = action.startsWith('Sheet') ? settings.sheetHotkeys : settings.pianoRollHotkeys;
  const binding = settings.inAppHotkeysEnabled && bindings.find(item => item.action === action);
  const shortcuts: string[] = [];
  if (binding && binding.key) {
    const mac = /Mac|iPhone|iPad/.test(globalThis.navigator?.platform ?? '');
    const useCommand = mac && binding.ctrl && standardZoom(binding);
    const key = formatKeyDisplay(binding);
    shortcuts.push([(binding.meta || useCommand) && (mac ? 'Cmd' : 'Super'), binding.ctrl && !useCommand && 'Ctrl',
      binding.alt && 'Alt', binding.shift && 'Shift', key].filter(Boolean).join('+'));
  }
  if (wheel) shortcuts.push(wheel);
  return shortcuts.length ? label + ' (' + shortcuts.join(', ') + ')' : label;
}

/** Let text editing and keyboard-operable controls handle their own keys. */
export function controlUsesKey(target: Element | null, key: string) {
  if (!target) return false;
  // The sheet uses a read-only textarea for native selection and copying.
  if (target.closest('input, textarea:not([readonly]), select, [contenteditable]:not([contenteditable="false"]), [role="textbox"], ' +
    '[role="dialog"], [role="menu"], [role="listbox"], [role="slider"], [aria-expanded="true"][aria-haspopup]')) return true;
  if (key === 'Enter' && target.closest('[role="row"]')) return true;
  return (key === ' ' || key === 'Enter' || key.startsWith('Arrow') || key === 'Home' || key === 'End') &&
    !!target.closest('button, a, [role="button"], [role="switch"], [role="checkbox"], [role="radio"], [role="tab"], [role="option"]');
}
