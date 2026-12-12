// Outils du workflow de release signée (ADR-048), sans aucune dépendance.
//
// Exécuté directement par Node (suppression des types TypeScript, Node ≥ 22.18) :
//   node scripts/release.ts verify-version --tag v0.2.0
//   node scripts/release.ts manifest --tag v0.2.0 --dir release-assets --repo mlft9/younji
//
// `manifest` vérifie chaque signature minisign avec la clé publique de `tauri.conf.json`
// AVANT d'écrire `latest.json` : une release signée avec une autre clé (secret mal renseigné,
// rotation oubliée) ou sans la version signée exigée par `requireSignedVersion` est refusée ici,
// plutôt que d'être découverte par les utilisateurs au moment d'installer la mise à jour.
import { createHash, createPublicKey, verify } from 'node:crypto';
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';

/** Longueur maximale des notes de version, alignée sur la borne de l'application (SECURITE.md §7). */
export const NOTES_MAX = 4000;

const SEMVER = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$/;
/** Noms de fichiers publiés : caractères sûrs uniquement (pas d'espace, pas de séparateur). */
const SAFE_FILE = /^[A-Za-z0-9][A-Za-z0-9._-]*$/;
const REPO = /^[A-Za-z0-9-]+\/[A-Za-z0-9._-]+$/;

export class ReleaseError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'ReleaseError';
  }
}

/** Extrait la version d'un tag `vX.Y.Z[-pre]`, ou lève une erreur. */
export function versionFromTag(tag: string): string {
  const version = tag.startsWith('v') ? tag.slice(1) : '';
  if (!SEMVER.test(version)) {
    throw new ReleaseError(`tag invalide « ${tag} » : attendu vX.Y.Z (SemVer)`);
  }
  return version;
}

/** Vérifie que toutes les versions déclarées du projet égalent celle du tag. */
export function checkVersions(tag: string, versions: Record<string, string | undefined>): string {
  const expected = versionFromTag(tag);
  const mismatches = Object.entries(versions)
    .filter(([, value]) => value !== expected)
    .map(([source, value]) => `${source} = ${value ?? '(absente)'}`);
  if (mismatches.length > 0) {
    throw new ReleaseError(
      `la version ne correspond pas au tag ${tag} : ${mismatches.join(', ')}. ` +
        'Lance /release pour synchroniser les numéros de version avant de créer le tag.',
    );
  }
  return expected;
}

/** Lit les numéros de version du projet (package.json, Cargo.toml, tauri.conf.json s'il en a un). */
export function readProjectVersions(root: string): Record<string, string | undefined> {
  const pkg = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8')) as { version?: string };
  const tauri = JSON.parse(readFileSync(join(root, 'src-tauri', 'tauri.conf.json'), 'utf8')) as {
    version?: string;
  };
  const cargo = readFileSync(join(root, 'Cargo.toml'), 'utf8');
  const section =
    /^\[workspace\.package\]\s*$([\s\S]*?)(?=^\[|$(?![\s\S]))/m.exec(cargo)?.[1] ?? '';
  const cargoVersion = /^version\s*=\s*"([^"]*)"\s*$/m.exec(section)?.[1];
  const versions: Record<string, string | undefined> = {
    'package.json': pkg.version,
    'Cargo.toml [workspace.package]': cargoVersion,
  };
  // Sans champ « version », Tauri reprend celle de package.json : rien de plus à comparer.
  if (tauri.version !== undefined) versions['src-tauri/tauri.conf.json'] = tauri.version;
  return versions;
}

/** Lit la clé publique de mise à jour (base64 d'un fichier de clé minisign) dans tauri.conf.json. */
export function readUpdaterPubkey(root: string): string {
  const conf = JSON.parse(readFileSync(join(root, 'src-tauri', 'tauri.conf.json'), 'utf8')) as {
    plugins?: { updater?: { pubkey?: string } };
  };
  const pubkey = conf.plugins?.updater?.pubkey ?? '';
  if (pubkey.trim() === '') {
    throw new ReleaseError('clé publique de mise à jour absente de tauri.conf.json');
  }
  return pubkey;
}

