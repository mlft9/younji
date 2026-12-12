import { Fingerprint, LoaderCircle } from 'lucide-react';
import { type SyntheticEvent, useEffect, useId, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { ErrorMessage } from '@/features/connect/ErrorMessage';
import {
  toAppError,
  vaultSystemUnlockDisable,
  vaultSystemUnlockEnable,
  vaultSystemUnlockStatus,
} from '@/lib/ipc';
import type { SystemUnlockStatus } from '@/lib/types';

/**
 * Déverrouillage par le système (VLT-05) : Windows Hello ou trousseau du système, en option.
 * L'activation exige le mot de passe maître (vérifié par le cœur, champ vidé dès l'envoi) ;
 * la désactivation efface la DEK protégée et le secret du système.
 */
export function SystemUnlockSection() {
  const { t } = useTranslation();
  const id = useId();
  const [status, setStatus] = useState<SystemUnlockStatus | null>(null);
  const [password, setPassword] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [message, setMessage] = useState<'enabled' | 'disabled' | null>(null);
  const [busy, setBusy] = useState(false);

  async function refresh() {
    try {
      setStatus(await vaultSystemUnlockStatus());
    } catch {
      setStatus(null);
    }
  }

  useEffect(() => {
    let cancelled = false;
    vaultSystemUnlockStatus()
      .then((value) => {
        if (!cancelled) setStatus(value);
      })
      .catch(() => {
        // Hors de Tauri ou état illisible : la section reste masquée.
      });
    return () => {
      cancelled = true;
    };
  }, []);

  if (!status?.method) return null;
  const method = status.method;

  async function enable(event: SyntheticEvent) {
    event.preventDefault();
    if (password === '') {
      setError('vault.current_password_required');
      return;
    }
    const secret = password;
    setPassword('');
    setError(null);
    setMessage(null);
    setBusy(true);
    try {
      await vaultSystemUnlockEnable(secret);
      setMessage('enabled');
    } catch (failure) {
      setError(toAppError(failure).code);
    } finally {
      setBusy(false);
      await refresh();
    }
  }

  async function disable() {
    setError(null);
    setMessage(null);
    setBusy(true);
    try {
      await vaultSystemUnlockDisable();
      setMessage('disabled');
    } catch (failure) {
      setError(toAppError(failure).code);
    } finally {
      setBusy(false);
      await refresh();
    }
  }

  return (
    <div className="flex flex-col gap-3" aria-labelledby={`${id}-title`} role="group">
      <h3 id={`${id}-title`} className="flex items-center gap-2 text-sm font-medium">
        <Fingerprint aria-hidden="true" className="size-4" />
        {t(`settings.systemUnlock.title.${method}`)}
      </h3>
      <p className="text-xs text-muted-foreground">
        {t(`settings.systemUnlock.description.${method}`)}
      </p>
      <p className="text-xs text-muted-foreground">{t('settings.systemUnlock.fallback')}</p>
      {error && <ErrorMessage code={error} />}
      {message && (
        <p role="status" className="text-sm text-emerald-700 dark:text-emerald-400">
          {t(`settings.systemUnlock.${message}`)}
        </p>
      )}
      {status.enabled ? (
        <div className="flex flex-col gap-2">
          <p className="text-sm">{t('settings.systemUnlock.active')}</p>
          <Button
            type="button"
            variant="outline"
            className="self-start"
            disabled={busy}
            onClick={() => void disable()}
          >
            {busy && <LoaderCircle aria-hidden="true" className="animate-spin" />}
            {t('settings.systemUnlock.disable')}
          </Button>
        </div>
      ) : (
        <form onSubmit={(event) => void enable(event)} noValidate className="flex flex-col gap-2">
          {method === 'windowsHello' && (
            <p className="text-xs text-muted-foreground">
              {t('settings.systemUnlock.twoGestures')}
            </p>
          )}
          <label htmlFor={`${id}-password`} className="text-sm font-medium">
            {t('settings.systemUnlock.password')}
          </label>
          <Input
            id={`${id}-password`}
            type="password"
            value={password}
            onChange={(e) => {
              setPassword(e.target.value);
            }}
            autoComplete="current-password"
            maxLength={1024}
            className="max-w-xs"
            disabled={busy}
          />
          <Button type="submit" variant="outline" className="self-start" disabled={busy}>
            {busy && <LoaderCircle aria-hidden="true" className="animate-spin" />}
            {t(`settings.systemUnlock.enable.${method}`)}
          </Button>
        </form>
      )}
    </div>
  );
}
