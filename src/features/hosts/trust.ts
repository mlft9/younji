import { useEffect, useState } from 'react';

import { knownHostList, rdpCertificateList } from '@/lib/ipc';
import type { HostEntry, KnownHostEntry, RdpCertificateEntry } from '@/lib/types';

/**
 * État de confiance des hôtes du carnet (étape 13bis, R4), calculé côté interface à partir des
 * listes déjà exposées par le cœur : clés d'hôte connues (`known_host_list`) et certificats RDP
 * épinglés (`rdp_certificate_list`). Ces données sont publiques (empreintes, jamais de secret) :
 * aucune nouvelle commande IPC n'est nécessaire.
 *
 * L'affichage est **informatif**. La décision de confiance reste dans le cœur, qui vérifie la
 * clé ou le certificat à chaque connexion (TOFU strict). Une erreur de lecture n'affiche donc
 * aucun état plutôt qu'un état deviné.
 */
export type HostTrust =
  | { kind: 'verified'; detail: string }
  | { kind: 'unknown' }
  | { kind: 'revoked' }
  | { kind: 'unreadable' }
  | { kind: 'pinned'; detail: string }
  | { kind: 'unpinned' };

/** Longueur à partir de laquelle le cœur tronque la liste d'hôtes affichée. */
const MAX_HOSTS_DISPLAY_LEN = 512;

/**
 * Forme canonique d'une adresse IPv6 (compressée, minuscules), ou `null` si invalide ou si
 * la forme du cœur (`Ipv6Addr::to_string`) pourrait différer, comme pour les adresses
 * IPv4-mapped (`::ffff:a.b.c.d`).
 */
function canonicalIpv6(raw: string): string | null {
  // Seuls des chiffres hexadécimaux, `:` et `.` : `new URL` accepterait sinon du texte après `]`.
  if (!/^[0-9A-Fa-f:.]+$/.test(raw)) return null;
  let hostname: string;
  try {
    hostname = new URL(`http://[${raw}]/`).hostname;
  } catch {
    return null;
  }
  if (!hostname.startsWith('[') || !hostname.endsWith(']')) return null;
  const canonical = hostname.slice(1, -1);
  if (canonical.startsWith('::ffff:')) return null;
  return canonical;
}

/**
 * Hôte normalisé comme `core_ssh::target::normalize_host` : IPv6 canonique sans crochets,
 * nom en minuscules ASCII sans point final. `null` si le cœur refuserait l'adresse. En cas
 * d'écart résiduel avec le cœur, le motif ne correspond à rien : la carte affiche « inconnue »,
 * jamais « vérifiée » à tort.
 */
export function normalizeSshHost(raw: string): string | null {
  // ASCII visible et espaces seulement : un caractère non ASCII (U+FEFF, espace insécable…)
  // n'est pas traité de la même façon par `trim` en JS et en Rust. Dans le doute, aucun état.
  if (!/^[\x20-\x7e]*$/.test(raw)) return null;
  const trimmed = raw.trim();
  if (trimmed === '' || trimmed.length > 253) return null;
  const bracketed = /^\[(.*)\]$/.exec(trimmed);
  if (bracketed) return canonicalIpv6(bracketed[1] ?? '');
  if (trimmed.includes(':')) return canonicalIpv6(trimmed);
  if (/^\d{1,3}(\.\d{1,3}){3}$/.test(trimmed)) {
    const parts = trimmed.split('.');
    // Comme `Ipv4Addr` en Rust : chaque octet ≤ 255, sans zéro de tête.
    const ok = parts.every((p) => Number(p) <= 255 && (p === '0' || !p.startsWith('0')));
    if (ok) return trimmed;
  }
  const host = trimmed.replace(/[A-Z]/g, (c) => c.toLowerCase()).replace(/\.$/, '');
  const valid =
    host !== '' &&
    host.split('.').every((label) => /^[a-z0-9_-]{1,63}$/.test(label) && !/^-|-$/.test(label));
  return valid ? host : null;
}

/** Forme de l'hôte dans `known_hosts`, identique à `core_ssh::known_hosts::host_pattern`. */
export function sshPattern(address: string, port: number): string | null {
  const host = normalizeSshHost(address);
  if (host === null) return null;
  return port === 22 ? host : `[${host}]:${String(port)}`;
}

/** Point d'accès d'un certificat RDP, identique à `core_vault::rdp_endpoint`. */
export function rdpEndpoint(address: string, port: number): string {
  const host = address.trim().replace(/\.+$/, '').toLowerCase();
  return host.includes(':') ? `[${host}]:${String(port)}` : `${host}:${String(port)}`;
}

export interface TrustLists {
  knownHosts: KnownHostEntry[] | null;
  rdpCertificates: RdpCertificateEntry[] | null;
}

/** État d'un hôte, ou `null` si la liste correspondante n'a pas pu être lue. */
export function hostTrust(host: HostEntry, lists: TrustLists): HostTrust | null {
  if (host.protocol.kind === 'rdp') {
    if (!lists.rdpCertificates) return null;
    const endpoint = rdpEndpoint(host.address, host.port);
    const pinned = lists.rdpCertificates.find((c) => c.endpoint === endpoint);
    return pinned ? { kind: 'pinned', detail: pinned.sha256 } : { kind: 'unpinned' };
  }
  if (!lists.knownHosts) return null;
  const pattern = sshPattern(host.address, host.port);
  if (pattern === null) return null;
  const matches = lists.knownHosts.filter((entry) =>
    entry.hosts.split(',').some((h) => h.trim().toLowerCase() === pattern),
  );
  // Comme le cœur : une clé révoquée l'est quel que soit l'hôte nommé sur sa ligne.
  const revokedKeys = new Set(
    lists.knownHosts.filter((e) => e.revoked && e.fingerprint !== '').map((e) => e.fingerprint),
  );
  if (matches.some((e) => e.revoked || revokedKeys.has(e.fingerprint))) {
    return { kind: 'revoked' };
  }
  if (matches.length === 0) return { kind: 'unknown' };
  // Liste d'hôtes tronquée à l'affichage : la correspondance n'est pas sûre, aucun état.
  if (matches.some((e) => e.hosts.length >= MAX_HOSTS_DISPLAY_LEN)) return null;
  const readable = matches.find((e) => e.fingerprint !== '');
  // Clé illisible seulement : le cœur refusera la connexion (clé « changée »).
  if (!readable) return { kind: 'unreadable' };
  return { kind: 'verified', detail: `${readable.algorithm} ${readable.fingerprint}` };
}

/** Nombre de clés d'hôte confirmées (non révoquées), ou `null` si la liste est illisible. */
export function confirmedCount(lists: TrustLists): number | null {
  return lists.knownHosts ? lists.knownHosts.filter((entry) => !entry.revoked).length : null;
}

/**
 * Charge les deux listes, et les recharge quand le coffre change ou qu'une session s'ouvre (après
 * une connexion, la clé acceptée doit apparaître). Les erreurs laissent la liste à `null`.
 */
export function useTrustLists(snapshot: unknown, openSessions: number): TrustLists {
  const [lists, setLists] = useState<TrustLists>({ knownHosts: null, rdpCertificates: null });
  useEffect(() => {
    let alive = true;
    void Promise.allSettled([knownHostList(), rdpCertificateList()]).then(([known, certs]) => {
      if (!alive) return;
      setLists({
        knownHosts: known.status === 'fulfilled' ? known.value : null,
        rdpCertificates: certs.status === 'fulfilled' ? certs.value : null,
      });
    });
    return () => {
      alive = false;
    };
  }, [snapshot, openSessions]);
  return lists;
}
