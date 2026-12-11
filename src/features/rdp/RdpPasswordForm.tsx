import { KeyRound } from 'lucide-react';
import { type SyntheticEvent, useId, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';

/**
 * Saisie du mot de passe d'un hôte RDP qui n'en a aucun dans le coffre. Le mot de passe est
 * remis une seule fois au cœur pour cette ouverture, puis oublié : il n'est ni enregistré ni
 * conservé dans l'état de l'onglet.
 */
export function RdpPasswordForm({
  username,
  onSubmit,
  onCancel,
}: {
  username: string;
  onSubmit: (password: string) => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const id = useId();
  const [password, setPassword] = useState('');

  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    if (password === '') return;
    const value = password;
    setPassword('');
    onSubmit(value);
  };

  return (
    <form onSubmit={submit} className="flex w-full max-w-sm flex-col gap-3">
      <div className="flex items-center gap-2 font-medium">
        <KeyRound aria-hidden="true" className="size-4" />
        {t('rdp.passwordTitle')}
      </div>
      <p className="text-sm text-muted-foreground">
        {t('rdp.passwordHint', { username: username || '—' })}
      </p>
      <label htmlFor={id} className="text-sm font-medium">
        {t('connect.password')}
      </label>
      <Input
        id={id}
        type="password"
        value={password}
        onChange={(e) => {
          setPassword(e.target.value);
        }}
        autoComplete="off"
        autoFocus
      />
      <div className="flex justify-end gap-2">
        <Button type="button" variant="ghost" onClick={onCancel}>
          {t('common.cancel')}
        </Button>
        <Button type="submit" disabled={password === ''}>
          {t('connect.submit')}
        </Button>
      </div>
    </form>
  );
}
