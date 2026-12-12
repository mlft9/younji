// Assemble le site de présentation (site/) dans dist-site/, prêt pour GitHub Pages.
//
// Les captures et le logo ne sont pas dupliqués dans site/ : on les reprend de docs/images/ et
// src-tauri/icons/, pour qu'une seule source fasse foi. Script portable (Windows et Linux).
// Aperçu local : `npm run site:build`, puis ouvrir dist-site/index.html dans un navigateur.
import { cpSync, mkdirSync, rmSync } from 'node:fs';
import { join } from 'node:path';

const root = process.cwd();
const out = join(root, 'dist-site');

rmSync(out, { recursive: true, force: true });
cpSync(join(root, 'site'), out, { recursive: true });

const images = join(out, 'images');
mkdirSync(images, { recursive: true });
for (const name of ['terminal.png', 'hotes.png', 'sftp.png', 'cles.png', 'tofu.png']) {
  cpSync(join(root, 'docs', 'images', name), join(images, name));
}
cpSync(join(root, 'src-tauri', 'icons', 'app-icon.svg'), join(images, 'logo.svg'));
cpSync(join(root, 'src-tauri', 'icons', '64x64.png'), join(images, 'icon-64.png'));

console.log(`Site assemblé dans ${out}`);
