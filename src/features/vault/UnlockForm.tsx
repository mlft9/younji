import { Fingerprint, LoaderCircle, LockKeyhole, LockOpen } from 'lucide-react';
import { type SyntheticEvent, useEffect, useId, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { ErrorMessage } from '@/features/connect/ErrorMessage';
import {
  toAppError,
  vaultSystemUnlockStatus,
  vaultUnlock,
  vaultUnlockSystem,
  vaultUnlockWait,
} from '@/lib/ipc';
import type { LockReason, SystemUnlockMethod } from '@/lib/types';

interface UnlockFormProps {
  /** Cause du verrouillage précédent, expliquée à l'utilisateur. */
  reason: LockReason | null;
  onUnlocked: () => void;
}

/**
 * Déverrouillage du coffre. Un échec affiche toujours le même message, sans indiquer si le
 * mot de passe est faux ou le fichier abîmé. Le délai après plusieurs échecs est imposé par
 * le cœur, avant chaque tentative (mot de passe comme Windows Hello) : ici, on se contente
 * d'afficher un compte à rebours et de bloquer les boutons, pour qu'un clic ne reste pas
 * silencieusement en attente.
 *
 * Si le déverrouillage par le système est activé (VLT-05), un bouton le propose. Il n'est
 * jamais déclenché automatiquement : le geste Windows Hello ou l'accès au trousseau suit
 * toujours un clic de l'utilisateur.
 */
export function UnlockForm({ reason, onUnlocked }: UnlockFormProps) {
  const { t } = useTranslation();
  const id = useId();
  const [password, setPassword] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [systemMethod, setSystemMethod] = useState<SystemUnlockMethod | null>(null);
  /** Fin de l'attente imposée par le cœur (horodatage local), ou `null` sans attente. */
  const [waitUntil, setWaitUntil] = useState<number | null>(null);
  const [waitSeconds, setWaitSeconds] = useState(0);
  const waiting = waitSeconds > 0;

  function applyWait(ms: number) {
    if (ms > 0) {
      setWaitUntil(Date.now() + ms);
      setWaitSeconds(Math.ceil(ms / 1000));
    } else {
      setWaitUntil(null);
      setWaitSeconds(0);
    }
  }

  /** Demande au cœur l'attente restante. Un échec de lecture n'affiche rien : le délai reste imposé. */
  async function refreshWait() {
    try {
      applyWait(await vaultUnlockWait());
    } catch {
      // Hors de Tauri ou commande indisponible : pas de compte à rebours.
    }
  }

  useEffect(() => {
    if (waitUntil === null) return;
    const timer = setInterval(() => {
      const left = Math.max(0, Math.ceil((waitUntil - Date.now()) / 1000));
      setWaitSeconds(left);
      if (left === 0) setWaitUntil(null);
    }, 250);
    return () => {
      clearInterval(timer);
    };
  }, [waitUntil]);

  // Attente déjà en cours à l'affichage (verrouillage pendant un délai, par exemple).
  useEffect(() => {
    let cancelled = false;
    vaultUnlockWait()
      .then((ms) => {
        if (!cancelled && ms > 0) {
          setWaitUntil(Date.now() + ms);
          setWaitSeconds(Math.ceil(ms / 1000));
        }
      })
      .catch(() => {
        // Hors de Tauri ou commande indisponible : pas de compte à rebours.
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    vaultSystemUnlockStatus()
      .then((status) => {
        if (!cancelled) setSystemMethod(status.enabled ? status.method : null);
      })
      .catch(() => {
        // Hors de Tauri ou état illisible : seul le mot de passe est proposé.
      });
    return () => {
      cancelled = true;
    };
  }, []);

  async function unlockWithSystem() {
    setError(null);
    setBusy(true);
    try {
      await vaultUnlockSystem();
      onUnlocked();
    } catch (failure) {
      const code = toAppError(failure).code;
      setError(code);
      // Activation périmée ou supprimée par le cœur : le bouton disparaît.
      if (code === 'vault.system_unlock_invalid' || code === 'sysunlock.not_enabled') {
        setSystemMethod(null);
      }
    } finally {
      setBusy(false);
    }
    await refreshWait();
  }

  async function submit(event: SyntheticEvent) {
    event.preventDefault();
    if (password === '') return;
    const secret = password;
    setPassword('');
    setError(null);
    setBusy(true);
    try {
      await vaultUnlock(secret);
      onUnlocked();
    } catch (failure) {
      setError(toAppError(failure).code);
      await refreshWait();
    } finally {
      setBusy(false);
    }
  }

  return (
    <form
      onSubmit={(event) => void submit(event)}
      noValidate
      aria-labelledby={`${id}-title`}
      className="flex w-full max-w-sm flex-col gap-4 surface-glass rounded-2xl border bg-card p-6"
    >
      <h1 id={`${id}-title`} className="flex items-center gap-2 font-display text-lg font-semibold">
        <LockKeyhole aria-hidden="true" className="size-5 text-primary" />
        {t('vault.unlock.title')}
      </h1>
      {reason && reason !== 'manual' && (
        <p className="text-sm text-muted-foreground">{t(`vault.unlock.reason.${reason}`)}</p>
      )}
      {error && <ErrorMessage code={error} />}
      {waiting && (
        <p role="status" aria-live="polite" className="text-sm text-muted-foreground">
          {t('vault.unlock.wait', { count: waitSeconds })}
        </p>
      )}
      <div className="flex flex-col gap-1.5">
        <label htmlFor={`${id}-password`} className="text-sm font-medium">
          {t('vault.unlock.password')}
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
          disabled={busy}
          autoFocus
        />
      </div>
      <Button type="submit" className="self-end" disabled={busy || waiting || password === ''}>
        {busy ? (
          <LoaderCircle aria-hidden="true" className="animate-spin" />
        ) : (
          <LockOpen aria-hidden="true" />
        )}
        {busy ? t('vault.unlock.unlocking') : t('vault.unlock.submit')}
      </Button>
      {systemMethod && (
        <Button
          type="button"
          variant="outline"
          disabled={busy || waiting}
          onClick={() => void unlockWithSystem()}
        >
          <Fingerprint aria-hidden="true" />
          {t(`vault.unlock.system.${systemMethod}`)}
        </Button>
      )}
    </form>
  );
}
