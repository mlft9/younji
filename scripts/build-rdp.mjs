// Compile le moteur RDP intégré (younji-rdp, workspace séparé : ADR-044) et le place :
// - à côté de l'exécutable de développement (target/<profil>/), pour `npm run tauri dev` ;
// - dans src-tauri/binaries/ avec le triplet de la cible, pour `bundle.externalBin`.
// Usage : node scripts/build-rdp.mjs [--release]
import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';

const release = process.argv.includes('--release');
const profile = release ? 'release' : 'debug';
const exe = process.platform === 'win32' ? '.exe' : '';
const targetDir = join('target', 'rdp-engine');

function run(command, args) {
  const result = spawnSync(command, args, { stdio: ['ignore', 'pipe', 'inherit'] });
  if (result.error || result.status !== 0) {
    console.error(`Échec de « ${command} ${args.join(' ')} »`);
    process.exit(result.status ?? 1);
  }
  return result.stdout.toString();
}

const host = /^host: (\S+)$/m.exec(run('rustc', ['-vV']))?.[1];
if (!host) {
  console.error('Triplet de la cible introuvable (rustc -vV).');
  process.exit(1);
}

const cargoArgs = [
  'build',
  '--locked',
  '--manifest-path',
  join('crates', 'rdp-engine', 'Cargo.toml'),
  '--target-dir',
  targetDir,
];
if (release) cargoArgs.push('--release');
const build = spawnSync('cargo', cargoArgs, { stdio: 'inherit' });
if (build.error || build.status !== 0) process.exit(build.status ?? 1);

const built = join(targetDir, profile, `younji-rdp${exe}`);
mkdirSync(join('src-tauri', 'binaries'), { recursive: true });
copyFileSync(built, join('src-tauri', 'binaries', `younji-rdp-${host}${exe}`));
mkdirSync(join('target', profile), { recursive: true });
copyFileSync(built, join('target', profile, `younji-rdp${exe}`));
console.log(`Moteur RDP prêt (${profile}, ${host}).`);
