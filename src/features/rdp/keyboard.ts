// Clavier des sessions RDP intégrées (RDP-03). Younji envoie des **codes physiques** (scancodes
// PC/AT, jeu 1) : c'est le serveur qui applique la disposition (AZERTY, QWERTZ…). Le caractère
// produit par le navigateur n'est jamais utilisé, ce qui garantit les mêmes touches que sur un
// clavier branché au serveur.

/** Scancode et préfixe étendu (0xE0). */
export interface Scancode {
  scancode: number;
  extended: boolean;
}

const K = (scancode: number, extended = false): Scancode => ({ scancode, extended });

/** `KeyboardEvent.code` → scancode. Les touches absentes ne sont pas transmises. */
const SCANCODES: Readonly<Record<string, Scancode>> = {
  Escape: K(0x01),
  Digit1: K(0x02),
  Digit2: K(0x03),
  Digit3: K(0x04),
  Digit4: K(0x05),
  Digit5: K(0x06),
  Digit6: K(0x07),
  Digit7: K(0x08),
  Digit8: K(0x09),
  Digit9: K(0x0a),
  Digit0: K(0x0b),
  Minus: K(0x0c),
  Equal: K(0x0d),
  Backspace: K(0x0e),
  Tab: K(0x0f),
  KeyQ: K(0x10),
  KeyW: K(0x11),
  KeyE: K(0x12),
  KeyR: K(0x13),
  KeyT: K(0x14),
  KeyY: K(0x15),
  KeyU: K(0x16),
  KeyI: K(0x17),
  KeyO: K(0x18),
  KeyP: K(0x19),
  BracketLeft: K(0x1a),
  BracketRight: K(0x1b),
  Enter: K(0x1c),
  ControlLeft: K(0x1d),
  KeyA: K(0x1e),
  KeyS: K(0x1f),
  KeyD: K(0x20),
  KeyF: K(0x21),
  KeyG: K(0x22),
  KeyH: K(0x23),
  KeyJ: K(0x24),
  KeyK: K(0x25),
  KeyL: K(0x26),
  Semicolon: K(0x27),
  Quote: K(0x28),
  Backquote: K(0x29),
  ShiftLeft: K(0x2a),
  Backslash: K(0x2b),
  KeyZ: K(0x2c),
  KeyX: K(0x2d),
  KeyC: K(0x2e),
  KeyV: K(0x2f),
  KeyB: K(0x30),
  KeyN: K(0x31),
  KeyM: K(0x32),
  Comma: K(0x33),
  Period: K(0x34),
  Slash: K(0x35),
  ShiftRight: K(0x36),
  NumpadMultiply: K(0x37),
  AltLeft: K(0x38),
  Space: K(0x39),
  CapsLock: K(0x3a),
  F1: K(0x3b),
  F2: K(0x3c),
  F3: K(0x3d),
  F4: K(0x3e),
  F5: K(0x3f),
  F6: K(0x40),
  F7: K(0x41),
  F8: K(0x42),
  F9: K(0x43),
  F10: K(0x44),
  NumLock: K(0x45),
  ScrollLock: K(0x46),
  Numpad7: K(0x47),
  Numpad8: K(0x48),
  Numpad9: K(0x49),
  NumpadSubtract: K(0x4a),
  Numpad4: K(0x4b),
  Numpad5: K(0x4c),
  Numpad6: K(0x4d),
  NumpadAdd: K(0x4e),
  Numpad1: K(0x4f),
  Numpad2: K(0x50),
  Numpad3: K(0x51),
  Numpad0: K(0x52),
  NumpadDecimal: K(0x53),
  // Touche « < > » des claviers européens (ISO), indispensable en AZERTY.
  IntlBackslash: K(0x56),
  F11: K(0x57),
  F12: K(0x58),
  IntlRo: K(0x73),
  IntlYen: K(0x7d),
  NumpadEnter: K(0x1c, true),
  ControlRight: K(0x1d, true),
  NumpadDivide: K(0x35, true),
  PrintScreen: K(0x37, true),
  AltRight: K(0x38, true),
  Home: K(0x47, true),
  ArrowUp: K(0x48, true),
  PageUp: K(0x49, true),
  ArrowLeft: K(0x4b, true),
  ArrowRight: K(0x4d, true),
  End: K(0x4f, true),
  ArrowDown: K(0x50, true),
  PageDown: K(0x51, true),
  Insert: K(0x52, true),
  Delete: K(0x53, true),
  MetaLeft: K(0x5b, true),
  MetaRight: K(0x5c, true),
  ContextMenu: K(0x5d, true),
};

/** Scancode d'une touche physique, ou `null` si elle n'est pas transmise. */
export function scancodeOf(code: string): Scancode | null {
  return Object.hasOwn(SCANCODES, code) ? (SCANCODES[code] ?? null) : null;
}

/** Séquence Ctrl+Alt+Suppr (non capturable depuis la page : envoyée par un bouton). */
export const CTRL_ALT_DEL: readonly Scancode[] = [K(0x1d), K(0x38), K(0x53, true)];

/** Dispositions proposées (identifiants Windows, revérifiés par le cœur) ; libellés `rdpLayouts.<key>`. */
export const KEYBOARD_LAYOUTS = [
  { id: 0x040c, key: 'frFR' },
  { id: 0x080c, key: 'frBE' },
  { id: 0x100c, key: 'frCH' },
  { id: 0x0c0c, key: 'frCA' },
  { id: 0x0409, key: 'enUS' },
  { id: 0x0809, key: 'enGB' },
  { id: 0x0407, key: 'deDE' },
  { id: 0x0807, key: 'deCH' },
  { id: 0x0410, key: 'itIT' },
  { id: 0x0c0a, key: 'esES' },
  { id: 0x0816, key: 'ptPT' },
  { id: 0x0416, key: 'ptBR' },
  { id: 0x0413, key: 'nlNL' },
  { id: 0x0813, key: 'nlBE' },
] as const;

/** Valeur « automatique » du paramètre. */
export const AUTO_LAYOUT = 0;

export function isKeyboardLayout(value: unknown): value is number {
  return (
    value === AUTO_LAYOUT ||
    (typeof value === 'number' && KEYBOARD_LAYOUTS.some((layout) => layout.id === value))
  );
}

const BY_LANGUAGE: Readonly<Record<string, number>> = {
  'fr-be': 0x080c,
  'fr-ch': 0x100c,
  'fr-ca': 0x0c0c,
  fr: 0x040c,
  'en-gb': 0x0809,
  en: 0x0409,
  'de-ch': 0x0807,
  de: 0x0407,
  it: 0x0410,
  es: 0x0c0a,
  'pt-br': 0x0416,
  pt: 0x0816,
  'nl-be': 0x0813,
  nl: 0x0413,
};

/**
 * Disposition envoyée au serveur : celle choisie, ou celle déduite de la langue du système
 * (région d'abord, puis langue seule), anglais (États-Unis) à défaut.
 */
export function resolveLayout(setting: number, languages: readonly string[]): number {
  if (setting !== AUTO_LAYOUT && isKeyboardLayout(setting)) return setting;
  for (const language of languages) {
    const lower = language.toLowerCase();
    const exact = BY_LANGUAGE[lower];
    if (exact !== undefined) return exact;
    const base = BY_LANGUAGE[lower.split('-')[0] ?? ''];
    if (base !== undefined) return base;
  }
  return 0x0409;
}
