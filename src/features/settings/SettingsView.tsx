import { type ReactNode, useEffect, useId, useState } from 'react';
import { useTranslation } from 'react-i18next';

import {
  Info,
  Keyboard,
  Lock,
  MonitorSmartphone,
  Settings2,
  Shield,
  SquareTerminal,
  Archive,
  type LucideIcon,
} from 'lucide-react';

import { Button } from '@/components/ui/button';
import { NativeSelect } from '@/components/ui/native-select';
import { Tabs } from '@/components/ui/tabs';
import { ErrorMessage } from '@/features/connect/ErrorMessage';
import { AUTO_LAYOUT, KEYBOARD_LAYOUTS } from '@/features/rdp/keyboard';
import { formatShortcut, SHORTCUTS, shortcutKeys } from '@/features/shortcuts/shortcuts';
import { lockNow } from '@/features/vault/lock';
import { SUPPORTED_LANGUAGES } from '@/i18n/languages';
import { appInfo, toAppError, vaultSetAutoLock } from '@/lib/ipc';
import {
  type LanguagePreference,
  MAX_FONT_SIZE,
  MIN_FONT_SIZE,
  THEMES,
  type ThemePreference,
  useSettings,
} from '@/stores/settings';
import { SETTINGS_TABS, type SettingsTab, useUi } from '@/stores/ui';
import { useVault } from '@/stores/vault';

import { BackupSection } from '@/features/backup/BackupSection';

import { ChangePasswordForm } from './ChangePasswordForm';
import { SystemUnlockSection } from './SystemUnlockSection';
import { UpdateSection } from './UpdateSection';

const LANGUAGE_OPTIONS: readonly LanguagePreference[] = ['system', ...SUPPORTED_LANGUAGES];
/** Délais proposés (minutes), identiques à ceux acceptés par le cœur. Pas d'option « jamais ». */
const AUTO_LOCK_CHOICES = [1, 5, 10, 15, 30, 60] as const;
const FONT_SIZES = Array.from(
  { length: MAX_FONT_SIZE - MIN_FONT_SIZE + 1 },
  (_, index) => MIN_FONT_SIZE + index,
);

function Field({
  id,
  label,
  description,
  children,
}: {
  id: string;
  label: string;
  description: string;
  children: ReactNode;
}) {
  return (
    <div className="flex flex-col gap-1.5">
      <label htmlFor={id} className="text-sm font-medium">
        {label}
      </label>
      {children}
      <p id={`${id}-description`} className="text-xs text-muted-foreground">
        {description}
      </p>
    </div>
  );
}

const TAB_ICONS: Record<SettingsTab, LucideIcon> = {
  general: Settings2,
  terminal: SquareTerminal,
  rdp: MonitorSmartphone,
  security: Shield,
  backup: Archive,
  shortcuts: Keyboard,
  about: Info,
};

function TabIcon({ tab }: { tab: SettingsTab }) {
  const Icon = TAB_ICONS[tab];
  return <Icon aria-hidden="true" />;
}

function useAppVersion(): string | null {
  const [version, setVersion] = useState<string | null>(null);
  useEffect(() => {
    let cancelled = false;
    appInfo()
      .then((info) => {
        if (!cancelled) setVersion(`${info.version} (${info.commit})`);
      })
      .catch(() => {
        // Hors de Tauri (navigateur, tests) : la version reste « indisponible ».
      });
    return () => {
      cancelled = true;
    };
  }, []);
  return version;
}

/**
 * Paramètres (APP-05), rangés en onglets verticaux (étape 13bis, R3). Aucun réglage n'est ajouté
 * ni retiré par ce rangement ; l'onglet ouvert est mémorisé pendant la session.
 */
