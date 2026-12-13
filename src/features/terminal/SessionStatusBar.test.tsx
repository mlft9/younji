import { render, screen, within } from '@testing-library/react';

import { isPostQuantumKex } from './security';
import { SessionStatusBar } from './SessionStatusBar';

const HOST_KEY = { algorithm: 'ssh-ed25519', fingerprint: 'SHA256:q3Vt9kLmX2pR8wYc4nB7sJ1f' };

describe('barre d’état de la session', () => {
  it('reconnaît les échanges post-quantiques proposés par Younji', () => {
    expect(isPostQuantumKex('mlkem768x25519-sha256')).toBe(true);
    expect(isPostQuantumKex('sntrup761x25519-sha512@openssh.com')).toBe(true);
    expect(isPostQuantumKex('curve25519-sha256')).toBe(false);
  });

  it('affiche la clé d’hôte vérifiée, l’échange et le chiffrement négociés', () => {
    render(
      <SessionStatusBar
        security={{
          hostKey: HOST_KEY,
          kex: 'mlkem768x25519-sha256',
          cipher: 'chacha20-poly1305@openssh.com',
        }}
      />,
    );
    const bar = screen.getByRole('group', { name: 'Sécurité de la session' });
    expect(within(bar).getByText("Clé d'hôte vérifiée")).toBeInTheDocument();
    expect(within(bar).getByText(HOST_KEY.fingerprint)).toBeInTheDocument();
    expect(within(bar).getByText('mlkem768x25519-sha256')).toBeInTheDocument();
    expect(within(bar).getByText('post-quantique')).toBeInTheDocument();
    expect(within(bar).getByText('chacha20-poly1305@openssh.com')).toBeInTheDocument();
  });

  it('signale un échange classique, non post-quantique', () => {
    render(
      <SessionStatusBar
        security={{ hostKey: null, kex: 'curve25519-sha256', cipher: 'aes256-gcm@openssh.com' }}
      />,
    );
    expect(screen.getByText('classique, non post-quantique')).toBeInTheDocument();
    expect(screen.queryByText("Clé d'hôte vérifiée")).not.toBeInTheDocument();
  });
});
