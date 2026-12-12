// @vitest-environment node
//
// Outils du workflow de release (scripts/release.ts, ADR-048) : contrôle de la version, vérification
// des signatures minisign et génération de latest.json. Les clés de test sont générées à
// l'exécution ; seuls des vecteurs publics de tauri-plugin-updater (clé publique jetable et
// signature) sont recopiés.
import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto';
import type { KeyObject } from 'node:crypto';
import { fileURLToPath } from 'node:url';

import { describe, expect, it } from 'vitest';

import {
  NOTES_MAX,
  SIGNING_NOTICE,
  buildManifest,
  changelogSection,
  checkVersions,
  readUpdaterPubkey,
  releasePageNotes,
  signedVersion,
  verifyMinisign,
  versionFromTag,
} from '../../scripts/release.ts';

const b64 = (text: string) => Buffer.from(text, 'utf8').toString('base64');

// Vecteur de tauri-plugin-updater 2.14.1 (tests « offline_tests ») : paire jetable générée par
// `tauri signer generate`, charge utile « test » signée avec `--app-version 2.0.0`.
const UPSTREAM_PUBKEY = b64(
  'untrusted comment: minisign public key: A49EF4746FA6E6D7\nRWTX5qZvdPSepDGWg2bz8n6ArQnBMwgQK1geVosorcbLzcunD+KJ+cYe',
);
const UPSTREAM_SIGNATURE = b64(
  'untrusted comment: signature from tauri secret key\nRUTX5qZvdPSepPF2zsjvP/L/TQtBLRnWRvaq+4omK1UEugtQp/USrGiI1v762sDy3id3aor7bRC9ETyeot6lMHHrWoZ5hjUM1Qc=\ntrusted comment: timestamp:1791649051\tfile:payload\tversion:2.0.0\nDDq2CLOEl5cQmC2eJRHlnZPVViOZsu1CjpPKQoei4A/XBfkDqGO0B+QMrcrHgEQ5qV3mne75tdFWhJpqUXh9AA==',
);

interface TestKey {
  pubkey: string;
  sign: (data: Buffer, trustedComment: string) => string;
}

/** Paire minisign générée à l'exécution, au format de `tauri signer` (préhachage BLAKE2b-512). */
function makeKey(keyId: Buffer = randomBytes(8)): TestKey {
  const { publicKey, privateKey } = generateKeyPairSync('ed25519');
  const raw = Buffer.from(publicKey.export({ format: 'jwk' }).x ?? '', 'base64url');
  const pub = Buffer.concat([Buffer.from('Ed'), keyId, raw]).toString('base64');
  return {
    pubkey: b64(`untrusted comment: minisign public key\n${pub}\n`),
    sign: (data, trustedComment) => minisign(privateKey, keyId, data, trustedComment),
  };
}

function minisign(key: KeyObject, keyId: Buffer, data: Buffer, trustedComment: string): string {
  const digest = createHash('blake2b512').update(data).digest();
  const signature = sign(null, digest, key);
  const global = sign(null, Buffer.concat([signature, Buffer.from(trustedComment)]), key);
  const line = Buffer.concat([Buffer.from('ED'), keyId, signature]).toString('base64');
  return b64(
    `untrusted comment: signature from tauri secret key\n${line}\ntrusted comment: ${trustedComment}\n${global.toString('base64')}\n`,
  );
}

describe('versionFromTag / checkVersions', () => {
  it('accepte un tag SemVer, pré-version comprise', () => {
    expect(versionFromTag('v0.2.0')).toBe('0.2.0');
    expect(versionFromTag('v1.0.0-rc.1')).toBe('1.0.0-rc.1');
  });

  it.each(['0.2.0', 'v0.2', 'v01.2.3', 'v0.2.0/../x', 'v0.2.0 ', 'release-1'])(
    'refuse le tag « %s »',
    (tag) => {
      expect(() => versionFromTag(tag)).toThrow(/tag invalide/);
    },
  );

  it('signale chaque source dont la version diffère du tag', () => {
    expect(() =>
      checkVersions('v0.2.0', { 'package.json': '0.2.0', 'Cargo.toml': '0.1.0', autre: undefined }),
    ).toThrow(/Cargo.toml = 0.1.0, autre = \(absente\)/);
    expect(checkVersions('v0.2.0', { 'package.json': '0.2.0', 'Cargo.toml': '0.2.0' })).toBe(
      '0.2.0',
    );
  });
});

