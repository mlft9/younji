import { Lock, ShieldCheck } from 'lucide-react';
import { useId } from 'react';
import { useTranslation } from 'react-i18next';

import { formatShortcut } from '@/features/shortcuts/shortcuts';
import { useVault } from '@/stores/vault';

import { lockNow } from './lock';

/**
 * Pastille « Coffre » en haut à droite de la barre d'onglets (étape 13bis, R2).
 *
 * Le bouton Verrouiller quitte le bas de la barre latérale, où il touchait « Paramètres » : un
 * clic qui glissait fermait le coffre et toutes les sessions. Il reste un geste en un clic, sans
 * confirmation, parce que verrouiller est l'action de sécurité qui doit rester immédiate.
 * Le délai affiché est le réglage du coffre, pas un compte à rebours : seul le cœur connaît
 * l'instant exact du verrouillage automatique.
 */
export function VaultPill() {
  const { t } = useTranslation();
  const minutes = useVault((s) => s.snapshot.autoLockMinutes);
  const shortcut = formatShortcut('lock', t);
  const autoLock = t('vault.pill.autoLock', { count: minutes });
  const autoLockId = useId();

  return (
    <div className="mb-1 ml-auto flex shrink-0 items-center gap-1 self-center rounded-full border bg-card py-0.5 pr-0.5 pl-2.5 shadow-xs">
      <ShieldCheck aria-hidden="true" className="size-3.5 shrink-0 text-success" />
      <span
        className="hidden pr-1 text-xs whitespace-nowrap text-muted-foreground md:inline"
        title={autoLock}
      >
        {t('vault.pill.open')}
      </span>
      <button
        type="button"
        aria-label={t('vault.pill.lockLabel', { shortcut })}
        aria-describedby={autoLockId}
        title={`${t('vault.pill.lockLabel', { shortcut })}\n${autoLock}`}
        className="flex h-7 items-center gap-1.5 rounded-full bg-secondary px-2.5 text-xs font-semibold text-secondary-foreground outline-none transition-colors hover:bg-accent focus-visible:ring-[3px] focus-visible:ring-ring/50"
        onClick={() => void lockNow()}
      >
        <Lock aria-hidden="true" className="size-3.5" />
        {t('vault.lock')}
      </button>
      {/* Délai rendu accessible au clavier et aux lecteurs d'écran, même sur fenêtre étroite. */}
      <span id={autoLockId} className="sr-only">
        {autoLock}
      </span>
    </div>
  );
}
