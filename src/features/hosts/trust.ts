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
  | { kind: 'pinned'; detail: string }
  | { kind: 'unpinned' };

/** Forme de l'hôte dans `known_hosts`, identique à `core_ssh::known_hosts::host_pattern`. */
export function sshPattern(address: string, port: number): string {
  const host = address.toLowerCase();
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
  const matches = lists.knownHosts.filter((entry) =>
    entry.hosts.split(',').some((h) => h.trim().toLowerCase() === pattern),
  );
  // Une clé révoquée l'emporte : le cœur refusera la connexion.
  if (matches.some((entry) => entry.revoked)) return { kind: 'revoked' };
  const first = matches[0];
  return first
    ? { kind: 'verified', detail: `${first.algorithm} ${first.fingerprint}` }
    : { kind: 'unknown' };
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
