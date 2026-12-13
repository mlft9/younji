// @vitest-environment node
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import { describe, expect, it } from 'vitest';

const read = (path: string) => readFileSync(resolve(process.cwd(), path), 'utf8');

/**
 * Les polices embarquées (OFL-1.1) doivent être accompagnées de leur copyright et du texte de
 * la licence : à la racine du dépôt, et dans l'application (copie servie depuis `public/`).
 */
describe('avis de tiers', () => {
  const notices = read('THIRD_PARTY_NOTICES.md');
  const pkg = JSON.parse(read('package.json')) as {
    dependencies?: Record<string, string>;
    devDependencies?: Record<string, string>;
  };
  const fonts = Object.keys({ ...pkg.dependencies, ...pkg.devDependencies }).filter((name) =>
    name.startsWith('@fontsource-variable/'),
  );

  it('est embarqué tel quel dans l’application', () => {
    expect(read('public/THIRD_PARTY_NOTICES.md')).toBe(notices);
  });

  it('cite chaque police embarquée avec son copyright d’origine', () => {
    expect(fonts.length).toBeGreaterThan(0);
    for (const name of fonts) {
      expect(notices).toContain(`\`${name}\``);
      const license = read(`node_modules/${name}/LICENSE`);
      const copyright = /^Copyright \d{4} [^(]+\([^)]+\)/.exec(license)?.[0];
      expect(copyright, name).toBeDefined();
      expect(notices).toContain(copyright ?? '');
    }
  });

  it('reproduit le texte de la licence OFL-1.1', () => {
    const license = read('node_modules/@fontsource-variable/inter/LICENSE');
    const ofl = license.slice(license.indexOf('This Font Software is licensed')).trim();
    expect(notices).toContain(ofl);
    expect(notices).toContain('SIL OPEN FONT LICENSE Version 1.1');
  });
});
