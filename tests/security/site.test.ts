// @vitest-environment node
//
// Garde-fou du site de présentation (site/) et de son workflow de publication (pages.yml) :
// site sans script ni ressource externe, CSP stricte sur chaque page, et droits Pages limités
// au seul job de déploiement.
import { readFileSync } from 'node:fs';

import { describe, expect, it } from 'vitest';

const root = new URL('../../', import.meta.url);
const read = (path: string) => readFileSync(new URL(path, root), 'utf8');

const pages = ['site/index.html', 'site/en/index.html'];
const EXPECTED_CSP =
  "default-src 'none'; style-src 'self'; img-src 'self'; base-uri 'none'; form-action 'none'; upgrade-insecure-requests";

describe('site de présentation', () => {
  for (const path of pages) {
    describe(path, () => {
      const html = read(path);

      it('pose la CSP stricte attendue', () => {
        const match = /http-equiv="Content-Security-Policy"\s+content="([^"]+)"/.exec(html);
        expect(match?.[1]).toBe(EXPECTED_CSP);
      });

      it("n'embarque aucun script ni gestionnaire d'événement", () => {
        expect(html).not.toMatch(/<script/i);
        expect(html).not.toMatch(/\son[a-z]+\s*=/i);
        expect(html).not.toMatch(/javascript:/i);
      });

      it("ne charge aucune ressource externe et n'utilise pas de style en ligne", () => {
        // Les liens de navigation (<a href>) et les <link rel="canonical|alternate"> peuvent
        // pointer vers une URL absolue : ils ne chargent rien. Les ressources, si.
        expect(html).not.toMatch(
          /<(img|iframe|object|embed|source|audio|video)\b[^>]*\ssrc="(https?:)?\/\//i,
        );
        for (const link of html.match(/<link\b[^>]*>/gi) ?? []) {
          if (/rel="(canonical|alternate)"/.test(link)) continue;
          expect(link).not.toMatch(/href="(https?:)?\/\//i);
        }
        expect(html).not.toMatch(/\sstyle="/i);
        expect(html).not.toMatch(/<style/i);
      });

      it("ne transmet pas l'adresse de la page aux sites liés", () => {
        expect(html).toContain('<meta name="referrer" content="no-referrer" />');
      });
    });
  }

  it("la feuille de style n'importe rien d'externe", () => {
    const css = read('site/style.css');
    expect(css).not.toMatch(/@import/i);
    expect(css).not.toMatch(/url\(\s*['"]?(https?:)?\/\//i);
  });
});

describe('workflow pages.yml', () => {
  const workflow = read('.github/workflows/pages.yml');

  it('est en lecture seule par défaut', () => {
    expect(workflow).toMatch(/^permissions:\n {2}contents: read\n/m);
  });

  it("n'accorde les droits Pages qu'au job de déploiement, sur main uniquement", () => {
    const deployIndex = workflow.indexOf('\n  deploy:\n');
    expect(deployIndex).toBeGreaterThan(0);
    const build = workflow.slice(0, deployIndex);
    const deploy = workflow.slice(deployIndex);
    expect(build).not.toMatch(/pages: write|id-token: write/);
    expect(deploy).toContain("if: github.ref == 'refs/heads/main'");
    expect(deploy).toMatch(/pages: write/);
    expect(deploy).toMatch(/id-token: write/);
  });

  it('ne se déclenche ni sur pull_request ni sur pull_request_target, et ne lit aucun secret', () => {
    expect(workflow).not.toMatch(/pull_request/);
    expect(workflow).not.toMatch(/secrets\./);
  });

  it('épingle chaque action par SHA complet', () => {
    const uses = [...workflow.matchAll(/uses:\s*(\S+)/g)].map((m) => m[1] ?? '');
    expect(uses.length).toBeGreaterThan(0);
    for (const ref of uses) expect(ref).toMatch(/@[0-9a-f]{40}$/);
  });
});
