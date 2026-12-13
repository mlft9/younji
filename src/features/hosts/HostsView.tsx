import { FileInput, FolderPlus, Pencil, Plus, Search, SquareTerminal, Trash2 } from 'lucide-react';
import { Fragment, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { ConfirmDialog } from '@/components/ConfirmDialog';
import { NameDialog } from '@/components/NameDialog';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { ErrorMessage } from '@/features/connect/ErrorMessage';
import { SshConfigImportDialog } from '@/features/import/SshConfigImportDialog';
import {
  groupDelete,
  groupSave,
  hostDelete,
  importSshConfigPreview,
  rdpLaunch,
  toAppError,
} from '@/lib/ipc';
import type { ConfigImportPreview, GroupEntry, HostEntry, ImportSource } from '@/lib/types';
import { cn } from '@/lib/utils';
import { useSessions } from '@/stores/sessions';
import { useVault } from '@/stores/vault';

import { effectiveUsername, filterHosts, type GroupFilter } from './filter';
import { HostCard } from './HostCard';
import { HostForm } from './HostForm';
import { openHost } from './openHost';
import { SecurityBanner } from './SecurityBanner';
import { confirmedCount, hostTrust, useTrustLists } from './trust';

type Dialog =
  | { kind: 'host'; host: HostEntry | null }
  | { kind: 'group'; group: GroupEntry | null }
  | { kind: 'deleteHost'; host: HostEntry }
  | { kind: 'deleteGroup'; group: GroupEntry };

function sameFilter(a: GroupFilter, b: GroupFilter): boolean {
  return a.kind === b.kind && (a.kind !== 'group' || (b.kind === 'group' && a.id === b.id));
}

/** Carnet d'hôtes (HST-01, HST-02) : groupes, recherche, création, double-clic pour se connecter. */
export function HostsView() {
  const { t } = useTranslation();
  const snapshot = useVault((s) => s.snapshot);
  const refresh = useVault((s) => s.refresh);
  const [filter, setFilter] = useState<GroupFilter>({ kind: 'all' });
  const [query, setQuery] = useState('');
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** Message d'information après l'ouverture d'un hôte RDP. */
  const [notice, setNotice] = useState<string | null>(null);
  /** Aperçu de l'import de ~/.ssh/config (IMP-01), gardé par le cœur. */
  const [importPreview, setImportPreview] = useState<ConfigImportPreview | null>(null);

  async function previewImport(source: ImportSource) {
    setError(null);
    setNotice(null);
    try {
      const preview = await importSshConfigPreview(source);
      if (preview) setImportPreview(preview);
    } catch (failure) {
      setError(toAppError(failure).code);
    }
  }

  /** Sessions SSH et RDP connectées (panneaux compris), sans terminaux locaux ni onglets SFTP. */
  const openSessions = useSessions(
    (s) =>
      s.tabs.filter(
        (tab) => tab.status === 'connected' && tab.local === null && tab.kind !== 'sftp',
      ).length,
  );
  const trustLists = useTrustLists(snapshot, openSessions);

  const visible = filterHosts(snapshot.hosts, filter, query);
  const selectedGroup =
    filter.kind === 'group' ? snapshot.groups.find((g) => g.id === filter.id) : undefined;
  const groups = [...snapshot.groups].sort((a, b) =>
    a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }),
  );

  async function run(action: () => Promise<unknown>) {
    setError(null);
    try {
      await action();
    } catch (failure) {
      setError(toAppError(failure).code);
    } finally {
      await refresh();
    }
  }

  function connect(host: HostEntry) {
    if (host.protocol.kind === 'rdp') {
      openRdp(host);
    } else {
      openHost(host, snapshot.identities);
    }
  }

  /** Hôte RDP : bureau distant dans un onglet, moteur intégré (RDP-03). */
  function openRdp(host: HostEntry) {
    const identity = snapshot.identities.find((i) => i.id === host.identityId);
    useSessions.getState().openRdpTab({
      host: host.address,
      port: host.port,
      username: effectiveUsername(host.username, identity?.username),
      authKind: 'password',
      keyFile: null,
      label: host.name,
      hostId: host.id,
    });
  }

  /** Hôte RDP : le cœur lance le client du système avec l'identité du coffre (RDP-02). */
  async function launchRdp(host: HostEntry) {
    setError(null);
    setNotice(null);
    try {
      const result = await rdpLaunch(host.id);
      setNotice(
        t(result.existingCredential ? 'hosts.rdpExistingCredential' : 'hosts.rdpLaunched', {
          name: host.name,
        }),
      );
    } catch (failure) {
      setError(toAppError(failure).code);
    }
  }

  const groupChip = (target: GroupFilter, label: string, count: number) => (
    <li>
      <button
        type="button"
        aria-current={sameFilter(filter, target) ? 'true' : undefined}
        onClick={() => {
          setFilter(target);
        }}
        className={cn(
          'flex items-center gap-2 rounded-full border px-3 py-1 text-sm whitespace-nowrap outline-none transition-colors',
          'hover:bg-accent focus-visible:ring-[3px] focus-visible:ring-ring/50',
          sameFilter(filter, target)
            ? 'border-primary/60 bg-accent font-medium text-accent-foreground'
            : 'bg-card text-muted-foreground',
        )}
      >
        <span className="max-w-48 truncate">{label}</span>
        <span className="text-xs opacity-70">{count}</span>
      </button>
    </li>
  );

  return (
    <div className="flex h-full min-h-0 flex-col">
      <section
        aria-labelledby="hosts-title"
        className="mx-auto flex min-h-0 w-full max-w-7xl flex-1 flex-col gap-4 overflow-auto p-6"
      >
        <div className="flex flex-wrap items-center gap-3">
          <h1 id="hosts-title" className="font-display text-2xl font-semibold">
            {t('nav.hosts')}
          </h1>
          <div className="relative ml-auto w-64">
            <Search
              aria-hidden="true"
              className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 opacity-60"
            />
            <Input
              type="search"
              aria-label={t('hosts.search')}
              placeholder={t('hosts.search')}
              value={query}
              onChange={(e) => {
                setQuery(e.target.value);
              }}
              className="pl-8"
              maxLength={256}
            />
          </div>
          <Button
            variant="outline"
            onClick={() => {
              useSessions.getState().openTab();
            }}
          >
            <SquareTerminal aria-hidden="true" />
            {t('hosts.quickConnect')}
          </Button>
          <Button
            onClick={() => {
              setDialog({ kind: 'host', host: null });
            }}
          >
            <Plus aria-hidden="true" />
            {t('hosts.newHost')}
          </Button>
        </div>

        <SecurityBanner confirmed={confirmedCount(trustLists)} openSessions={openSessions} />

        <div className="flex flex-wrap items-center gap-2">
          <nav aria-label={t('hosts.groups')} className="min-w-0">
            <ul className="flex flex-wrap items-center gap-1.5">
              {groupChip({ kind: 'all' }, t('hosts.allHosts'), snapshot.hosts.length)}
              {groupChip(
                { kind: 'ungrouped' },
                t('hosts.ungrouped'),
                snapshot.hosts.filter((h) => h.groupId === null).length,
              )}
              {groups.map((group) => (
                <Fragment key={group.id}>
                  {groupChip(
                    { kind: 'group', id: group.id },
                    group.name,
                    snapshot.hosts.filter((h) => h.groupId === group.id).length,
                  )}
                </Fragment>
              ))}
            </ul>
          </nav>
          <Button
            size="icon"
            variant="ghost"
            className="size-8"
            aria-label={t('hosts.newGroup')}
            title={t('hosts.newGroup')}
            onClick={() => {
              setDialog({ kind: 'group', group: null });
            }}
          >
            <FolderPlus aria-hidden="true" />
          </Button>
          {selectedGroup && (
            <>
              <Button
                size="sm"
                variant="ghost"
                onClick={() => {
                  setDialog({ kind: 'group', group: selectedGroup });
                }}
              >
                <Pencil aria-hidden="true" />
                {t('common.rename')}
              </Button>
              <Button
                size="sm"
                variant="ghost"
                onClick={() => {
                  setDialog({ kind: 'deleteGroup', group: selectedGroup });
                }}
              >
                <Trash2 aria-hidden="true" />
                {t('common.delete')}
              </Button>
            </>
          )}
        </div>

        {error && <ErrorMessage code={error} />}
        {notice && (
          <p role="status" className="rounded-md border bg-muted/50 px-3 py-2 text-sm">
            {notice}
          </p>
        )}

        {visible.length === 0 ? (
          <p className="py-12 text-center text-sm text-muted-foreground">
            {snapshot.hosts.length === 0 ? t('hosts.empty') : t('hosts.noMatch')}
          </p>
        ) : (
          <ul
            aria-label={t('hosts.list')}
            className="grid grid-cols-[repeat(auto-fill,minmax(16rem,1fr))] gap-3"
          >
            {visible.map((host) => {
              const identity = snapshot.identities.find((i) => i.id === host.identityId);
              return (
                <HostCard
                  key={host.id}
                  host={host}
                  user={effectiveUsername(host.username, identity?.username)}
                  trust={hostTrust(host, trustLists)}
                  onConnect={() => {
                    connect(host);
                  }}
                  onLaunchSystem={() => void launchRdp(host)}
                  onEdit={() => {
                    setDialog({ kind: 'host', host });
                  }}
                  onDelete={() => {
                    setDialog({ kind: 'deleteHost', host });
                  }}
                />
              );
            })}
          </ul>
        )}

        <p className="mt-auto flex flex-wrap items-center gap-1 pt-2 text-xs text-muted-foreground">
          <FileInput aria-hidden="true" className="size-3.5" />
          <span>{t('import.lineLabel')}</span>
          <Button
            size="sm"
            variant="ghost"
            className="h-6 px-1.5 text-xs text-primary"
            onClick={() => void previewImport('default')}
          >
            {t('import.fromConfig')}
          </Button>
          <span aria-hidden="true">·</span>
          <Button
            size="sm"
            variant="ghost"
            className="h-6 px-1.5 text-xs text-primary"
            onClick={() => void previewImport('pick')}
          >
            {t('import.fromOtherFile')}
          </Button>
        </p>
      </section>

      {dialog?.kind === 'host' && (
        <HostForm
          host={dialog.host}
          defaultGroupId={filter.kind === 'group' ? filter.id : null}
          groups={groups}
          identities={snapshot.identities}
          keys={snapshot.keys}
          onSaved={() => void refresh()}
          onKeysChanged={refresh}
          onClose={() => {
            setDialog(null);
          }}
        />
      )}
      {dialog?.kind === 'group' && (
        <NameDialog
          title={dialog.group ? t('hosts.renameGroup') : t('hosts.newGroup')}
          label={t('hosts.groupName')}
          initial={dialog.group?.name ?? ''}
          onSave={async (name) => {
            await groupSave({ id: dialog.group?.id ?? null, name });
            await refresh();
          }}
          onClose={() => {
            setDialog(null);
          }}
        />
      )}
      {dialog?.kind === 'deleteHost' && (
        <ConfirmDialog
          title={t('hosts.deleteHostTitle')}
          message={t('hosts.deleteHostMessage', { name: dialog.host.name })}
          confirmLabel={t('common.delete')}
          destructive
          onCancel={() => {
            setDialog(null);
          }}
          onConfirm={() => {
            const target = dialog.host;
            setDialog(null);
            void run(() => hostDelete(target.id));
          }}
        />
      )}
      {dialog?.kind === 'deleteGroup' && (
        <ConfirmDialog
          title={t('hosts.deleteGroupTitle')}
          message={t('hosts.deleteGroupMessage', { name: dialog.group.name })}
          confirmLabel={t('common.delete')}
          destructive
          onCancel={() => {
            setDialog(null);
          }}
          onConfirm={() => {
            const target = dialog.group;
            setDialog(null);
            setFilter({ kind: 'all' });
            void run(() => groupDelete(target.id));
          }}
        />
      )}
      {importPreview && (
        <SshConfigImportDialog
          preview={importPreview}
          onClose={() => {
            setImportPreview(null);
          }}
          onImported={(count) => {
            setImportPreview(null);
            setNotice(t('import.doneConfig', { count }));
            void refresh();
          }}
        />
      )}
    </div>
  );
}
