// @vitest-environment node
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import { describe, expect, it } from 'vitest';

import viteConfig from '../../vite.config';

const read = (path: string) => readFileSync(resolve(process.cwd(), path), 'utf8');
const css = read('src/index.css');
const mainSource = read('src/main.tsx');
const fontCss = (name: string) => read(`node_modules/@fontsource-variable/${name}/index.css`);

/**
 * Garde-fous de l'identité Aurore (étape 13bis, R1) : lisibilité des jetons de couleur et
 * polices servies en local. Lit les fichiers sources, sans navigateur.
 */

/** Variables `--nom: #hex;` d'un bloc CSS repéré par son sélecteur. */
function tokens(selector: string): Map<string, string> {
  const start = css.indexOf(`${selector} {`);
  expect(start, `bloc ${selector} introuvable`).toBeGreaterThanOrEqual(0);
  const body = css.slice(start, css.indexOf('\n}', start));
  const map = new Map<string, string>();
  for (const match of body.matchAll(/--([a-z-]+):\s*([^;]+);/g)) {
    const [, name, value] = match;
    if (name && value) map.set(name, value.trim());
  }
  return map;
}

function luminance(hex: string): number {
  const value = /^#([0-9a-f]{6})$/i.exec(hex)?.[1];
  if (!value) throw new Error(`couleur non hexadécimale : ${hex}`);
  const channels = [0, 2, 4].map((i) => {
    const c = parseInt(value.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  const [r = 0, g = 0, b = 0] = channels;
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x) as [number, number];
  return (hi + 0.05) / (lo + 0.05);
}

/** Couples texte / fond réellement utilisés par les composants. */
const PAIRS: readonly [text: string, background: string][] = [
  ['foreground', 'background'],
  ['card-foreground', 'card'],
  ['popover-foreground', 'popover'],
  ['muted-foreground', 'background'],
  ['muted-foreground', 'card'],
  ['muted-foreground', 'muted'],
  ['primary-foreground', 'primary'],
  ['secondary-foreground', 'secondary'],
  ['accent-foreground', 'accent'],
  ['destructive-foreground', 'destructive'],
  ['success-foreground', 'success'],
  ['warning-foreground', 'warning'],
  ['success', 'secondary'],
  ['warning', 'secondary'],
  ['success', 'card'],
  ['warning', 'card'],
  ['sidebar-foreground', 'sidebar'],
  ['sidebar-accent-foreground', 'sidebar-accent'],
];

describe.each([
  ['clair', ':root'],
  ['sombre', '.dark'],
])('jetons Aurore, thème %s', (_name, selector) => {
  const map = tokens(selector);

  it.each(PAIRS)('%s sur %s atteint 4,5:1', (text, background) => {
    const fg = map.get(text);
    const bg = map.get(background);
    expect(fg, `--${text}`).toBeDefined();
    expect(bg, `--${background}`).toBeDefined();
    expect(contrast(fg ?? '', bg ?? '')).toBeGreaterThanOrEqual(4.5);
  });

  it('le texte des actions principales reste lisible sur tout le dégradé', () => {
    const gradient = map.get('brand-gradient') ?? '';
    const stops = gradient.match(/#[0-9a-f]{6}/gi) ?? [];
    expect(stops.length).toBeGreaterThanOrEqual(2);
    const text = map.get('brand-foreground') ?? '';
    for (const stop of stops) expect(contrast(text, stop)).toBeGreaterThanOrEqual(4.5);
  });

  it('« vérifié », « à confirmer » et « refusé » diffèrent aussi par la luminosité', () => {
    const levels = ['success', 'warning', 'destructive'].map((name) =>
      luminance(map.get(name) ?? ''),
    );
    const [a = 0, b = 0, c = 0] = levels;
    // Écart minimal entre deux états, pour ne pas reposer sur la seule teinte.
    expect(Math.min(Math.abs(a - b), Math.abs(b - c), Math.abs(a - c))).toBeGreaterThan(0.02);
  });
});

describe('polices locales', () => {
  it.each(['inter', 'sora', 'jetbrains-mono'])(
    '@fontsource-variable/%s ne charge rien depuis Internet',
    (name) => {
      const source = fontCss(name);
      expect(source).toContain('@font-face');
      expect(source).not.toMatch(/url\(\s*['"]?(https?:)?\/\//i);
    },
  );

  it("l'application importe les trois polices", () => {
    for (const name of ['inter', 'sora', 'jetbrains-mono'])
      expect(mainSource).toContain(`import '@fontsource-variable/${name}';`);
  });
});

describe('construction', () => {
  it("n'intègre jamais une police en data: (bloquée par font-src 'self')", () => {
    const limit = viteConfig.build?.assetsInlineLimit;
    expect(typeof limit).toBe('function');
    if (typeof limit !== 'function') return;
    for (const file of ['a.woff2', 'a.woff', 'a.ttf', 'a.otf'])
      expect(limit(file, Buffer.alloc(16))).toBe(false);
    expect(limit('logo.png', Buffer.alloc(16))).toBeUndefined();
  });
});
