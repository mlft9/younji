import { render, screen, within } from '@testing-library/react';

import type * as IpcModule from '@/lib/ipc';
import { knownHostList, rdpCertificateList } from '@/lib/ipc';
import type { HostEntry, KnownHostEntry } from '@/lib/types';
import { useSessions } from '@/stores/sessions';
import { EMPTY_SNAPSHOT, useVault } from '@/stores/vault';

import { initials } from './filter';
import { HostsView } from './HostsView';
import { confirmedCount, hostTrust, rdpEndpoint, sshPattern } from './trust';

vi.mock('@/lib/ipc', async (importOriginal) => {
  const actual = await importOriginal<typeof IpcModule>();
  return {
    ...actual,
    knownHostList: vi.fn(),
    rdpCertificateList: vi.fn(),
    vaultSnapshot: vi.fn(),
  };
});

function host(partial: Partial<HostEntry>): HostEntry {
  return {
    id: 'h',
    name: 'h',
    address: 'h.lab',
    port: 22,
    username: 'root',
    identityId: null,
    groupId: null,
    tags: [],
    notes: '',
    protocol: { kind: 'ssh' },
    keyId: null,
    hasPassword: false,
    ...partial,
  };
}

function known(hosts: string, revoked = false): KnownHostEntry {
  return { line: 1, hosts, algorithm: 'ssh-ed25519', fingerprint: 'SHA256:pub', revoked };
}

const RDP: HostEntry['protocol'] = { kind: 'rdp', domain: '', resolution: { mode: 'fullscreen' } };

describe('état de confiance des hôtes', () => {
  it('forme le motif known_hosts et le point d’accès RDP comme le cœur', () => {
    expect(sshPattern('PVE.lab', 22)).toBe('pve.lab');
    expect(sshPattern('pve.lab', 2222)).toBe('[pve.lab]:2222');
    expect(rdpEndpoint(' Win.Lab. ', 3389)).toBe('win.lab:3389');
    expect(rdpEndpoint('fe80::1', 3389)).toBe('[fe80::1]:3389');
  });

  it('distingue empreinte vérifiée, inconnue et révoquée', () => {
    const lists = {
      knownHosts: [known('pve.lab,10.0.0.2'), known('[nas.lab]:2222'), known('bad.lab', true)],
      rdpCertificates: [],
    };
    expect(hostTrust(host({ address: '10.0.0.2' }), lists)).toEqual({
      kind: 'verified',
      detail: 'ssh-ed25519 SHA256:pub',
    });
    expect(hostTrust(host({ address: 'nas.lab', port: 2222 }), lists)?.kind).toBe('verified');
    // Même nom, autre port : ce n'est pas la même entrée.
    expect(hostTrust(host({ address: 'nas.lab' }), lists)?.kind).toBe('unknown');
    expect(hostTrust(host({ address: 'bad.lab' }), lists)?.kind).toBe('revoked');
    expect(confirmedCount(lists)).toBe(2);
  });

  it('n’affiche rien si une liste n’a pas pu être lue', () => {
    const lists = { knownHosts: null, rdpCertificates: null };
    expect(hostTrust(host({}), lists)).toBeNull();
    expect(hostTrust(host({ protocol: RDP, port: 3389 }), lists)).toBeNull();
    expect(confirmedCount(lists)).toBeNull();
  });

  it('reconnaît un certificat RDP épinglé', () => {
    const lists = {
      knownHosts: [],
      rdpCertificates: [{ endpoint: 'win.lab:3389', sha256: 'ab' }],
    };
    expect(hostTrust(host({ address: 'WIN.lab', port: 3389, protocol: RDP }), lists)?.kind).toBe(
      'pinned',
    );
    expect(hostTrust(host({ address: 'other', port: 3389, protocol: RDP }), lists)?.kind).toBe(
      'unpinned',
    );
  });

  it('calcule les initiales de l’avatar', () => {
    expect(initials('Proxmox')).toBe('PR');
    expect(initials('web prod')).toBe('WP');
    expect(initials('db-01.lab')).toBe('D0');
  });
});

describe('écran Hôtes en cartes', () => {
  beforeEach(() => {
    vi.mocked(knownHostList).mockResolvedValue([known('pve.lab')]);
    vi.mocked(rdpCertificateList).mockResolvedValue([]);
    useSessions.setState({ tabs: [] });
    useVault.setState({
      snapshot: {
        ...EMPTY_SNAPSHOT,
        groups: [{ id: 'g-lab', name: 'Lab' }],
        hosts: [
          host({ id: 'h-1', name: 'Proxmox', address: 'pve.lab', tags: ['lab'] }),
          host({ id: 'h-2', name: 'Web', address: 'web.lab', groupId: 'g-lab' }),
          host({ id: 'h-3', name: 'Poste', address: 'win.lab', port: 3389, protocol: RDP }),
        ],
      },
    });
  });

  it('affiche le bandeau de sécurité sans aucun secret', async () => {
    render(<HostsView />);
    const banner = screen.getByRole('region', { name: 'État de sécurité' });
    expect(await within(banner).findByText('1')).toBeInTheDocument();
    expect(within(banner).getByText('XChaCha20-Poly1305')).toBeInTheDocument();
    expect(within(banner).getByText('ML-KEM-768 + X25519')).toBeInTheDocument();
    expect(within(banner).getByText('Sessions ouvertes')).toBeInTheDocument();
  });

  it('montre l’état de l’empreinte sur chaque carte', async () => {
    render(<HostsView />);
    const list = screen.getByRole('list', { name: 'Hôtes' });
    const cards = within(list).getAllByRole('listitem');
    expect(cards).toHaveLength(3);
    const byName = (name: string) => {
      const card = cards.find((c) => within(c).queryByText(name));
      if (!card) throw new Error(name);
      return within(card);
    };
    expect(await byName('Proxmox').findByText('Empreinte vérifiée')).toHaveAttribute(
      'title',
      'ssh-ed25519 SHA256:pub',
    );
    expect(byName('Web').getByText('Empreinte inconnue')).toBeInTheDocument();
    expect(byName('Poste').getByText('Certificat inconnu')).toBeInTheDocument();
    expect(byName('Proxmox').getByRole('button', { name: 'Se connecter à Proxmox' })).toBeVisible();
  });

  it('présente les groupes en pastilles et les imports sur une ligne discrète', async () => {
    render(<HostsView />);
    const nav = screen.getByRole('navigation', { name: 'Groupes' });
    expect(
      within(nav)
        .getAllByRole('button')
        .map((b) => b.textContent),
    ).toEqual(['Tous les hôtes3', 'Sans groupe2', 'Lab1']);
    expect(within(nav).getByRole('button', { name: /^Tous les hôtes/ })).toHaveAttribute(
      'aria-current',
      'true',
    );
    expect(screen.getByRole('button', { name: 'Importer ~/.ssh/config' })).toBeInTheDocument();
    await screen.findByText('Empreinte vérifiée');
  });
});
