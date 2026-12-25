// Refuse les noms de fichiers suivis par Git que Windows n'accepte pas ou confond (casse). Un seul
// suffit à y bloquer la récupération du dépôt ou la compilation, alors que la CI des PR ne tourne
// que sous Linux.
// Usage : node scripts/check-filenames.mjs
import { spawnSync } from 'node:child_process';

// Noms de périphériques, réservés même suivis d'une extension (nul.txt).
const RESERVED = /^(con|prn|aux|nul|com[0-9¹²³]|lpt[0-9¹²³]|conin\$|conout\$) *(\.|$)/i;
// Caractères interdits, puis point ou espace final.
const FORBIDDEN = /[<>:"|?*\\\x00-\x1f]|[. ]$/;
// Extensions omises dans les imports : `./notes` peut désigner notes.ts ou Notes.tsx.
const MODULE_EXTENSION = /(\.d)?\.[cm]?[jt]sx?$/i;

const git = spawnSync('git', ['ls-files', '-z'], { maxBuffer: 64 * 1024 * 1024 });
if (git.error || git.status !== 0) {
  console.error('Échec de « git ls-files -z »');
  process.exit(1);
}

const paths = git.stdout.toString().split('\0').filter(Boolean);
const invalid = paths.filter((path) =>
  path.split('/').some((name) => RESERVED.test(name) || FORBIDDEN.test(name)),
);

if (invalid.length > 0) {
  console.error('Noms de fichiers interdits sous Windows, à renommer :');
  // JSON.stringify échappe les caractères de contrôle : un nom piégé ne peut pas injecter de ligne.
  for (const path of invalid) console.error(`  ${JSON.stringify(path)}`);
  process.exit(1);
}

// Chemins, extension de module omise, identiques à la casse près.
const byLowerCase = new Map();
for (const path of paths) {
  const name = path.replace(MODULE_EXTENSION, '');
  const key = name.toLowerCase();
  byLowerCase.set(key, (byLowerCase.get(key) ?? new Map()).set(name, path));
}
const confused = [...byLowerCase.values()].filter((names) => names.size > 1);

if (confused.length > 0) {
  console.error('Noms de fichiers confondus sous Windows (casse), à renommer :');
  for (const names of confused) console.error(`  ${JSON.stringify([...names.values()])}`);
  process.exit(1);
}
console.log(`${paths.length} noms de fichiers valides sous Windows.`);
