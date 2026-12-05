// @vitest-environment node
//
// La CLI Tauri refuse de lancer `tauri dev` et `tauri build` (donc les installeurs de
// `build.yml`) si les paquets npm `@tauri-apps/*` et la crate Rust `tauri` n'ont pas la même
// version majeure.mineure. La CI ne compile pas les installeurs : ce test bloque une mise à
// jour partielle (par exemple une PR Dependabot qui ne monte que le côté npm).
import { readFileSync } from 'node:fs';

import { describe, expect, it } from 'vitest';

const root = new URL('../../', import.meta.url);
const read = (path: string) => readFileSync(new URL(path, root), 'utf8');

/** Version installée d'un paquet npm, d'après `package-lock.json`. */
function npmVersion(name: string): string {
  const lock = JSON.parse(read('package-lock.json')) as {
    packages: Record<string, { version?: string }>;
  };
  const version = lock.packages[`node_modules/${name}`]?.version;
  if (!version) throw new Error(`${name} absent de package-lock.json`);
  return version;
}

/** Version verrouillée d'une crate, d'après `Cargo.lock`. */
function crateVersion(name: string): string {
  const match = new RegExp(`\\[\\[package\\]\\]\\nname = "${name}"\\nversion = "([^"]+)"`).exec(
    read('Cargo.lock'),
  );
  if (!match?.[1]) throw new Error(`${name} absent de Cargo.lock`);
  return match[1];
}

const minor = (version: string) => version.split('.').slice(0, 2).join('.');

describe('versions de Tauri', () => {
  it('npm (@tauri-apps/api, @tauri-apps/cli) et la crate tauri sont sur la même version mineure', () => {
    const crate = crateVersion('tauri');
    for (const pkg of ['@tauri-apps/api', '@tauri-apps/cli']) {
      expect(minor(npmVersion(pkg)), `${pkg} ${npmVersion(pkg)} / tauri ${crate}`).toBe(
        minor(crate),
      );
    }
  });
});