describe('verifyMinisign', () => {
  it('valide le vecteur produit par `tauri signer` et renvoie le commentaire de confiance', () => {
    const trusted = verifyMinisign(Buffer.from('test'), UPSTREAM_SIGNATURE, UPSTREAM_PUBKEY);
    expect(signedVersion(trusted)).toBe('2.0.0');
  });

  it('refuse un fichier modifié', () => {
    expect(() => verifyMinisign(Buffer.from('tesT'), UPSTREAM_SIGNATURE, UPSTREAM_PUBKEY)).toThrow(
      /signature du fichier invalide/,
    );
  });

  it('refuse un commentaire de confiance modifié (version réécrite)', () => {
    const forged = Buffer.from(UPSTREAM_SIGNATURE, 'base64')
      .toString('utf8')
      .replace('version:2.0.0', 'version:9.0.0');
    expect(() => verifyMinisign(Buffer.from('test'), b64(forged), UPSTREAM_PUBKEY)).toThrow(
      /commentaire de confiance invalide/,
    );
  });

  it('refuse une signature faite avec une autre clé', () => {
    const other = makeKey();
    const signature = other.sign(Buffer.from('test'), 'version:2.0.0');
    expect(() => verifyMinisign(Buffer.from('test'), signature, UPSTREAM_PUBKEY)).toThrow(
      /autre clé/,
    );
  });

  it("refuse une autre clé qui usurpe l'identifiant de la bonne", () => {
    const keyId = Buffer.from('D7E6A66F74F49EA4', 'hex');
    const impostor = makeKey(keyId);
    const signature = impostor.sign(Buffer.from('test'), 'version:2.0.0');
    expect(() => verifyMinisign(Buffer.from('test'), signature, UPSTREAM_PUBKEY)).toThrow(
      /signature du fichier invalide/,
    );
  });

  it('refuse une ligne vide, comme minisign-verify côté application', () => {
    const lines = Buffer.from(UPSTREAM_SIGNATURE, 'base64').toString('utf8').split('\n');
    lines.splice(2, 0, '');
    expect(() =>
      verifyMinisign(Buffer.from('test'), b64(lines.join('\n')), UPSTREAM_PUBKEY),
    ).toThrow(/mal formée|base64 invalide/);
  });

  it('accepte un retour à la ligne final et des fins de ligne Windows', () => {
    const crlf = Buffer.from(UPSTREAM_SIGNATURE, 'base64').toString('utf8').replace(/\n/g, '\r\n');
    expect(
      signedVersion(verifyMinisign(Buffer.from('test'), b64(`${crlf}\r\n`), UPSTREAM_PUBKEY)),
    ).toBe('2.0.0');
  });

  it('refuse des entrées mal formées', () => {
    expect(() => verifyMinisign(Buffer.from('x'), 'pas du base64 !', UPSTREAM_PUBKEY)).toThrow(
      /base64 invalide/,
    );
    expect(() => verifyMinisign(Buffer.from('x'), b64('une ligne'), UPSTREAM_PUBKEY)).toThrow(
      /base64 invalide|mal formée/,
    );
  });
});

