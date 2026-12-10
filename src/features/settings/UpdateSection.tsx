import { Download, RefreshCw } from 'lucide-react';
import { useId, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { Button } from '@/components/ui/button';
import { ErrorMessage } from '@/features/connect/ErrorMessage';
import { appUpdateCheck, appUpdateInstall, toAppError } from '@/lib/ipc';
import type { UpdateInfo } from '@/lib/types';

type State =
  | { kind: 'idle' }
  | { kind: 'checking' }
  | { kind: 'upToDate' }
  | { kind: 'available'; update: UpdateInfo }
  | { kind: 'downloading'; update: UpdateInfo; percent: number | null }
  | { kind: 'installing'; update: UpdateInfo };

/**
 * Mises à jour intégrées (APP-07) : vérification **uniquement sur clic** (aucun appel réseau
 * automatique). Le cœur vérifie la signature de l'installeur avant de l'exécuter ; les sessions
 * sont fermées et le coffre verrouillé avant l'installation, puis l'application redémarre.
 */
export function UpdateSection() {
  const { t } = useTranslation();
  const id = useId();
  const [state, setState] = useState<State>({ kind: 'idle' });
  const [error, setError] = useState<string | null>(null);
  const busy =
    state.kind === 'checking' || state.kind === 'downloading' || state.kind === 'installing';

  async function check() {
    setError(null);
    setState({ kind: 'checking' });
    try {
      const update = await appUpdateCheck();
      setState(update ? { kind: 'available', update } : { kind: 'upToDate' });
    } catch (failure) {
      setError(toAppError(failure).code);
      setState({ kind: 'idle' });
    }
  }

  async function install(update: UpdateInfo) {
    setError(null);
    setState({ kind: 'downloading', update, percent: null });
    try {
      await appUpdateInstall((progress) => {
        if (progress.type === 'installing') {
          setState({ kind: 'installing', update });
        } else {
          const percent =
            progress.total && progress.total > 0
              ? Math.min(100, Math.floor((progress.downloaded * 100) / progress.total))
              : null;
          setState({ kind: 'downloading', update, percent });
        }
      });
    } catch (failure) {
      setError(toAppError(failure).code);
      setState({ kind: 'available', update });
    }
  }

  return (
    <section aria-labelledby={`${id}-heading`} className="flex flex-col gap-3">
      <h2 id={`${id}-heading`} className="text-sm font-semibold text-muted-foreground">
        {t('update.title')}
      </h2>
      <p className="text-xs text-muted-foreground">{t('update.description')}</p>
      {error && <ErrorMessage code={error} />}
      <div className="flex flex-wrap items-center gap-2">
        <Button variant="outline" size="sm" disabled={busy} onClick={() => void check()}>
          <RefreshCw
            aria-hidden="true"
            className={state.kind === 'checking' ? 'animate-spin' : ''}
          />
          {t(state.kind === 'checking' ? 'update.checking' : 'update.check')}
        </Button>
        {state.kind === 'upToDate' && (
          <p role="status" className="text-sm text-emerald-700 dark:text-emerald-400">
            {t('update.upToDate')}
          </p>
        )}
      </div>
      {(state.kind === 'available' ||
        state.kind === 'downloading' ||
        state.kind === 'installing') && (
        <div className="flex flex-col gap-2 rounded-md border px-3 py-3">
          <p className="text-sm font-medium">
            {t('update.available', {
              version: state.update.version,
              current: state.update.currentVersion,
            })}
          </p>
          {state.update.notes && (
            // Texte brut venant du serveur de mises à jour : jamais interprété comme du HTML.
            <p className="max-h-40 overflow-auto text-xs whitespace-pre-wrap text-muted-foreground">
              {state.update.notes}
            </p>
          )}
          <p className="text-xs text-muted-foreground">{t('update.installWarning')}</p>
          <div className="flex items-center gap-2">
            <Button
              size="sm"
              disabled={state.kind !== 'available'}
              onClick={() => {
                if (state.kind === 'available') void install(state.update);
              }}
            >
              <Download aria-hidden="true" />
              {t('update.install')}
            </Button>
            {state.kind === 'downloading' && (
              <span role="status" className="text-sm text-muted-foreground">
                {state.percent === null
                  ? t('update.downloading')
                  : t('update.downloadingPercent', { percent: state.percent })}
              </span>
            )}
            {state.kind === 'installing' && (
              <span role="status" className="text-sm text-muted-foreground">
                {t('update.installing')}
              </span>
            )}
          </div>
        </div>
      )}
    </section>
  );
}