function decodeBase64(value: string, what: string): Buffer {
  const trimmed = value.trim();
  if (!/^[A-Za-z0-9+/]+={0,2}$/.test(trimmed)) {
    throw new ReleaseError(`${what} : base64 invalide`);
  }
  return Buffer.from(trimmed, 'base64');
}

/**
 * Lignes d'un fichier minisign, lues par position comme le fait `minisign-verify` côté
 * application : seul un retour à la ligne final est ignoré, aucune ligne vide n'est sautée.
 */
function minisignLines(text: string): string[] {
  return text
    .replace(/\r?\n$/, '')
    .split('\n')
    .map((line) => line.replace(/\r$/, ''));
}

function ed25519Key(raw: Buffer) {
  return createPublicKey({
    key: { kty: 'OKP', crv: 'Ed25519', x: raw.toString('base64url') },
    format: 'jwk',
  });
}

/**
 * Vérifie une signature minisign telle que la produit `tauri signer` et l'attend l'application
 * (`minisign-verify`, appelée par tauri-plugin-updater) :
 * - `pubkeyB64` : base64 du fichier de clé publique (valeur de `plugins.updater.pubkey`) ;
 * - `signatureB64` : base64 du fichier de signature (contenu d'un `.sig`).
 * Contrôle l'identifiant de clé, la signature du fichier (Ed25519, préhachée en BLAKE2b-512 pour
 * l'algorithme « ED »), puis la signature globale qui couvre le commentaire de confiance.
 * Renvoie le commentaire de confiance, authentifié à ce stade.
 */
export function verifyMinisign(data: Buffer, signatureB64: string, pubkeyB64: string): string {
  const keyLines = minisignLines(decodeBase64(pubkeyB64, 'clé publique').toString('utf8'));
  const key = decodeBase64(keyLines[1] ?? '', 'clé publique');
  if (key.length !== 42 || key.subarray(0, 2).toString('latin1') !== 'Ed') {
    throw new ReleaseError('clé publique minisign mal formée');
  }

  const sigLines = minisignLines(decodeBase64(signatureB64, 'signature').toString('utf8'));
  const sig = decodeBase64(sigLines[1] ?? '', 'signature');
  const trustedLine = sigLines[2] ?? '';
  const globalSig = decodeBase64(sigLines[3] ?? '', 'signature globale');
  const prefix = 'trusted comment: ';
  if (sig.length !== 74 || globalSig.length !== 64 || !trustedLine.startsWith(prefix)) {
    throw new ReleaseError('signature minisign mal formée');
  }

  const algorithm = sig.subarray(0, 2).toString('latin1');
  if (algorithm !== 'Ed' && algorithm !== 'ED') {
    throw new ReleaseError(`algorithme de signature inconnu (${algorithm})`);
  }
  if (!sig.subarray(2, 10).equals(key.subarray(2, 10))) {
    throw new ReleaseError(
      'signature produite par une autre clé que celle de tauri.conf.json (identifiant différent)',
    );
  }

  const publicKey = ed25519Key(key.subarray(10, 42));
  const signature = sig.subarray(10, 74);
  const message = algorithm === 'ED' ? createHash('blake2b512').update(data).digest() : data;
  if (!verify(null, message, publicKey, signature)) {
    throw new ReleaseError('signature du fichier invalide');
  }

  const trustedComment = trustedLine.slice(prefix.length);
  const globalMessage = Buffer.concat([signature, Buffer.from(trustedComment, 'utf8')]);
  if (!verify(null, globalMessage, publicKey, globalSig)) {
    throw new ReleaseError('signature du commentaire de confiance invalide');
  }
  return trustedComment;
}

/** Version inscrite par la CLI Tauri dans le commentaire de confiance (`…\tversion:1.2.3`). */
export function signedVersion(trustedComment: string): string | undefined {
  for (const field of trustedComment.split('\t')) {
    if (field.startsWith('version:')) return field.slice('version:'.length);
  }
  return undefined;
}