describe('buildManifest', () => {
  const key = makeKey();
  const nsis = Buffer.from('installeur nsis');
  const appimage = Buffer.from('appimage');
  const msi = Buffer.from('msi');

  function files(entries: Record<string, Buffer | string>): Map<string, () => Buffer> {
    return new Map(
      Object.entries(entries).map(([name, value]) => [
        name,
        () => (typeof value === 'string' ? Buffer.from(value) : value),
      ]),
    );
  }

  const base = {
    tag: 'v0.2.0',
    repo: 'mlft9/younji',
    notes: '### Ajouté\n- Une fonction.',
    pubDate: '2026-12-10T23:00:00Z',
    pubkey: key.pubkey,
  };

  it('produit latest.json avec une entrée par installeur signé', () => {
    const msiSig = key.sign(msi, 'timestamp:1\tversion:0.2.0');
    const manifest = buildManifest({
      ...base,
      files: files({
        'Younji_0.2.0_x64-setup.exe': nsis,
        'Younji_0.2.0_x64-setup.exe.sig': key.sign(nsis, 'timestamp:1\tversion:0.2.0'),
        'Younji_0.2.0_x64_fr-FR.msi': msi,
        'Younji_0.2.0_x64_fr-FR.msi.sig': `${msiSig}\n`,
        'Younji_0.2.0_amd64.AppImage': appimage,
        'Younji_0.2.0_amd64.AppImage.sig': key.sign(appimage, 'timestamp:1\tversion:0.2.0'),
        'Younji_0.2.0_amd64.deb': 'deb',
        'Younji_0.2.0_amd64.deb.sig': key.sign(Buffer.from('deb'), 'timestamp:1\tversion:0.2.0'),
        'SHA256SUMS.txt': 'sommes',
      }),
    });

    expect(manifest.version).toBe('0.2.0');
    expect(manifest.pub_date).toBe('2026-12-10T23:00:00.000Z');
    expect(Object.keys(manifest.platforms).sort()).toEqual([
      'linux-x86_64',
      'linux-x86_64-appimage',
      'linux-x86_64-deb',
      'windows-x86_64',
      'windows-x86_64-msi',
      'windows-x86_64-nsis',
    ]);
    expect(manifest.platforms['windows-x86_64']).toEqual(manifest.platforms['windows-x86_64-nsis']);
    expect(manifest.platforms['linux-x86_64']?.url).toBe(
      'https://github.com/mlft9/younji/releases/download/v0.2.0/Younji_0.2.0_amd64.AppImage',
    );
    expect(manifest.platforms['windows-x86_64-msi']?.signature).toBe(msiSig);
  });

  it('refuse une signature qui ne porte pas la version du tag', () => {
    expect(() =>
      buildManifest({
        ...base,
        files: files({
          'Younji_0.2.0_x64-setup.exe': nsis,
          'Younji_0.2.0_x64-setup.exe.sig': key.sign(nsis, 'timestamp:1\tversion:0.1.0'),
          'Younji_0.2.0_amd64.AppImage': appimage,
          'Younji_0.2.0_amd64.AppImage.sig': key.sign(appimage, 'timestamp:1\tversion:0.2.0'),
        }),
      }),
    ).toThrow(/version signée « 0.1.0 »/);
  });

  it('refuse une signature sans version (requireSignedVersion la rejetterait)', () => {
    expect(() =>
      buildManifest({
        ...base,
        files: files({
          'Younji_0.2.0_x64-setup.exe': nsis,
          'Younji_0.2.0_x64-setup.exe.sig': key.sign(nsis, 'timestamp:1\tfile:x'),
          'Younji_0.2.0_amd64.AppImage': appimage,
          'Younji_0.2.0_amd64.AppImage.sig': key.sign(appimage, 'timestamp:1\tversion:0.2.0'),
        }),
      }),
    ).toThrow(/\(absente\)/);
  });

  it('refuse un installeur signé par une autre clé', () => {
    const other = makeKey();
    expect(() =>
      buildManifest({
        ...base,
        files: files({
          'Younji_0.2.0_x64-setup.exe': nsis,
          'Younji_0.2.0_x64-setup.exe.sig': other.sign(nsis, 'version:0.2.0'),
          'Younji_0.2.0_amd64.AppImage': appimage,
          'Younji_0.2.0_amd64.AppImage.sig': key.sign(appimage, 'version:0.2.0'),
        }),
      }),
    ).toThrow(/x64-setup\.exe : .*autre clé/);
  });

  it('exige un installeur NSIS et une AppImage signés', () => {
    expect(() =>
      buildManifest({
        ...base,
        files: files({
          'Younji_0.2.0_x64-setup.exe': nsis,
          'Younji_0.2.0_x64-setup.exe.sig': key.sign(nsis, 'version:0.2.0'),
        }),
      }),
    ).toThrow(/\.AppImage » signé introuvable/);
  });

  it.each(['autre.AppImage', 'Younji_0.2.0_amd64.deb', 'autre-setup.exe', 'x.msi'])(
    'refuse de publier un installeur sans signature (%s)',
    (unsigned) => {
      expect(() =>
        buildManifest({
          ...base,
          files: files({
            'Younji_0.2.0_x64-setup.exe': nsis,
            'Younji_0.2.0_x64-setup.exe.sig': key.sign(nsis, 'version:0.2.0'),
            'Younji_0.2.0_amd64.AppImage': appimage,
            'Younji_0.2.0_amd64.AppImage.sig': key.sign(appimage, 'version:0.2.0'),
            [unsigned]: 'x',
          }),
        }),
      ).toThrow(/installeur non signé/);
    },
  );

  it('refuse plusieurs installeurs du même type', () => {
    expect(() =>
      buildManifest({
        ...base,
        files: files({
          'a-setup.exe': nsis,
          'a-setup.exe.sig': key.sign(nsis, 'version:0.2.0'),
          'b-setup.exe': nsis,
          'b-setup.exe.sig': key.sign(nsis, 'version:0.2.0'),
        }),
      }),
    ).toThrow(/plusieurs installeurs/);
  });

  it.each(['../evil-setup.exe', 'a b-setup.exe', '.cache', 'x?y.msi'])(
    'refuse le nom de fichier « %s »',
    (name) => {
      expect(() => buildManifest({ ...base, files: files({ [name]: 'x' }) })).toThrow(
        /nom de fichier refusé/,
      );
    },
  );

  it('refuse un dépôt ou une date invalides', () => {
    expect(() => buildManifest({ ...base, repo: 'evil.com/x/y', files: files({}) })).toThrow(
      /dépôt invalide/,
    );
    expect(() => buildManifest({ ...base, pubDate: 'hier', files: files({}) })).toThrow(/date/);
  });

  it('borne les notes de version', () => {
    const manifest = buildManifest({
      ...base,
      notes: 'é'.repeat(NOTES_MAX + 50),
      files: files({
        'Younji_0.2.0_x64-setup.exe': nsis,
        'Younji_0.2.0_x64-setup.exe.sig': key.sign(nsis, 'version:0.2.0'),
        'Younji_0.2.0_amd64.AppImage': appimage,
        'Younji_0.2.0_amd64.AppImage.sig': key.sign(appimage, 'version:0.2.0'),
      }),
    });
    expect(Array.from(manifest.notes)).toHaveLength(NOTES_MAX);
  });
});

