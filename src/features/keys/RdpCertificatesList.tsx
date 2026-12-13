import { RotateCw, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { ConfirmDialog } from '@/components/ConfirmDialog';
import { Button } from '@/components/ui/button';
import { ErrorMessage } from '@/features/connect/ErrorMessage';
import { formatFingerprint } from '@/features/rdp/fingerprint';
import { rdpCertificateDelete, rdpCertificateList, toAppError } from '@/lib/ipc';
import type { RdpCertificateEntry } from '@/lib/types';

/**
 * Certificats RDP acceptés (TOFU). Supprimer un certificat est le seul moyen de débloquer un
 * serveur dont le certificat a changé : la suppression passe par un avertissement explicite.
 */
export function RdpCertificatesList() {
  const { t } = useTranslation();
  const [entries, setEntries] = useState<RdpCertificateEntry[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [toDelete, setToDelete] = useState<RdpCertificateEntry | null>(null);

  const load = useCallback(async () => {
    try {
      setEntries(await rdpCertificateList());
      setError(null);
    } catch (failure) {
      setError(toAppError(failure).code);
    }
  }, []);

  useEffect(() => {
    let cancelled = false;
    rdpCertificateList()
      .then((list) => {
        if (!cancelled) setEntries(list);
      })
      .catch((failure: unknown) => {
        if (!cancelled) setError(toAppError(failure).code);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  async function remove(entry: RdpCertificateEntry) {
    try {
      await rdpCertificateDelete(entry);
    } catch (failure) {
      setError(toAppError(failure).code);
    }
    await load();
  }

  return (
    <section aria-labelledby="rdp-certificates-title" className="flex flex-col gap-3">
      <div className="flex items-center gap-2">
        <h2 id="rdp-certificates-title" className="font-display text-base font-semibold">
          {t('rdp.certificates.title')}
        </h2>
        <Button
          size="icon"
          variant="ghost"
          className="ml-auto size-8"
          aria-label={t('common.refresh')}
          title={t('common.refresh')}
          onClick={() => void load()}
        >
          <RotateCw aria-hidden="true" />
        </Button>
      </div>
      <p className="text-sm text-muted-foreground">{t('rdp.certificates.intro')}</p>
      {error && <ErrorMessage code={error} />}
      {entries?.length === 0 && (
        <p className="text-sm text-muted-foreground">{t('rdp.certificates.empty')}</p>
      )}
      {entries && entries.length > 0 && (
        <ul aria-label={t('rdp.certificates.title')} className="flex flex-col gap-1">
          {entries.map((entry) => (
            <li
              key={entry.endpoint}
              className="flex items-center gap-3 rounded-xl border bg-card px-3 py-2.5"
            >
              <span className="flex min-w-0 flex-1 flex-col">
                <span className="truncate font-mono text-sm">{entry.endpoint}</span>
                <span className="truncate font-mono text-xs text-muted-foreground">
                  SHA-256 {formatFingerprint(entry.sha256)}
                </span>
              </span>
              <Button
                size="icon"
                variant="ghost"
                className="size-8"
                aria-label={t('rdp.certificates.delete', { host: entry.endpoint })}
                title={t('common.delete')}
                onClick={() => {
                  setToDelete(entry);
                }}
              >
                <Trash2 aria-hidden="true" />
              </Button>
            </li>
          ))}
        </ul>
      )}
      {toDelete && (
        <ConfirmDialog
          title={t('rdp.certificates.deleteTitle')}
          message={t('rdp.certificates.deleteMessage', {
            host: toDelete.endpoint,
            fingerprint: formatFingerprint(toDelete.sha256),
          })}
          confirmLabel={t('rdp.certificates.deleteConfirm')}
          destructive
          onCancel={() => {
            setToDelete(null);
          }}
          onConfirm={() => {
            const entry = toDelete;
            setToDelete(null);
            void remove(entry);
          }}
        />
      )}
    </section>
  );
}
