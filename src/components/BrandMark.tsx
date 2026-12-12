import { useTranslation } from 'react-i18next';

/**
 * Logo Younji en grand (identité Aurore) : le « Y » sur pastille en dégradé, le nom en Sora et
 * la promesse. Utilisé sur les écrans de création et de déverrouillage du coffre, la première
 * impression de l'application.
 */
export function BrandMark() {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col items-center gap-3 text-center">
      <span
        aria-hidden="true"
        className="flex size-16 items-center justify-center rounded-2xl bg-brand font-display text-3xl font-bold text-primary-foreground shadow-lg"
      >
        Y
      </span>
      <div className="flex flex-col gap-0.5">
        <span className="font-display text-3xl font-semibold tracking-tight">{t('app.name')}</span>
        <span className="text-sm text-muted-foreground">{t('app.tagline')}</span>
      </div>
    </div>
  );
}
