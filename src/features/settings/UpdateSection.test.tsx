import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';

import * as ipc from '@/lib/ipc';
import type * as IpcModule from '@/lib/ipc';

import { UpdateSection } from './UpdateSection';

vi.mock('@/lib/ipc', async (importOriginal) => {
  const actual = await importOriginal<typeof IpcModule>();
  return { ...actual, appUpdateCheck: vi.fn(), appUpdateInstall: vi.fn() };
});

describe('mises à jour', () => {
  beforeEach(() => {
    vi.mocked(ipc.appUpdateCheck).mockReset();
    vi.mocked(ipc.appUpdateInstall).mockReset();
  });

  it('ne contacte le serveur que sur demande', async () => {
    const user = userEvent.setup();
    vi.mocked(ipc.appUpdateCheck).mockResolvedValue(null);
    render(<UpdateSection />);
    expect(ipc.appUpdateCheck).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: 'Rechercher une mise à jour' }));
    expect(await screen.findByRole('status')).toHaveTextContent('Younji est à jour.');
  });

  it('affiche les notes sans interpréter de HTML et installe avec progression', async () => {
    const user = userEvent.setup();
    vi.mocked(ipc.appUpdateCheck).mockResolvedValue({
      version: '0.2.0',
      currentVersion: '0.1.0',
      notes: '<img src=x onerror=alert(1)>',
    });
    vi.mocked(ipc.appUpdateInstall).mockImplementation((onProgress) => {
      onProgress({ type: 'progress', downloaded: 50, total: 100 });
      return new Promise(() => undefined);
    });
    const { container } = render(<UpdateSection />);
    await user.click(screen.getByRole('button', { name: 'Rechercher une mise à jour' }));
    expect(await screen.findByText(/Version 0.2.0 disponible/)).toBeInTheDocument();
    expect(screen.getByText('<img src=x onerror=alert(1)>')).toBeInTheDocument();
    expect(container.querySelector('img')).toBeNull();
    await user.click(screen.getByRole('button', { name: 'Installer et redémarrer' }));
    expect(await screen.findByRole('status')).toHaveTextContent('50 %');
  });

  it('traduit le refus de configuration', async () => {
    const user = userEvent.setup();
    vi.mocked(ipc.appUpdateCheck).mockRejectedValue({ code: 'update.not_configured' });
    render(<UpdateSection />);
    await user.click(screen.getByRole('button', { name: 'Rechercher une mise à jour' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('pas encore configurées');
  });

  it('distingue un manifeste introuvable d’un échec générique', async () => {
    const user = userEvent.setup();
    vi.mocked(ipc.appUpdateCheck).mockRejectedValue({ code: 'update.release_not_found' });
    render(<UpdateSection />);
    await user.click(screen.getByRole('button', { name: 'Rechercher une mise à jour' }));
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('Aucune version publiée');
    expect(alert).not.toHaveTextContent('La mise à jour a échoué');
  });

  it('signale un échec de téléchargement pendant l’installation', async () => {
    const user = userEvent.setup();
    vi.mocked(ipc.appUpdateCheck).mockResolvedValue({
      version: '0.2.0',
      currentVersion: '0.1.0',
      notes: null,
    });
    vi.mocked(ipc.appUpdateInstall).mockRejectedValue({ code: 'update.download_failed' });
    render(<UpdateSection />);
    await user.click(screen.getByRole('button', { name: 'Rechercher une mise à jour' }));
    await user.click(await screen.findByRole('button', { name: 'Installer et redémarrer' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Le téléchargement');
  });
});
