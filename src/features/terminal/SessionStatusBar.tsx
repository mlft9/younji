import { Atom, LockKeyhole, ShieldCheck, TriangleAlert } from 'lucide-react';
import { useTranslation } from 'react-i18next';

import type { SessionSecurity } from '@/lib/types';
import { cn } from '@/lib/utils';

import { isPostQuantumKex } from './security';

/**
 * Barre d'état sous un terminal SSH (étape 13bis, R5) : clé d'hôte vérifiée et son empreinte,
 * échange de clés et chiffrement négociés. Données publiques, fournies par le cœur à la
 * connexion ; rien ne vient d'une saisie ni d'un secret.
 */
export function SessionStatusBar({ security }: { security: SessionSecurity }) {
  const { t } = useTranslation();
  const postQuantum = isPostQuantumKex(security.kex);
  return (
    <div
      role="group"
      aria-label={t('session.status.label')}
      className="flex h-7 shrink-0 items-center gap-4 overflow-x-auto border-t bg-card px-3 text-xs whitespace-nowrap text-muted-foreground"
    >
      {security.hostKey && (
        <span
          className="flex items-center gap-1.5"
          title={`${security.hostKey.algorithm} ${security.hostKey.fingerprint}`}
        >
          <ShieldCheck aria-hidden="true" className="size-3.5 text-success" />
          <span className="text-foreground">{t('session.status.hostKeyVerified')}</span>
          <span className="max-w-64 truncate font-mono select-text">
            {security.hostKey.fingerprint}
          </span>
        </span>
      )}
      {security.kex && (
        <span className="flex items-center gap-1.5" title={t('session.status.kexHint')}>
          {postQuantum ? (
            <Atom aria-hidden="true" className="size-3.5 text-primary" />
          ) : (
            <TriangleAlert aria-hidden="true" className="size-3.5 text-warning" />
          )}
          <span className="font-mono">{security.kex}</span>
          <span className={cn(postQuantum ? 'text-primary' : 'text-warning')}>
            {t(postQuantum ? 'session.status.postQuantum' : 'session.status.classic')}
          </span>
        </span>
      )}
      {security.cipher && (
        <span className="flex items-center gap-1.5" title={t('session.status.cipherHint')}>
          <LockKeyhole aria-hidden="true" className="size-3.5" />
          <span className="font-mono">{security.cipher}</span>
        </span>
      )}
      <span className="ml-auto">UTF-8</span>
    </div>
  );
}
