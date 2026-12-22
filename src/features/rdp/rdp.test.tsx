import { act, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';

import * as ipc from '@/lib/ipc';
import type * as IpcModule from '@/lib/ipc';
import type { RdpListeners } from '@/lib/ipc';
import { useSessions } from '@/stores/sessions';

import { formatFingerprint } from './fingerprint';
import { CTRL_ALT_DEL, resolveLayout, scancodeOf } from './keyboard';
import { desktopSize, disposeRdpSession, parseFrame, rdpSession } from './RdpSession';
import { RdpTabPanel } from './RdpTabPanel';

vi.mock('@/lib/ipc', async (importOriginal) => {
  const actual = await importOriginal<typeof IpcModule>();
  return {
    ...actual,
    rdpNativeOpen: vi.fn(),
    rdpNativeCertificateDecision: vi.fn().mockResolvedValue(undefined),
    rdpNativeInput: vi.fn().mockResolvedValue(undefined),
    rdpNativeResize: vi.fn().mockResolvedValue(undefined),
    rdpNativeFrameAck: vi.fn().mockResolvedValue(undefined),
    rdpNativeClipboardSync: vi.fn().mockResolvedValue(undefined),
    rdpNativeClose: vi.fn().mockResolvedValue(undefined),
  };
});

describe('clavier RDP', () => {
  it('transmet les touches par position physique (AZERTY correct côté serveur)', () => {
    // En AZERTY, la touche « A » est à la position de KeyQ : seul le code physique compte.
    expect(scancodeOf('KeyQ')).toEqual({ scancode: 0x10, extended: false });
    expect(scancodeOf('IntlBackslash')).toEqual({ scancode: 0x56, extended: false });
    expect(scancodeOf('ArrowLeft')).toEqual({ scancode: 0x4b, extended: true });
    expect(scancodeOf('AltRight')).toEqual({ scancode: 0x38, extended: true });
    expect(scancodeOf('toString')).toBeNull();
    expect(scancodeOf('Unidentified')).toBeNull();
    expect(CTRL_ALT_DEL).toHaveLength(3);
  });

  it('déduit la disposition de la langue du système, sauf choix explicite', () => {
    expect(resolveLayout(0, ['fr-FR'])).toBe(0x040c);
    expect(resolveLayout(0, ['fr-BE'])).toBe(0x080c);
    expect(resolveLayout(0, ['de-AT'])).toBe(0x0407);
    expect(resolveLayout(0, ['ja-JP'])).toBe(0x0409);
    expect(resolveLayout(0x0407, ['fr-FR'])).toBe(0x0407);
    // Valeur inconnue : repli sur la détection automatique.
    expect(resolveLayout(0x1234, ['fr-FR'])).toBe(0x040c);
  });
});

describe('données du moteur', () => {
  function frame(x: number, y: number, width: number, height: number, extra = 0): ArrayBuffer {
    const buffer = new ArrayBuffer(8 + width * height * 4 + extra);
    const view = new DataView(buffer);
    [x, y, width, height].forEach((value, index) => {
      view.setUint16(index * 2, value, true);
    });
    return buffer;
  }

  it('ne retient que des régions cohérentes et dans le bureau', () => {
    const desktop = { width: 800, height: 600 };
    expect(parseFrame(frame(10, 20, 2, 3), desktop)).toMatchObject({ x: 10, y: 20, width: 2 });
    expect(parseFrame(frame(799, 0, 2, 1), desktop)).toBeNull();
    expect(parseFrame(frame(0, 0, 2, 2, 4), desktop)).toBeNull();
    expect(parseFrame(frame(0, 0, 0, 2), desktop)).toBeNull();
    expect(parseFrame(frame(0, 0, 1, 1), null)).toBeNull();
    expect(parseFrame(new ArrayBuffer(4), desktop)).toBeNull();
  });

  it('borne la taille du bureau et la rend paire', () => {
    expect(desktopSize(1023.7, 700)).toEqual({ width: 1022, height: 700 });
    expect(desktopSize(50, 99999)).toEqual({ width: 200, height: 8192 });
    expect(desktopSize(Number.NaN, 300)).toEqual({ width: 200, height: 300 });
  });

  it("affiche l'empreinte comme mstsc", () => {
    expect(formatFingerprint('ab01ff')).toBe('AB:01:FF');
  });
});

describe('onglet RDP', () => {
  let listeners: RdpListeners | null = null;

  beforeEach(() => {
    listeners = null;
    vi.mocked(ipc.rdpNativeOpen).mockImplementation((_request, l) => {
      listeners = l;
      return Promise.resolve(7);
    });
  });

  afterEach(() => {
    for (const tab of useSessions.getState().tabs) disposeRdpSession(tab.id);
    useSessions.setState({ tabs: [] });
  });

  function openTab(): string {
    return useSessions.getState().openRdpTab({
      host: 'win.lab',
      port: 3389,
      username: 'admin',
      authKind: 'password',
      keyFile: null,
      label: 'Poste',
      hostId: 'h-rdp',
    });
  }

  function Panel({ id }: { id: string }) {
    const tab = useSessions((s) => s.tabs.find((t) => t.id === id));
    return tab ? <RdpTabPanel tab={tab} active /> : null;
  }

  it("demande l'accord pour un certificat inconnu, puis transmet la décision", async () => {
    const user = userEvent.setup();
    const id = openTab();
    render(<Panel id={id} />);
    await vi.waitFor(() => {
      expect(listeners).not.toBeNull();
    });
    expect(vi.mocked(ipc.rdpNativeOpen).mock.calls[0]?.[0]).toMatchObject({ hostId: 'h-rdp' });
    act(() => {
      listeners?.onEvent({
        type: 'certificateUnknown',
        sha256: 'ab'.repeat(32),
        endpoint: 'win.lab:3389',
      });
    });
    expect(await screen.findByRole('alertdialog')).toHaveTextContent('AB:AB');
    // Le focus part sur « Refuser ».
    expect(screen.getByRole('button', { name: 'Refuser' })).toHaveFocus();
    await user.click(screen.getByRole('button', { name: 'Accepter et se connecter' }));
    expect(ipc.rdpNativeCertificateDecision).toHaveBeenCalledWith(7, true);

    act(() => {
      listeners?.onEvent({ type: 'connected', width: 1024, height: 768 });
    });
    expect(useSessions.getState().tabs[0]?.status).toBe('connected');
    expect(rdpSession(id).canvas.width).toBe(1024);
  });

  it('réaffiche le certificat si la confirmation native est momentanément indisponible', async () => {
    const user = userEvent.setup();
    const id = openTab();
    render(<Panel id={id} />);
    await vi.waitFor(() => {
      expect(listeners).not.toBeNull();
    });
    act(() => {
      listeners?.onEvent({
        type: 'certificateUnknown',
        sha256: 'ab'.repeat(32),
        endpoint: 'win.lab:3389',
      });
    });
    vi.mocked(ipc.rdpNativeCertificateDecision).mockRejectedValueOnce({
      code: 'ssh.host_key_confirm_busy',
    });
    await user.click(await screen.findByRole('button', { name: 'Accepter et se connecter' }));
    expect(await screen.findByRole('alertdialog')).toHaveTextContent(
      "Une confirmation de clé d'hôte est déjà affichée",
    );
    expect(useSessions.getState().tabs[0]?.status).toBe('hostKey');
  });

  it('acquitte les images reçues par lots, même ignorées', async () => {
    const id = openTab();
    render(<Panel id={id} />);
    await vi.waitFor(() => {
      expect(listeners).not.toBeNull();
    });
    act(() => {
      listeners?.onEvent({ type: 'connected', width: 800, height: 600 });
    });
    // Région hors du bureau (ignorée) puis assez de données pour déclencher un acquittement.
    const chunk = new ArrayBuffer(512 * 1024);
    act(() => {
      listeners?.onFrame(chunk);
    });
    expect(ipc.rdpNativeFrameAck).not.toHaveBeenCalled();
    act(() => {
      listeners?.onFrame(chunk);
    });
    expect(ipc.rdpNativeFrameAck).toHaveBeenCalledWith(7, 1024 * 1024);
  });

  it('bloque sans contournement un certificat modifié', async () => {
    const id = openTab();
    render(<Panel id={id} />);
    await vi.waitFor(() => {
      expect(listeners).not.toBeNull();
    });
    act(() => {
      listeners?.onEvent({
        type: 'certificateChanged',
        expected: 'aa'.repeat(32),
        presented: 'bb'.repeat(32),
        endpoint: 'win.lab:3389',
      });
      listeners?.onEvent({ type: 'ended', code: 'rdp.certificate_changed' });
    });
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('Certificat du serveur modifié');
    expect(screen.queryByRole('button', { name: /Accepter/ })).toBeNull();
    expect(useSessions.getState().tabs[0]?.status).toBe('blocked');
  });

  it("envoie les touches au serveur et ferme la session à la fermeture de l'onglet", async () => {
    const id = openTab();
    render(<Panel id={id} />);
    await vi.waitFor(() => {
      expect(listeners).not.toBeNull();
    });
    await act(async () => {
      listeners?.onEvent({ type: 'connected', width: 800, height: 600 });
      await Promise.resolve();
    });
    const canvas = rdpSession(id).canvas;
    canvas.dispatchEvent(new KeyboardEvent('keydown', { code: 'KeyQ', bubbles: true }));
    canvas.dispatchEvent(new KeyboardEvent('keyup', { code: 'KeyQ', bubbles: true }));
    await vi.waitFor(() => {
      expect(ipc.rdpNativeInput).toHaveBeenCalledWith(7, [
        { type: 'key', scancode: 0x10, extended: false, pressed: true },
        { type: 'key', scancode: 0x10, extended: false, pressed: false },
      ]);
    });
    disposeRdpSession(id);
    expect(ipc.rdpNativeClose).toHaveBeenCalledWith(7);
  });

  it("affiche l'erreur et permet de se reconnecter", async () => {
    const user = userEvent.setup();
    const id = openTab();
    render(<Panel id={id} />);
    await vi.waitFor(() => {
      expect(listeners).not.toBeNull();
    });
    act(() => {
      listeners?.onEvent({ type: 'ended', code: 'rdp.auth_failed' });
    });
    expect(await screen.findByRole('alert')).toHaveTextContent('Identifiants refusés');
    await user.click(screen.getByRole('button', { name: 'Se reconnecter' }));
    await vi.waitFor(() => {
      expect(ipc.rdpNativeOpen).toHaveBeenCalledTimes(2);
    });
  });

  it("demande le mot de passe quand le coffre n'en a aucun, sans le garder", async () => {
    const user = userEvent.setup();
    vi.mocked(ipc.rdpNativeOpen).mockRejectedValueOnce({ code: 'rdp.password_required' });
    const id = openTab();
    render(<Panel id={id} />);
    const field = await screen.findByLabelText('Mot de passe');
    expect(vi.mocked(ipc.rdpNativeOpen).mock.calls[0]?.[0]).not.toHaveProperty('password');
    await user.type(field, 'pw-saisi');
    await user.click(screen.getByRole('button', { name: 'Se connecter' }));
    await vi.waitFor(() => {
      expect(ipc.rdpNativeOpen).toHaveBeenCalledTimes(2);
    });
    expect(vi.mocked(ipc.rdpNativeOpen).mock.calls[1]?.[0]).toMatchObject({
      hostId: 'h-rdp',
      password: 'pw-saisi',
    });
    // Le mot de passe ne reste ni dans l'état des onglets ni à l'écran.
    expect(JSON.stringify(useSessions.getState().tabs)).not.toContain('pw-saisi');
    expect(screen.queryByLabelText('Mot de passe')).toBeNull();
  });
});