/** Installeurs pris en charge par la mise à jour intégrée, avec leurs clés dans latest.json. */
const UPDATABLE: readonly { suffix: string; keys: readonly string[]; required: boolean }[] = [
  // NSIS : installeur par défaut sous Windows, donc aussi la clé générique `windows-x86_64`.
  { suffix: '-setup.exe', keys: ['windows-x86_64-nsis', 'windows-x86_64'], required: true },
  { suffix: '.msi', keys: ['windows-x86_64-msi'], required: false },
  // AppImage : seul format Linux qui se remplace lui-même, d'où la clé générique `linux-x86_64`.
  { suffix: '.AppImage', keys: ['linux-x86_64-appimage', 'linux-x86_64'], required: true },
  { suffix: '.deb', keys: ['linux-x86_64-deb'], required: false },
];

export interface ManifestInput {
  tag: string;
  repo: string;
  notes: string;
  pubDate: string;
  pubkey: string;
  /** Contenu du dossier des fichiers de la release : nom → lecture paresseuse des octets. */
  files: Map<string, () => Buffer>;
}

export interface PlatformEntry {
  url: string;
  signature: string;
}

export interface Manifest {
  version: string;
  notes: string;
  pub_date: string;
  platforms: Record<string, PlatformEntry>;
}

/** Construit latest.json après avoir vérifié chaque signature et la version qu'elle porte. */
export function buildManifest(input: ManifestInput): Manifest {
  const version = versionFromTag(input.tag);
  if (!REPO.test(input.repo)) throw new ReleaseError(`dépôt invalide « ${input.repo} »`);
  if (Number.isNaN(Date.parse(input.pubDate)))
    throw new ReleaseError('date de publication invalide');

  for (const name of input.files.keys()) {
    if (!SAFE_FILE.test(name)) throw new ReleaseError(`nom de fichier refusé « ${name} »`);
    // Tout installeur publié doit être signé, même s'il n'est pas dans latest.json.
    if (UPDATABLE.some((kind) => name.endsWith(kind.suffix)) && !input.files.has(`${name}.sig`)) {
      throw new ReleaseError(`installeur non signé « ${name} »`);
    }
  }

  const platforms: Record<string, PlatformEntry> = {};
  for (const kind of UPDATABLE) {
    const candidates = [...input.files.keys()].filter(
      (name) => name.endsWith(kind.suffix) && input.files.has(`${name}.sig`),
    );
    if (candidates.length === 0) {
      if (kind.required) {
        throw new ReleaseError(`installeur « *${kind.suffix} » signé introuvable`);
      }
      continue;
    }
    if (candidates.length > 1) {
      throw new ReleaseError(
        `plusieurs installeurs « *${kind.suffix} » : ${candidates.join(', ')}`,
      );
    }
    const [name] = candidates;
    const readSig = input.files.get(`${name ?? ''}.sig`);
    const readFile = name === undefined ? undefined : input.files.get(name);
    if (name === undefined || readSig === undefined || readFile === undefined) continue;
    const signature = readSig().toString('utf8').trim();

    let trusted: string;
    try {
      trusted = verifyMinisign(readFile(), signature, input.pubkey);
    } catch (error) {
      throw new ReleaseError(`${name} : ${(error as Error).message}`);
    }
    const signed = signedVersion(trusted);
    if (signed?.replace(/^v/, '') !== version) {
      // L'application exige la version signée (requireSignedVersion) : elle refuserait la mise à jour.
      throw new ReleaseError(
        `${name} : version signée « ${signed ?? '(absente)'} » différente de ${version}`,
      );
    }

    const url = `https://github.com/${input.repo}/releases/download/${encodeURIComponent(input.tag)}/${name}`;
    for (const key of kind.keys) platforms[key] = { url, signature };
  }

  return {
    version,
    notes: truncate(input.notes.trim(), NOTES_MAX),
    pub_date: new Date(input.pubDate).toISOString(),
    platforms,
  };
}

function truncate(text: string, max: number): string {
  // Découpage en points de code, comme la borne côté application (Rust, `chars()`).
  const chars = Array.from(text);
  return chars.length <= max ? text : `${chars.slice(0, max - 1).join('')}…`;
}

