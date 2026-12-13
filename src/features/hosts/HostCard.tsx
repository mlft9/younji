import {
  ExternalLink,
  Monitor,
  Pencil,
  Play,
  ShieldAlert,
  ShieldCheck,
  ShieldQuestion,
  Trash2,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';

import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import type { HostEntry } from '@/lib/types';

import { initials } from './filter';
import type { HostTrust } from './trust';

interface Props {
  host: HostEntry;
  /** Utilisateur effectif (celui de l'hôte, sinon celui de son identité). */
  user: string;
  trust: HostTrust | null;
  onConnect: () => void;
  onLaunchSystem: () => void;
  onEdit: () => void;
  onDelete: () => void;
}

/** Carte d'un hôte du carnet (étape 13bis, R4). */
export function HostCard({
  host,
  user,
  trust,
  onConnect,
  onLaunchSystem,
  onEdit,
  onDelete,
}: Props) {
  const { t } = useTranslation();
  const rdp = host.protocol.kind === 'rdp';
  const defaultPort = rdp ? 3389 : 22;

  return (
    <li className="surface-glass group flex flex-col gap-3 rounded-2xl border bg-card p-4 transition-colors hover:border-primary/50">
      <button
        type="button"
        className="flex min-w-0 items-center gap-3 rounded-lg text-left outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
        title={t('hosts.doubleClickHint')}
        onDoubleClick={onConnect}
        onKeyDown={(event) => {
          if (event.key === 'Enter') {
            event.preventDefault();
            onConnect();
          }
        }}
      >
        <span
          aria-hidden="true"
          className="flex size-10 shrink-0 items-center justify-center rounded-xl bg-brand font-display text-sm font-semibold text-primary-foreground"
        >
          {rdp ? <Monitor className="size-5" /> : initials(host.name)}
        </span>
        <span className="flex min-w-0 flex-col">
          <span className="truncate font-display text-sm font-semibold">{host.name}</span>
          <span className="truncate font-mono text-xs text-muted-foreground">
            {user ? `${user}@` : ''}
            {host.address}
            {host.port === defaultPort ? '' : `:${String(host.port)}`}
          </span>
        </span>
      </button>

      <div className="flex min-h-6 flex-wrap items-center gap-1.5">
        {rdp && <Badge variant="info">{t('hosts.rdpBadge')}</Badge>}
        <TrustBadge trust={trust} />
        {host.tags.map((tag) => (
          <Badge key={tag} variant="outline">
            {tag}
          </Badge>
        ))}
      </div>

      <div className="mt-auto flex items-center gap-1">
        <Button
          size="sm"
          aria-label={t('hosts.connectTo', { name: host.name })}
          title={t(rdp ? 'hosts.openRdp' : 'hosts.connect')}
          onClick={onConnect}
        >
          <Play aria-hidden="true" />
          {t(rdp ? 'hosts.card.open' : 'hosts.card.connect')}
        </Button>
        {rdp && (
          <Button
            size="icon"
            variant="ghost"
            className="size-8"
            aria-label={t('hosts.openRdpSystemFor', { name: host.name })}
            title={t('hosts.openRdpSystem')}
            onClick={onLaunchSystem}
          >
            <ExternalLink aria-hidden="true" />
          </Button>
        )}
        <Button
          size="icon"
          variant="ghost"
          className="ml-auto size-8"
          aria-label={t('hosts.editHost', { name: host.name })}
          title={t('common.edit')}
          onClick={onEdit}
        >
          <Pencil aria-hidden="true" />
        </Button>
        <Button
          size="icon"
          variant="ghost"
          className="size-8"
          aria-label={t('hosts.deleteHost', { name: host.name })}
          title={t('common.delete')}
          onClick={onDelete}
        >
          <Trash2 aria-hidden="true" />
        </Button>
      </div>
    </li>
  );
}

/** État de l'empreinte ou du certificat. Informatif : le cœur vérifie à chaque connexion. */
function TrustBadge({ trust }: { trust: HostTrust | null }) {
  const { t } = useTranslation();
  if (!trust) return null;
  switch (trust.kind) {
    case 'verified':
      return (
        <Badge variant="success" title={trust.detail}>
          <ShieldCheck aria-hidden="true" />
          {t('hosts.trust.verified')}
        </Badge>
      );
    case 'pinned':
      return (
        <Badge variant="success" title={`SHA-256 ${trust.detail}`}>
          <ShieldCheck aria-hidden="true" />
          {t('hosts.trust.pinned')}
        </Badge>
      );
    case 'revoked':
      return (
        <Badge variant="danger">
          <ShieldAlert aria-hidden="true" />
          {t('hosts.trust.revoked')}
        </Badge>
      );
    case 'unreadable':
      return (
        <Badge variant="danger" title={t('hosts.trust.unreadableHint')}>
          <ShieldAlert aria-hidden="true" />
          {t('hosts.trust.unreadable')}
        </Badge>
      );
    case 'unknown':
      return (
        <Badge variant="neutral" title={t('hosts.trust.unknownHint')}>
          <ShieldQuestion aria-hidden="true" />
          {t('hosts.trust.unknown')}
        </Badge>
      );
    case 'unpinned':
      return (
        <Badge variant="neutral" title={t('hosts.trust.unpinnedHint')}>
          <ShieldQuestion aria-hidden="true" />
          {t('hosts.trust.unpinned')}
        </Badge>
      );
  }
}