export function SettingsView() {
  const { t } = useTranslation();
  const theme = useSettings((s) => s.theme);
  const language = useSettings((s) => s.language);
  const fontSize = useSettings((s) => s.terminalFontSize);
  const setTheme = useSettings((s) => s.setTheme);
  const setLanguage = useSettings((s) => s.setLanguage);
  const setFontSize = useSettings((s) => s.setTerminalFontSize);
  const rdpLayout = useSettings((s) => s.rdpKeyboardLayout);
  const rdpClipboard = useSettings((s) => s.rdpClipboard);
  const setRdpLayout = useSettings((s) => s.setRdpKeyboardLayout);
  const setRdpClipboard = useSettings((s) => s.setRdpClipboard);
  const rdpId = useId();
  const rdpClipboardId = useId();
  const autoLock = useVault((s) => s.snapshot.autoLockMinutes);
  const refreshVault = useVault((s) => s.refresh);
  const [securityError, setSecurityError] = useState<string | null>(null);
  // Change après un changement de mot de passe : la section du déverrouillage par le système
  // relit son état (le cœur l'a désactivé).
  const [passwordVersion, setPasswordVersion] = useState(0);
  const version = useAppVersion();
  const languageId = useId();
  const themeId = useId();
  const fontId = useId();
  const autoLockId = useId();
  const shortcutsId = useId();
  const aboutId = useId();
  const tab = useUi((s) => s.settingsTab);
  const setTab = useUi((s) => s.setSettingsTab);
  const tabs = SETTINGS_TABS.map((value) => ({
    value,
    label: t(`settings.tabs.${value}`),
    icon: <TabIcon tab={value} />,
  }));

  async function changeAutoLock(minutes: number) {
    setSecurityError(null);
    try {
      await vaultSetAutoLock(minutes);
    } catch (failure) {
      setSecurityError(toAppError(failure).code);
    }
    await refreshVault();
  }

  return (
    <div className="mx-auto flex w-full max-w-5xl flex-col gap-6 p-8">
      <h1 className="font-display text-2xl font-semibold">{t('settings.title')}</h1>
      <Tabs
        items={tabs}
        value={tab}
        onValueChange={setTab}
        label={t('settings.tabs.label')}
        orientation="vertical"
      >
        {tab === 'general' && (
          <section aria-labelledby={`${themeId}-heading`} className="flex flex-col gap-5">
            <h2 id={`${themeId}-heading`} className="text-lg font-semibold">
              {t('settings.tabs.general')}
            </h2>
            <Field
              id={languageId}
              label={t('settings.language.label')}
              description={t('settings.language.description')}
            >
              <NativeSelect
                id={languageId}
                aria-describedby={`${languageId}-description`}
                value={language}
                onChange={(e) => {
                  const value = LANGUAGE_OPTIONS.find((option) => option === e.target.value);
                  if (value) setLanguage(value);
                }}
              >
                {LANGUAGE_OPTIONS.map((option) => (
                  <option key={option} value={option}>
                    {t(`settings.language.${option}`)}
                  </option>
                ))}
              </NativeSelect>
            </Field>

            <Field
              id={themeId}
              label={t('settings.theme.label')}
              description={t('settings.theme.description')}
            >
              <NativeSelect
                id={themeId}
                aria-describedby={`${themeId}-description`}
                value={theme}
                onChange={(e) => {
                  const value = THEMES.find(
                    (option): option is ThemePreference => option === e.target.value,
                  );
                  if (value) setTheme(value);
                }}
              >
                {THEMES.map((option) => (
                  <option key={option} value={option}>
                    {t(`settings.theme.${option}`)}
                  </option>
                ))}
              </NativeSelect>
            </Field>
          </section>
        )}
        {tab === 'terminal' && (
          <section aria-labelledby={`${fontId}-heading`} className="flex flex-col gap-5">
            <h2 id={`${fontId}-heading`} className="text-lg font-semibold">
              {t('settings.tabs.terminal')}
            </h2>
            <Field
              id={fontId}
              label={t('settings.terminalFont.label')}
              description={t('settings.terminalFont.description')}
            >
              <NativeSelect
                id={fontId}
                aria-describedby={`${fontId}-description`}
                value={fontSize}
                onChange={(e) => {
                  setFontSize(Number(e.target.value));
                }}
              >
                {FONT_SIZES.map((size) => (
                  <option key={size} value={size}>
                    {t('settings.terminalFont.size', { size })}
                  </option>
                ))}
              </NativeSelect>
            </Field>
          </section>
        )}
        {tab === 'rdp' && (
          <section aria-labelledby={`${rdpId}-heading`} className="flex flex-col gap-5">
            <h2 id={`${rdpId}-heading`} className="text-lg font-semibold">
              {t('settings.rdp.title')}
            </h2>
            <Field
              id={rdpId}
              label={t('settings.rdp.layout')}
              description={t('settings.rdp.layoutDescription')}
            >
              <NativeSelect
                id={rdpId}
                aria-describedby={`${rdpId}-description`}
                value={rdpLayout}
                onChange={(e) => {
                  setRdpLayout(Number(e.target.value));
                }}
              >
                <option value={AUTO_LAYOUT}>{t('settings.rdp.layoutAuto')}</option>
                {KEYBOARD_LAYOUTS.map((layout) => (
                  <option key={layout.id} value={layout.id}>
                    {t(`rdpLayouts.${layout.key}`)}
                  </option>
                ))}
              </NativeSelect>
            </Field>
            <div className="flex items-start gap-2">
              <input
                id={rdpClipboardId}
                type="checkbox"
                className="mt-1"
                aria-describedby={`${rdpClipboardId}-description`}
                checked={rdpClipboard}
                onChange={(e) => {
                  setRdpClipboard(e.target.checked);
                }}
              />
              <div className="flex flex-col gap-0.5">
                <label htmlFor={rdpClipboardId} className="text-sm font-medium">
                  {t('settings.rdp.clipboard')}
                </label>
                <p id={`${rdpClipboardId}-description`} className="text-xs text-muted-foreground">
                  {t('settings.rdp.clipboardDescription')}
                </p>
              </div>
            </div>
          </section>
        )}
        {tab === 'security' && (
          <section aria-labelledby={`${autoLockId}-heading`} className="flex flex-col gap-5">
            <h2 id={`${autoLockId}-heading`} className="text-lg font-semibold">
              {t('settings.security.title')}
            </h2>
            {securityError && <ErrorMessage code={securityError} />}
            <Field
              id={autoLockId}
              label={t('settings.security.autoLock')}
              description={t('settings.security.autoLockDescription')}
            >
              <NativeSelect
                id={autoLockId}
                aria-describedby={`${autoLockId}-description`}
                value={autoLock}
                onChange={(e) => void changeAutoLock(Number(e.target.value))}
              >
                {AUTO_LOCK_CHOICES.map((minutes) => (
                  <option key={minutes} value={minutes}>
                    {t('settings.security.minutes', { count: minutes })}
                  </option>
                ))}
              </NativeSelect>
            </Field>
            <SystemUnlockSection key={passwordVersion} />
            <ChangePasswordForm
              onChanged={() => {
                setPasswordVersion((v) => v + 1);
              }}
            />
            <div className="flex items-center gap-4 rounded-xl border bg-card p-4">
              <Lock aria-hidden="true" className="size-5 shrink-0 text-primary" />
              <div className="flex flex-1 flex-col gap-0.5">
                <p className="text-sm font-medium">{t('settings.security.lockNow')}</p>
                <p className="text-xs text-muted-foreground">
                  {t('settings.security.lockNowDescription', {
                    shortcut: formatShortcut('lock', t),
                  })}
                </p>
              </div>
              <Button onClick={() => void lockNow()}>{t('vault.lock')}</Button>
            </div>
          </section>
        )}
        {tab === 'backup' && <BackupSection />}
        {tab === 'shortcuts' && (
          <section aria-labelledby={`${shortcutsId}-heading`} className="flex flex-col gap-5">
            <h2 id={`${shortcutsId}-heading`} className="text-lg font-semibold">
              {t('shortcuts.title')}
            </h2>
            <p className="text-xs text-muted-foreground">{t('shortcuts.description')}</p>
            <table className="w-full text-sm">
              <tbody>
                {SHORTCUTS.map((shortcut) => (
                  <tr key={`${shortcut.action}-${shortcut.key}`} className="border-b last:border-0">
                    <td className="py-1.5">{t(`shortcuts.actions.${shortcut.action}`)}</td>
                    <td className="py-1.5 text-right">
                      {shortcutKeys(shortcut).map((part, index) => (
                        <span key={part}>
                          {index > 0 && '+'}
                          <kbd className="rounded border bg-muted px-1.5 py-0.5 font-mono text-xs">
                            {part === 'ctrl' || part === 'shift'
                              ? t(`shortcuts.keys.${part}`)
                              : part}
                          </kbd>
                        </span>
                      ))}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
            <p className="text-xs text-muted-foreground">{t('shortcuts.pasteAlternative')}</p>
          </section>
        )}
        {tab === 'about' && (
          <div className="flex flex-col gap-8">
            <section aria-labelledby={`${aboutId}-heading`} className="flex flex-col gap-2">
              <h2 id={`${aboutId}-heading`} className="text-lg font-semibold">
                {t('settings.about.title')}
              </h2>
              <p className="text-sm">
                {t('app.name')} · {t('settings.about.version')}{' '}
                <span data-testid="app-version" className="font-mono">
                  {version ?? t('settings.about.unavailable')}
                </span>
              </p>
            </section>
            <UpdateSection />
          </div>
        )}
      </Tabs>
    </div>
  );
}
