import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';

import * as ipc from '@/lib/ipc';
import type * as IpcModule from '@/lib/ipc';
import { lockNow } from '@/features/vault/lock';
import { useUi } from '@/stores/ui';
import { EMPTY_SNAPSHOT, useVault } from '@/stores/vault';

import { SettingsView } from './SettingsView';

vi.mock('@/lib/ipc', async (importOriginal) => {
  const actual = await importOriginal<typeof IpcModule>();
  return {
    ...actual,
    appInfo: vi.fn().mockResolvedValue({ name: 'Younji', version: '0.2.2', commit: 'abc1234' }),
    vaultSystemUnlockStatus: vi.fn().mockResolvedValue({ method: null, enabled: false }),
    vaultSnapshot: vi.fn().mockResolvedValue({
      hosts: [],
      groups: [],
      identities: [],
      keys: [],
      snippets: [],
      autoLockMinutes: 10,
    }),
    vaultSetAutoLock: vi.fn().mockResolvedValue(undefined),
    appUpdateCheck: vi.fn().mockResolvedValue(null),
  };
});
vi.mock('@/features/vault/lock', () => ({ lockNow: vi.fn().mockResolvedValue(undefined) }));

beforeEach(() => {
  useUi.setState({ activeSection: 'settings', settingsTab: 'general' });
  useVault.setState({ status: 'unlocked', snapshot: { ...EMPTY_SNAPSHOT, autoLockMinutes: 10 } });
  vi.mocked(lockNow).mockClear();
});

const TABS = [
  'Général',
  'Terminal',
  'Bureau distant',
  'Sécurité',
  'Sauvegarde',
  'Raccourcis',
  'À propos',
];

describe('Paramètres en onglets (étape 13bis, R3)', () => {
  it('propose les 7 onglets verticaux, Général ouvert par défaut', () => {
    render(<SettingsView />);
    const list = screen.getByRole('tablist', { name: 'Catégories de paramètres' });
    expect(list).toHaveAttribute('aria-orientation', 'vertical');
    expect(
      within(list)
        .getAllByRole('tab')
        .map((tab) => tab.textContent),
    ).toEqual(TABS);
    const panel = screen.getByRole('tabpanel');
    expect(within(panel).getByLabelText('Langue')).toBeInTheDocument();
    expect(within(panel).getByLabelText('Thème')).toBeInTheDocument();
    expect(within(panel).queryByLabelText('Verrouillage automatique')).not.toBeInTheDocument();
  });

  it('range chaque réglage existant dans son onglet', async () => {
    const user = userEvent.setup();
    render(<SettingsView />);
    const expectations: [string, string][] = [
      ['Terminal', 'Taille de police du terminal'],
      ['Bureau distant', 'Disposition du clavier'],
      ['Sécurité', 'Verrouillage automatique'],
    ];
    for (const [tab, field] of expectations) {
      await user.click(screen.getByRole('tab', { name: tab }));
      expect(within(screen.getByRole('tabpanel')).getByLabelText(field)).toBeInTheDocument();
    }
    await user.click(screen.getByRole('tab', { name: 'Raccourcis' }));
    expect(screen.getByRole('tabpanel')).toHaveTextContent('Ctrl');
    await user.click(screen.getByRole('tab', { name: 'À propos' }));
    expect(await screen.findByTestId('app-version')).toHaveTextContent('0.2.2 (abc1234)');
  });

  it('se parcourt au clavier et mémorise le dernier onglet ouvert', async () => {
    const user = userEvent.setup();
    const { unmount } = render(<SettingsView />);
    screen.getByRole('tab', { name: 'Général' }).focus();
    await user.keyboard('{ArrowDown}{ArrowDown}{ArrowDown}');
    expect(screen.getByRole('tab', { name: 'Sécurité' })).toHaveFocus();
    unmount();
    render(<SettingsView />);
    expect(screen.getByRole('tab', { name: 'Sécurité' })).toHaveAttribute('aria-selected', 'true');
  });

  it('garde le délai de verrouillage sans option « jamais »', async () => {
    const user = userEvent.setup();
    render(<SettingsView />);
    await user.click(screen.getByRole('tab', { name: 'Sécurité' }));
    const values = [
      ...screen.getByLabelText('Verrouillage automatique').querySelectorAll('option'),
    ].map((option) => option.value);
    expect(values).toEqual(['1', '5', '10', '15', '30', '60']);
    expect(ipc.vaultSetAutoLock).not.toHaveBeenCalled();
  });

  it("verrouille depuis l'onglet Sécurité, en un clic", async () => {
    const user = userEvent.setup();
    render(<SettingsView />);
    await user.click(screen.getByRole('tab', { name: 'Sécurité' }));
    await user.click(
      within(screen.getByRole('tabpanel')).getByRole('button', { name: 'Verrouiller' }),
    );
    expect(lockNow).toHaveBeenCalledTimes(1);
  });
});
