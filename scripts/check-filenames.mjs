// Refuse les noms de fichiers suivis par Git que Windows n'accepte pas. Un seul suffit à faire
// échouer la récupération du dépôt sous Windows, alors que la CI des PR ne tourne que sous Linux.
// Usage : node scripts/check-filenames.mjs
import { spawnSync } from 'node:child_process';

// Noms de périphériques, réservés même suivis d'une extension (nul.txt).
const RESERVED = /^(con|prn|aux|nul|com[0-9¹²³]|lpt[0-9¹²³]|conin\$|conout\$) *(\.|$)/i;
// Caractères interdits, puis point ou espace final.
const FORBIDDEN = /[<>:"|?*\\\x00-\x1f]|[. ]$/;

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
console.log(`${paths.length} noms de fichiers valides sous Windows.`);
