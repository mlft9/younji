// Fuzzing léger de `parseOsc7` : des milliers de séquences aléatoires, générées avec une graine
// fixe (reproductible), construites à partir de fragments piégés. Le chemin vient du serveur.
import { describe, expect, it } from 'vitest';

import { parseOsc7 } from './osc7';

/** Générateur pseudo-aléatoire déterministe (mulberry32). */
function rng(seed: number) {
  let state = seed;
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const PIECES = [
  'file://',
  'hote',
  '/',
  '..',
  '%2F',
  '%00',
  '%0A',
  '%1B]52;c;?%07',
  '%E2%80%AE',
  '%F3%A0%80%81',
  '%',
  '%ZZ',
  '%C3',
  '\u001b',
  '\u202e',
  'é',
  'a'.repeat(1000),
];

describe('parseOsc7 (entrées aléatoires)', () => {
  it('ne rend que des chemins absolus, bornés et sans caractère piégé', () => {
    const random = rng(0x5eed);
    let accepted = 0;
    for (let i = 0; i < 20_000; i++) {
      const parts = Math.floor(random() * 12);
      let data = random() < 0.8 ? 'file://' : '';
      for (let j = 0; j < parts; j++) {
        data += PIECES[Math.floor(random() * PIECES.length)] ?? '';
      }
      const path = parseOsc7(data);
      if (path === null) continue;
      accepted++;
      expect(path.startsWith('/')).toBe(true);
      expect(path.length).toBeLessThanOrEqual(4096);
      // Contrôle, bidirectionnel, invisible ou étiquette Unicode : jamais accepté.
      // eslint-disable-next-line no-control-regex
      expect(path).not.toMatch(/[\u0000-\u001f\u007f-\u009f\u200b-\u200f\u202a-\u202e]/);
      expect(path).not.toMatch(/[\u{e0000}-\u{e007f}]/u);
    }
    // Le générateur produit aussi des séquences valides : le test vérifie quelque chose.
    expect(accepted).toBeGreaterThan(1000);
  });
});
