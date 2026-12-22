import { ShieldQuestion } from 'lucide-react';
import { useId } from 'react';
import { useTranslation } from 'react-i18next';

import { Button } from '@/components/ui/button';
import { Modal } from '@/components/ui/modal';
import type { RdpCertificateInfo } from '@/stores/sessions';

import { ErrorMessage } from '@/features/connect/ErrorMessage';

import { formatFingerprint } from './fingerprint';

interface RdpCertificateDialogProps {
  certificate: RdpCertificateInfo;
  /** Erreur de la décision précédente (confirmation native indisponible pour l'instant). */
  errorCode?: string | null;
  onDecision: (accept: boolean) => void;
}

/**
 * Certificat RDP inconnu (TOFU) : empreinte SHA-256 et acceptation explicite. Aucun identifiant
 * n'a encore été envoyé au serveur. Le focus part sur « Refuser ». Si le mot de passe vient du
 * coffre, « Accepter » ouvre en plus une confirmation affichée par le cœur (ADR-061).
 */
export function RdpCertificateDialog({
  certificate,
  errorCode = null,
  onDecision,
}: RdpCertificateDialogProps) {
  const { t } = useTranslation();
  const id = useId();
  return (
    <Modal
      role="alertdialog"
      labelledBy={`${id}-title`}
      describedBy={`${id}-description`}
      onClose={() => {
        onDecision(false);
      }}
    >
      <h2 id={`${id}-title`} className="flex items-center gap-2 text-lg font-semibold">
        <ShieldQuestion aria-hidden="true" className="size-5" />
        {t('rdp.certificate.unknownTitle')}
      </h2>
      <div id={`${id}-description`} className="flex flex-col gap-3 text-sm">
        <p>{t('rdp.certificate.unknownIntro', { host: certificate.endpoint })}</p>
        <div className="flex flex-col gap-1 rounded-xl border bg-secondary/60 px-3 py-2.5">
          <span className="text-xs font-medium text-muted-foreground">
            {t('rdp.certificate.presented')}
          </span>
          <span className="font-mono text-xs break-all select-all">
            {formatFingerprint(certificate.sha256)}
          </span>
        </div>
        <p className="text-muted-foreground">{t('rdp.certificate.verify')}</p>
        {errorCode && <ErrorMessage code={errorCode} />}
      </div>
      <div className="flex justify-end gap-2">
        <Button
          variant="outline"
          data-autofocus
          onClick={() => {
            onDecision(false);
          }}
        >
          {t('rdp.certificate.reject')}
        </Button>
        <Button
          onClick={() => {
            onDecision(true);
          }}
        >
          {t('rdp.certificate.accept')}
        </Button>
      </div>
    </Modal>
  );
}
