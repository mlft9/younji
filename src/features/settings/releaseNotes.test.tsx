import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';

import * as ipc from '@/lib/ipc';
import type * as IpcModule from '@/lib/ipc';

import { ReleaseNotes } from './ReleaseNotes';
import { parseInline, parseReleaseNotes, safeHttpsUrl } from './parseReleaseNotes';

vi.mock('@/lib/ipc', async (importOriginal) => {
  const actual = await importOriginal<typeof IpcModule>();
  return { ...actual, openExternalUrl: vi.fn() };
});

describe('analyse des notes de version', () => {
  it('reconnaît titres, listes et paragraphes', () => {
    const blocks = parseReleaseNotes(
      '### Corrigé\n- un\n- deux\n  suite\n\nUn paragraphe\nsur deux lignes.',
    );
    expect(blocks).toEqual([
      { kind: 'heading', content: [{ kind: 'text', text: 'Corrigé' }] },
      {
        kind: 'list',
        items: [[{ kind: 'text', text: 'un' }], [{ kind: 'text', text: 'deux suite' }]],
      },
      { kind: 'paragraph', content: [{ kind: 'text', text: 'Un paragraphe sur deux lignes.' }] },
    ]);
  });

  it('reconnaît code, gras et liens https', () => {
    expect(parseInline('a `~/.ssh` **b** [c](https://example.org/x)')).toEqual([
      { kind: 'text', text: 'a ' },
      { kind: 'code', text: '~/.ssh' },
      { kind: 'text', text: ' ' },
      { kind: 'strong', text: 'b' },
      { kind: 'text', text: ' ' },
      { kind: 'link', text: 'c', url: 'https://example.org/x' },
    ]);
  });

  it('laisse en texte les liens dont le schéma n’est pas https', () => {
    for (const url of ['javascript:alert(1)', 'http://example.org', 'file:///etc/passwd', 'x']) {
      expect(safeHttpsUrl(url)).toBeNull();
      const parts = parseInline(`[t](${url})`);
      expect(parts.every((part) => part.kind === 'text')).toBe(true);
      expect(parts.map((part) => part.text).join('')).toBe(`[t](${url})`);
    }
  });

  it('reste rapide sur une entrée hostile', () => {
    const start = performance.now();
    parseReleaseNotes('**`['.repeat(2_000) + '\n- '.repeat(2_000));
    expect(performance.now() - start).toBeLessThan(500);
  });
});

describe('rendu des notes de version', () => {
  it('n’interprète jamais de HTML', () => {
    const { container } = render(
      <ReleaseNotes notes={'### <img src=x onerror=alert(1)>\n- <script>alert(1)</script>'} />,
    );
    expect(container.querySelector('img, script')).toBeNull();
    expect(screen.getByRole('heading')).toHaveTextContent('<img src=x onerror=alert(1)>');
  });

  it('ouvre les liens via la confirmation du cœur, sans lien HTML', async () => {
    const user = userEvent.setup();
    vi.mocked(ipc.openExternalUrl).mockResolvedValue(true);
    const { container } = render(<ReleaseNotes notes="Voir [la page](https://example.org/r)." />);
    expect(container.querySelector('a')).toBeNull();
    await user.click(screen.getByRole('button', { name: 'la page' }));
    expect(ipc.openExternalUrl).toHaveBeenCalledWith('https://example.org/r');
  });
});
