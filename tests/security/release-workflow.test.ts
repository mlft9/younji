// @vitest-environment node
//
// Garde-fou du workflow de release (ADR-048) : ces tests échouent si la clé de signature des mises
// à jour devient accessible au-delà de la seule étape de signature, ou si la publication perd ses
// verrous (tag uniquement, approbation, brouillon). Toute modification volontaire passe par une
// décision du porteur et un nouvel ADR, jamais par une simple retouche de ce test.
import { readFileSync } from 'node:fs';

import { describe, expect, it } from 'vitest';

const root = new URL('../../', import.meta.url);
const read = (path: string) => readFileSync(new URL(path, root), 'utf8');

const release = read('.github/workflows/release.yml');

/** Découpe la section `jobs:` en blocs, un par job (indentation de deux espaces). */
function jobs(workflow: string): Map<string, string> {
  const section = workflow.slice(workflow.indexOf('\njobs:\n'));
  const result = new Map<string, string>();
  const matches = [...section.matchAll(/^ {2}([A-Za-z0-9_-]+):\s*$/gm)];
  matches.forEach((match, i) => {
    const next = matches[i + 1];
    result.set(match[1] ?? '', section.slice(match.index, next ? next.index : undefined));
  });
  return result;
}

/** Découpe un job en étapes (`      - …`). */
function steps(job: string): string[] {
  return job.split(/^ {6}- /m).slice(1);
}

const SECRET = /secrets\.TAURI_SIGNING_PRIVATE_KEY/;

describe('workflow de release', () => {
  const byJob = jobs(release);

  it('ne se déclenche que sur un tag v*', () => {
    const trigger = release.slice(release.indexOf('\non:'), release.indexOf('\npermissions:'));
    expect(trigger).toMatch(/push:\s*\n\s*tags: \['v\*'\]/);
    expect(trigger).not.toMatch(/branches|pull_request|workflow_dispatch|workflow_run|schedule/);
    expect(release).not.toMatch(/pull_request_target/);
  });

  it('reste en lecture seule par défaut', () => {
    expect(release).toMatch(/^permissions:\s*\n {2}contents: read\s*$/m);
  });

  it('a les jobs attendus', () => {
    expect([...byJob.keys()]).toEqual(['verify', 'build', 'sign', 'sbom', 'publish']);
  });

  it('génère les SBOM sans secret ni droit, et ne les publie que sous les noms attendus (ADR-052)', () => {
    const sbom = byJob.get('sbom') ?? '';
    expect(sbom).not.toMatch(/secrets\.|environment:|^ {4}permissions:/m);
    expect(sbom).toMatch(/cargo install cargo-cyclonedx --locked --version/);
    expect(sbom).toMatch(/npm sbom [^\n]*--package-lock-only/);

    // Les fichiers de ce job (outil tiers) n'arrivent jamais directement dans release-assets.
    const publish = byJob.get('publish') ?? '';
    const download = steps(publish).find((step) => /name: sbom\s*$/m.test(step)) ?? '';
    expect(download).toMatch(/path: sbom-assets\s*$/m);
    const copy = steps(publish).find((step) => step.includes('Ajouter les SBOM')) ?? '';
    expect(copy).toMatch(/if \[ -e "release-assets\/\$name" \]/);
    expect(copy).toMatch(/! -type f/);
    // Ajoutées avant les empreintes et l'attestation, qui les couvrent.
    expect(publish.indexOf('Ajouter les SBOM')).toBeLessThan(publish.indexOf('sha256sum'));
    expect(publish.indexOf('Ajouter les SBOM')).toBeLessThan(publish.indexOf('actions/attest@'));
  });

  it("n'expose la clé qu'à une seule étape, dans le job « sign » protégé par l'environnement", () => {
    for (const [name, job] of byJob) {
      if (name !== 'sign') expect(job, name).not.toMatch(SECRET);
    }
    const sign = byJob.get('sign') ?? '';
    expect(sign).toMatch(/^ {4}environment: release\s*$/m);
    expect(sign).not.toMatch(/^ {4}permissions:/m);

    const withSecret = steps(sign).filter((step) =>
      step.includes('secrets.TAURI_SIGNING_PRIVATE_KEY'),
    );
    expect(withSecret).toHaveLength(1);
    const [step = ''] = withSecret;
    // Variables d'environnement d'étape, et seule la CLI Tauri est lancée.
    expect(step).toMatch(
      /env:\s*\n\s*TAURI_SIGNING_PRIVATE_KEY: \$\{\{ secrets\.TAURI_SIGNING_PRIVATE_KEY \}\}/,
    );
    expect(step).toMatch(/npx --no-install tauri signer sign --app-version/);
    expect(step).not.toMatch(/npm (ci|install|run)|cargo|node |uses:/);
  });

  it("aucun autre job n'utilise l'environnement « release »", () => {
    expect(release.match(/environment: release/g)).toHaveLength(1);
  });

  it('compile sans cache ni script npm, avec Cargo.lock imposé', () => {
    const build = byJob.get('build') ?? '';
    expect(build).toMatch(/npm ci --ignore-scripts/);
    expect(build).toMatch(/-- --locked/);
    expect(release).not.toMatch(/rust-cache|cache: npm|actions\/cache/);
    // setup-node active seul le cache npm si package.json déclare packageManager : coupé partout.
    const setupNode = release.match(/actions\/setup-node@/g) ?? [];
    const noCache = release.match(/package-manager-cache: false/g) ?? [];
    expect(setupNode.length).toBeGreaterThan(0);
    expect(noCache).toHaveLength(setupNode.length);
  });

  it('vérifie les signatures avant de créer une release en brouillon', () => {
    const publish = byJob.get('publish') ?? '';
    const manifest = publish.indexOf('node scripts/release.ts manifest');
    const create = publish.indexOf('gh release create');
    expect(manifest).toBeGreaterThan(-1);
    expect(create).toBeGreaterThan(manifest);
    expect(publish.slice(create)).toMatch(/--draft/);
    expect(publish.slice(create)).toMatch(/--verify-tag/);
  });

  it('épingle chaque action par SHA complet et ne garde pas les identifiants git', () => {
    const uses = [...release.matchAll(/uses: (\S+)/g)].map((match) => match[1] ?? '');
    expect(uses.length).toBeGreaterThan(0);
    for (const action of uses) expect(action).toMatch(/^actions\/[a-z-]+@[0-9a-f]{40}$/);
    const checkouts = release.match(/actions\/checkout@/g) ?? [];
    const noCredentials = release.match(/persist-credentials: false/g) ?? [];
    expect(noCredentials).toHaveLength(checkouts.length);
  });

  it("n'interpole aucune expression directement dans un script", () => {
    for (const job of byJob.values()) {
      for (const step of steps(job)) {
        const run = /run: [|>]?\s*\n?([\s\S]*)/.exec(step)?.[1] ?? '';
        expect(run).not.toMatch(/\$\{\{/);
      }
    }
  });
});

describe('workflow de build', () => {
  it('ne se déclenche plus sur les tags (release.yml s’en charge)', () => {
    const build = read('.github/workflows/build.yml');
    expect(build).not.toMatch(/tags:/);
    expect(build).not.toMatch(/secrets\./);
  });
});
