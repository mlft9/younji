import { ShieldAlert } from 'lucide-react';
import { useId } from 'react';
import { useTranslation } from 'react-i18next';

import { Button } from '@/components/ui/button';
import type { RdpTabState } from '@/stores/sessions';

import { formatFingerprint } from './fingerprint';

interface RdpCertificateChangedAlertProps {
  change: NonNullable<RdpTabState['certificateChange']>;
  onClose: () => void;
  onManage: () => void;
}

/**
 * Certificat RDP modifié : la connexion est refusée avant tout envoi d'identifiant, et il
 * n'existe **aucun** bouton pour continuer. Déblocage : supprimer l'ancien certificat, après
 * vérification, dans la gestion des clés.
 */
export function RdpCertificateChangedAlert({
  change,
  onClose,
  onManage,
}: RdpCertificateChangedAlertProps) {
  const { t } = useTranslation();
  const id = useId();
  const row = (label: string, sha256: string) => (
    <div className="flex flex-col gap-1 rounded-xl border bg-secondary/60 px-3 py-2.5">
      <span className="text-xs font-medium text-muted-foreground">{label}</span>
      <span className="font-mono text-xs break-all select-all">{formatFingerprint(sha256)}</span>
    </div>
  );
  return (
    <section
      role="alert"
      aria-labelledby={`${id}-title`}
      className="flex w-full max-w-xl flex-col gap-4 rounded-lg border-2 border-destructive bg-background p-6 shadow-lg"
    >
      <h2
        id={`${id}-title`}
        className="flex items-center gap-2 text-lg font-semibold text-destructive"
      >
        <ShieldAlert aria-hidden="true" className="size-6" />
        {t('rdp.certificate.changedTitle')}
      </h2>
      <p className="text-sm font-medium">
        {t('rdp.certificate.changedWarning', { host: change.endpoint })}
      </p>
      <p className="text-sm">{t('rdp.certificate.changedExplanation')}</p>
      {row(t('rdp.certificate.presented'), change.sha256)}
      {row(t('rdp.certificate.known'), change.expected)}
      <p className="text-sm text-muted-foreground">
        {t('rdp.certificate.unblock', { host: change.endpoint })}
      </p>
      <div className="flex justify-end gap-2">
        <Button variant="outline" onClick={onManage}>
          {t('rdp.certificate.manage')}
        </Button>
        <Button variant="outline" onClick={onClose}>
          {t('common.close')}
        </Button>
      </div>
    </section>
  );
}