/** Notes de version : section `## [version]` de CHANGELOG.md (obligatoire, voir /release). */
export function changelogSection(changelog: string, version: string): string {
  const lines = changelog.replace(/\r\n/g, '\n').split('\n');
  const start = lines.findIndex((line) => line.startsWith(`## [${version}]`));
  if (start === -1) {
    throw new ReleaseError(`section « ## [${version}] » absente de CHANGELOG.md`);
  }
  const rest = lines.slice(start + 1);
  const end = rest.findIndex((line) => line.startsWith('## '));
  const body = (end === -1 ? rest : rest.slice(0, end)).join('\n').trim();
  if (body === '') throw new ReleaseError(`section « ## [${version}] » vide dans CHANGELOG.md`);
  return body;
}

/**
 * Mention de la signature de code Windows, ajoutée aux notes de la page GitHub Releases, mais pas
 * aux notes de `latest.json` affichées dans l'application. Les installeurs Windows ne sont pas
 * signés (première demande SignPath Foundation refusée, nouvelle demande prévue plus tard) : le
 * texte le dit explicitement et ne reprend surtout pas la mention « Free code signing provided
 * by SignPath », qui laisserait croire le contraire. À mettre à jour si la signature devient active.
 */
export const SIGNING_NOTICE = [
  '---',
  '',
  "**Signature de code Windows** : les installeurs Windows de cette version **ne sont pas signés**, Windows SmartScreen peut donc afficher un avertissement. Vérifiez-les avec `SHA256SUMS.txt` et l'attestation de provenance (voir le README). Une nouvelle demande auprès du programme de signature open source de SignPath Foundation est prévue quand le projet aura plus de visibilité.",
  '',
  '*Windows code signing: the Windows installers of this release are **not signed**, so Windows SmartScreen may show a warning. Check them with `SHA256SUMS.txt` and the provenance attestation (see the README). A new application to the SignPath Foundation open source program is planned once the project is better known.*',
].join('\n');

/** Notes de la page GitHub Releases : section du CHANGELOG suivie de la mention de signature. */
export function releasePageNotes(notes: string): string {
  return `${notes}\n\n${SIGNING_NOTICE}\n`;
}

function main(argv: string[]): void {
  const { positionals, values } = parseArgs({
    args: argv,
    allowPositionals: true,
    options: {
      tag: { type: 'string' },
      dir: { type: 'string' },
      repo: { type: 'string' },
      out: { type: 'string' },
      'notes-out': { type: 'string' },
    },
  });
  const root = process.cwd();
  const tag = values.tag ?? '';

  switch (positionals[0]) {
    case 'verify-version': {
      const version = checkVersions(tag, readProjectVersions(root));
      readUpdaterPubkey(root);
      changelogSection(readFileSync(join(root, 'CHANGELOG.md'), 'utf8'), version);
      console.log(`Version ${version} cohérente avec le tag ${tag}.`);
      return;
    }
    case 'manifest': {
      const dir = values.dir ?? '';
      const version = versionFromTag(tag);
      const notes = changelogSection(readFileSync(join(root, 'CHANGELOG.md'), 'utf8'), version);
      const files = new Map<string, () => Buffer>();
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        if (entry.isFile()) files.set(entry.name, () => readFileSync(join(dir, entry.name)));
      }
      const manifest = buildManifest({
        tag,
        repo: values.repo ?? '',
        notes,
        pubDate: new Date().toISOString(),
        pubkey: readUpdaterPubkey(root),
        files,
      });
      writeFileSync(
        values.out ?? join(dir, 'latest.json'),
        `${JSON.stringify(manifest, null, 2)}\n`,
      );
      if (values['notes-out'] !== undefined)
        writeFileSync(values['notes-out'], releasePageNotes(notes));
      console.log(`latest.json écrit : ${Object.keys(manifest.platforms).join(', ')}.`);
      return;
    }
    default:
      throw new ReleaseError('commande attendue : verify-version ou manifest');
  }
}

// Exécuté en ligne de commande (et non importé par les tests).
const entry = process.argv[1];
if (entry !== undefined && import.meta.url === pathToFileURL(entry).href) {
  try {
    main(process.argv.slice(2));
  } catch (error) {
    console.error(`Erreur : ${(error as Error).message}`);
    process.exit(1);
  }
}
