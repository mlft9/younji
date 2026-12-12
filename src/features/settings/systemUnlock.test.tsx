import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';

import * as ipc from '@/lib/ipc';
import type * as IpcModule from '@/lib/ipc';

import { SystemUnlockSection } from './SystemUnlockSection';

vi.mock('@/lib/ipc', async (importOriginal) => {
  const actual = await importOriginal<typeof IpcModule>();
  return {
    ...actual,
    vaultSystemUnlockStatus: vi.fn(),
    vaultSystemUnlockEnable: vi.fn(),
    vaultSystemUnlockDisable: vi.fn(),
  };
});

const STRONG = 'cheval agrafe batterie correct 42';

describe('déverrouillage par le système (VLT-05)', () => {
  beforeEach(() => {
    vi.mocked(ipc.vaultSystemUnlockStatus).mockReset();
    vi.mocked(ipc.vaultSystemUnlockEnable).mockReset();
    vi.mocked(ipc.vaultSystemUnlockDisable).mockReset();
  });

  it('ne s’affiche pas sans mécanisme du système', async () => {
    vi.mocked(ipc.vaultSystemUnlockStatus).mockResolvedValue({ method: null, enabled: false });
    const { container } = render(<SystemUnlockSection />);
    await Promise.resolve();
    expect(container).toBeEmptyDOMElement();
  });

  it('exige le mot de passe maître et vide le champ à l’envoi', async () => {
    const user = userEvent.setup();
    vi.mocked(ipc.vaultSystemUnlockStatus)
      .mockResolvedValueOnce({ method: 'windowsHello', enabled: false })
      .mockResolvedValue({ method: 'windowsHello', enabled: true });
    vi.mocked(ipc.vaultSystemUnlockEnable).mockResolvedValue(undefined);
    render(<SystemUnlockSection />);
    const button = await screen.findByRole('button', { name: 'Activer Windows Hello' });
    await user.click(button);
    expect(screen.getByRole('alert')).toHaveTextContent('mot de passe actuel');
    expect(ipc.vaultSystemUnlockEnable).not.toHaveBeenCalled();

    const field = screen.getByLabelText('Mot de passe maître (confirmation)');
    await user.type(field, STRONG);
    await user.click(button);
    expect(ipc.vaultSystemUnlockEnable).toHaveBeenCalledWith(STRONG);
    expect(await screen.findByText('Déverrouillage par le système activé.')).toBeInTheDocument();
    expect(screen.getByText('Activé sur cet ordinateur.')).toBeInTheDocument();
  });

  it('prévient que Windows Hello demandera le geste deux fois', async () => {
    vi.mocked(ipc.vaultSystemUnlockStatus).mockResolvedValue({
      method: 'windowsHello',
      enabled: false,
    });
    render(<SystemUnlockSection />);
    expect(await screen.findByText(/deux fois de suite/)).toBeInTheDocument();
  });

  it('ne parle pas de double geste pour le trousseau', async () => {
    vi.mocked(ipc.vaultSystemUnlockStatus).mockResolvedValue({
      method: 'secretService',
      enabled: false,
    });
    render(<SystemUnlockSection />);
    await screen.findByRole('button', { name: 'Activer le trousseau du système' });
    expect(screen.queryByText(/deux fois/)).not.toBeInTheDocument();
  });

  it('désactive et efface la clé protégée', async () => {
    const user = userEvent.setup();
    vi.mocked(ipc.vaultSystemUnlockStatus)
      .mockResolvedValueOnce({ method: 'secretService', enabled: true })
      .mockResolvedValue({ method: 'secretService', enabled: false });
    vi.mocked(ipc.vaultSystemUnlockDisable).mockResolvedValue(undefined);
    render(<SystemUnlockSection />);
    expect(await screen.findByText(/tout programme de votre session/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Désactiver' }));
    expect(ipc.vaultSystemUnlockDisable).toHaveBeenCalled();
    expect(await screen.findByText(/clé protégée a été effacée/)).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: 'Activer le trousseau du système' }),
    ).toBeInTheDocument();
  });
});