describe('changelogSection', () => {
  const changelog = [
    '# Journal',
    '',
    '## [Non publié]',
    '',
    '## [0.2.0] - 2026-12-11',
    '',
    '### Ajouté',
    '- Releases signées.',
    '',
    '## [0.1.0] - 2026-11-01',
    '- Première version.',
  ].join('\r\n');

  it('extrait la section de la version, sans les suivantes', () => {
    expect(changelogSection(changelog, '0.2.0')).toBe('### Ajouté\n- Releases signées.');
  });

  it('exige que la section existe', () => {
    expect(() => changelogSection(changelog, '0.3.0')).toThrow(/absente de CHANGELOG/);
  });
});

describe('clé publique embarquée', () => {
  // Épinglage de la paire de production (ADR-049) : changer de clé est une décision du porteur,
  // tracée par un ADR, et doit aller de pair avec le secret de l'environnement « release ».
  it('est celle de la paire de production 12D3F3E3586D17B3', () => {
    const root = fileURLToPath(new URL('../../', import.meta.url));
    const text = Buffer.from(readUpdaterPubkey(root), 'base64').toString('utf8');
    const key = Buffer.from(text.split('\n')[1] ?? '', 'base64');
    const id = Buffer.from(key.subarray(2, 10)).reverse().toString('hex').toUpperCase();
    expect(id).toBe('12D3F3E3586D17B3');
  });
});

describe('notes de la page Releases', () => {
  it('disent que les installeurs ne sont pas signés, sans mention de signature SignPath', () => {
    const page = releasePageNotes('### Ajouté\n- Une fonction.');
    expect(page.startsWith('### Ajouté\n- Une fonction.\n\n---')).toBe(true);
    expect(page).toContain('**ne sont pas signés**');
    expect(SIGNING_NOTICE).toContain('**not signed**');
    expect(page).toContain('SHA256SUMS.txt');
    // La mention exigée par SignPath ne doit apparaître que sur des installeurs réellement signés.
    expect(page).not.toContain('Free code signing provided by');
    expect(page).not.toContain('pending');
    expect(page).not.toContain('en cours');
  });
});
