import { Activity, Atom, Fingerprint, LockKeyhole } from 'lucide-react';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';

interface Props {
  /** Clés d'hôte confirmées, ou `null` si la liste n'a pas pu être lue. */
  confirmed: number | null;
  openSessions: number;
}

/**
 * Bandeau de sécurité de l'écran Hôtes (étape 13bis, R4). Il ne montre que des informations
 * publiques : nombres, et primitives fixées par `docs/SECURITE.md` (chiffrement du coffre) et
 * par `core-ssh` (échange de clés post-quantique proposé en premier).
 */
export function SecurityBanner({ confirmed, openSessions }: Props) {
  const { t } = useTranslation();
  return (
    <section
      aria-label={t('hosts.banner.label')}
      className="surface-glass grid grid-cols-2 gap-px overflow-hidden rounded-2xl border bg-border lg:grid-cols-4"
    >
      <Stat
        icon={<Fingerprint aria-hidden="true" className="size-4 text-success" />}
        label={t('hosts.banner.fingerprints')}
        value={confirmed === null ? '—' : String(confirmed)}
        hint={t('hosts.banner.fingerprintsHint')}
      />
      <Stat
        icon={<LockKeyhole aria-hidden="true" className="size-4 text-primary" />}
        label={t('hosts.banner.vault')}
        value="XChaCha20-Poly1305"
        hint={t('hosts.banner.vaultHint')}
      />
      <Stat
        icon={<Atom aria-hidden="true" className="size-4 text-primary" />}
        label={t('hosts.banner.kex')}
        value={t('hosts.banner.kexValue', { kex: 'ML-KEM-768 + X25519' })}
        hint={t('hosts.banner.kexHint')}
      />
      <Stat
        icon={<Activity aria-hidden="true" className="size-4 text-primary" />}
        label={t('hosts.banner.sessions')}
        value={String(openSessions)}
        hint={t('hosts.banner.sessionsHint')}
      />
    </section>
  );
}

function Stat({
  icon,
  label,
  value,
  hint,
}: {
  icon: ReactNode;
  label: string;
  value: string;
  hint: string;
}) {
  return (
    <div className="flex min-w-0 flex-col gap-1 bg-card px-4 py-3" title={hint}>
      <span className="flex items-center gap-2 text-xs text-muted-foreground">
        {icon}
        {label}
      </span>
      <span className="truncate font-display text-base font-semibold">{value}</span>
      <span className="sr-only">{hint}</span>
    </div>
  );
}
