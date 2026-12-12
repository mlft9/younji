import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';

import { lockNow } from '@/features/vault/lock';
import { VaultPill } from '@/features/vault/VaultPill';
import { HOME_TAB_ID, useSessions } from '@/stores/sessions';
import { useUi } from '@/stores/ui';
import { EMPTY_SNAPSHOT, useVault } from '@/stores/vault';

import { Sidebar } from './Sidebar';

vi.mock('@/features/vault/lock', () => ({ lockNow: vi.fn().mockResolvedValue(undefined) }));

beforeEach(() => {
  vi.mocked(lockNow).mockClear();
  useSessions.setState({ activeTabId: HOME_TAB_ID });
  useUi.setState({ activeSection: 'hosts' });
  useVault.setState({ snapshot: { ...EMPTY_SNAPSHOT, autoLockMinutes: 10 } });
});

describe('barre latérale (étape 13bis, R2)', () => {
  it("n'offre plus de bouton Verrouiller : Paramètres est seul en bas", () => {
    render(<Sidebar />);
    const nav = screen.getByRole('navigation', { name: 'Navigation principale' });
    expect(within(nav).queryByRole('button', { name: /verrouiller/i })).not.toBeInTheDocument();
    const lists = within(nav).getAllByRole('list');
    const bottom = lists.at(-1);
    expect(bottom).toBeDefined();
    if (!bottom) return;
    expect(
      within(bottom)
        .getAllByRole('button')
        .map((b) => b.textContent),
    ).toEqual(['Paramètres']);
  });

  it('se replie en icônes pendant une session, en gardant les noms accessibles', async () => {
    const user = userEvent.setup();
    useSessions.setState({ activeTabId: 'session-1' });
    render(<Sidebar />);
    const hosts = screen.getByRole('button', { name: 'Hôtes' });
    expect(hosts).toHaveAttribute('title', 'Hôtes');
    expect(hosts).not.toHaveTextContent('Hôtes');
    expect(hosts).not.toHaveAttribute('aria-current');
    await user.click(screen.getByRole('button', { name: 'Clés' }));
    expect(useSessions.getState().activeTabId).toBe(HOME_TAB_ID);
    expect(useUi.getState().activeSection).toBe('keys');
  });

  it("montre les libellés et la section courante sur l'accueil", () => {
    render(<Sidebar />);
    const hosts = screen.getByRole('button', { name: 'Hôtes' });
    expect(hosts).toHaveTextContent('Hôtes');
    expect(hosts).toHaveAttribute('aria-current', 'page');
  });
});

describe('pastille « Coffre »', () => {
  it('verrouille en un clic, sans confirmation', async () => {
    const user = userEvent.setup();
    render(<VaultPill />);
    await user.click(screen.getByRole('button', { name: 'Verrouiller le coffre (Ctrl+Maj+L)' }));
    expect(lockNow).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('rappelle le délai de verrouillage automatique du coffre', () => {
    render(<VaultPill />);
    expect(screen.getByText('Coffre ouvert')).toHaveAttribute(
      'title',
      'Verrouillage automatique après 10 minutes sans activité',
    );
    // Le délai est aussi annoncé par le bouton, atteignable au clavier.
    expect(
      screen.getByRole('button', { name: 'Verrouiller le coffre (Ctrl+Maj+L)' }),
    ).toHaveAccessibleDescription('Verrouillage automatique après 10 minutes sans activité');
  });
});
