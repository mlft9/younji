// Séquences d'échappement envoyées par un serveur malveillant, jouées dans le vrai xterm.js
// (sans rendu) : aucune ne doit toucher au presse-papiers ni renvoyer d'information au
// serveur (SECURITE.md §4.2).
import { Terminal } from '@xterm/xterm';
import { describe, expect, it, vi } from 'vitest';

import packageJson from '../../../package.json';

import terminalSource from './TerminalSession.ts?raw';

/** Écrit `data` dans le terminal et attend la fin de son analyse. */
function write(terminal: Terminal, data: string): Promise<void> {
  return new Promise((resolve) => {
    terminal.write(data, resolve);
  });
}

function setup() {
  // Mêmes options sensibles que TerminalSession.
  const terminal = new Terminal({ allowProposedApi: true, windowOptions: {} });
  const replies: string[] = [];
  terminal.onData((data) => replies.push(data));
  const clipboard = {
    writeText: vi.fn(() => Promise.resolve()),
    readText: vi.fn(() => Promise.resolve('secret-du-presse-papiers')),
  };
  Object.defineProperty(navigator, 'clipboard', { value: clipboard, configurable: true });
  return { terminal, replies, clipboard };
}

describe('séquences du serveur', () => {
  it('OSC 52 ne lit ni n’écrit le presse-papiers', async () => {
    const { terminal, replies, clipboard } = setup();
    await write(terminal, '\x1b]52;c;ZXZpbA==\x07'); // écriture « evil »
    await write(terminal, '\x1b]52;c;?\x07'); // lecture, réponse attendue par le serveur
    await write(terminal, '\x1b]52;p;?\x1b\\'); // variante avec ST
    expect(clipboard.writeText).not.toHaveBeenCalled();
    expect(clipboard.readText).not.toHaveBeenCalled();
    expect(replies).toEqual([]);
    terminal.dispose();
  });

  it('le titre et les réglages de fenêtre ne sont jamais renvoyés au serveur', async () => {
    const { terminal, replies } = setup();
    // Le titre est choisi par le serveur, puis redemandé : un serveur pourrait ainsi injecter
    // une commande dans l'entrée du shell (attaque classique des émulateurs).
    await write(terminal, '\x1b]2;;rm -rf ~\n\x07');
    await write(terminal, '\x1b[21t'); // titre de la fenêtre
    await write(terminal, '\x1b[20t'); // titre de l'icône
    await write(terminal, '\x1b[13t\x1b[14t\x1b[18t'); // position et taille
    expect(replies).toEqual([]);
    // Témoin : une requête permise (position du curseur) reçoit bien sa réponse, donc le test
    // capte les réponses du terminal.
    await write(terminal, '\x1b[6n');
    expect(replies).toEqual(['\x1b[1;1R']);
    terminal.dispose();
  });

  it('aucun addon presse-papiers n’est installé ni chargé', () => {
    const dependencies = Object.keys({
      ...packageJson.dependencies,
      ...packageJson.devDependencies,
    });
    expect(dependencies.filter((name) => name.includes('clipboard'))).toEqual([]);
    expect(terminalSource).not.toMatch(/ClipboardAddon|registerOscHandler\(\s*52/);
  });

  it('TerminalSession n’active aucun rapport de fenêtre', () => {
    // Les tests ci-dessus reprennent ces options : elles doivent rester celles de l'application.
    expect(terminalSource).toMatch(/windowOptions:\s*\{\s*\}/);
    expect(terminalSource).not.toMatch(/getWinTitle|getIconTitle|getWin\w*Size|getScreenSize/);
  });
});
