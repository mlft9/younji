import { Keyboard, LoaderCircle, RotateCcw, X } from 'lucide-react';
import { useEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';

import { Button } from '@/components/ui/button';
import { ErrorMessage } from '@/features/connect/ErrorMessage';
import { closeTab } from '@/features/terminal/TerminalSession';
import { systemLanguages } from '@/i18n/languages';
import { cn } from '@/lib/utils';
import { HOME_TAB_ID, type SessionTab, useSessions } from '@/stores/sessions';
import { useSettings } from '@/stores/settings';
import { useUi } from '@/stores/ui';

import { resolveLayout } from './keyboard';
import { RdpCertificateChangedAlert } from './RdpCertificateChangedAlert';
import { RdpCertificateDialog } from './RdpCertificateDialog';
import { RdpPasswordForm } from './RdpPasswordForm';
import { disposeRdpSession, rdpSession } from './RdpSession';

/** Erreur du cœur quand le coffre n'a aucun mot de passe pour l'hôte (NLA l'exige). */
const PASSWORD_REQUIRED = 'rdp.password_required';

/** Délai avant de demander une nouvelle taille de bureau (redimensionnement en cours). */
const RESIZE_DEBOUNCE_MS = 500;

/** Onglet de bureau distant intégré (RDP-03). Reste monté quand il est caché. */
export function RdpTabPanel({ tab, active }: { tab: SessionTab; active: boolean }) {
  const { t } = useTranslation();
  const viewport = useRef<HTMLDivElement>(null);
  const layout = useSettings((s) => s.rdpKeyboardLayout);
  const rdp = tab.rdp;
  const opening = tab.status === 'connecting';

  // Canvas de la session inséré dans la zone d'affichage, puis ouverture à la taille de celle-ci.
  useEffect(() => {
    const element = viewport.current;
    if (!element || !rdp) return;
    const session = rdpSession(tab.id);
    if (session.canvas.parentElement !== element) element.appendChild(session.canvas);
    if (opening && !session.started) {
      const rect = element.getBoundingClientRect();
      void session.open(
        rdp.hostId,
        rect.width,
        rect.height,
        resolveLayout(layout, systemLanguages()),
      );
    }
  }, [tab.id, rdp, opening, layout]);

  // Bureau ajusté à la zone d'affichage (anti-rebond).
  useEffect(() => {
    const element = viewport.current;
    if (!element || typeof ResizeObserver === 'undefined') return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const observer = new ResizeObserver(([entry]) => {
      if (!entry) return;
      clearTimeout(timer);
      timer = setTimeout(() => {
        const { width, height } = entry.contentRect;
        if (width > 0 && height > 0) rdpSession(tab.id).resize(width, height);
      }, RESIZE_DEBOUNCE_MS);
    });
    observer.observe(element);
    return () => {
      clearTimeout(timer);
      observer.disconnect();
    };
  }, [tab.id]);

  // Onglet affiché et session active : le clavier va au bureau distant.
  useEffect(() => {
    if (active && tab.status === 'connected') rdpSession(tab.id).canvas.focus();
  }, [active, tab.id, tab.status]);

  if (!rdp) return null;

  const reconnect = (password?: string) => {
    disposeRdpSession(tab.id);
    useSessions.getState().update(tab.id, {
      status: 'connecting',
      errorCode: null,
      rdp: { ...rdp, pendingCertificate: null, certificateChange: null, desktop: null },
    });
    if (password === undefined) return;
    // Ouverture lancée ici, avec le mot de passe saisi : l'effet d'ouverture voit une session
    // déjà démarrée et ne relance rien. Le mot de passe n'entre jamais dans le store.
    const element = viewport.current;
    const rect = element?.getBoundingClientRect();
    void rdpSession(tab.id).open(
      rdp.hostId,
      rect?.width ?? 0,
      rect?.height ?? 0,
      resolveLayout(layout, systemLanguages()),
      password,
    );
  };
  const needsPassword = tab.status === 'disconnected' && tab.errorCode === PASSWORD_REQUIRED;

  return (
    <section
      aria-label={tab.target?.label ?? t('rdp.title')}
      className={cn('flex min-h-0 flex-1 flex-col', !active && 'hidden')}
    >
      <div className="flex items-center gap-2 border-b px-3 py-1.5 text-sm">
        <span className="truncate font-medium">{tab.target?.label}</span>
        <span className="truncate font-mono text-xs text-muted-foreground">{tab.target?.host}</span>
        <div className="ml-auto flex items-center gap-1">
          <Button
            size="sm"
            variant="ghost"
            disabled={tab.status !== 'connected'}
            onClick={() => {
              rdpSession(tab.id).sendCtrlAltDel();
            }}
          >
            <Keyboard aria-hidden="true" />
            {t('rdp.ctrlAltDel')}
          </Button>
          <Button
            size="icon"
            variant="ghost"
            className="size-8"
            aria-label={t('session.closeTab')}
            title={t('session.closeTab')}
            onClick={() => {
              closeTab(tab.id);
            }}
          >
            <X aria-hidden="true" />
          </Button>
        </div>
      </div>
      <div className="relative flex min-h-0 flex-1 bg-black">
        <div
          ref={viewport}
          data-testid="rdp-viewport"
          className="flex min-h-0 flex-1 items-center justify-center overflow-hidden"
        />
        {(tab.status === 'connecting' || tab.status === 'authenticating') && (
          <div className="absolute inset-0 flex items-center justify-center gap-2 text-sm text-white">
            <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
            <span role="status">
              {t(tab.status === 'authenticating' ? 'rdp.authenticating' : 'rdp.connecting')}
            </span>
          </div>
        )}
        {needsPassword && (
          <div className="absolute inset-0 flex items-center justify-center bg-background p-6">
            <RdpPasswordForm
              username={tab.target?.username ?? ''}
              onSubmit={(password) => {
                reconnect(password);
              }}
              onCancel={() => {
                closeTab(tab.id);
              }}
            />
          </div>
        )}
        {tab.status === 'disconnected' && !needsPassword && (
          <div className="absolute inset-0 flex flex-col items-center justify-center gap-3 bg-background p-6">
            <div className="flex w-full max-w-md flex-col gap-3">
              {tab.errorCode ? (
                <ErrorMessage code={tab.errorCode} />
              ) : (
                <p className="text-sm text-muted-foreground">{t('rdp.closed')}</p>
              )}
              <div className="flex justify-end">
                <Button
                  onClick={() => {
                    reconnect();
                  }}
                >
                  <RotateCcw aria-hidden="true" />
                  {t('rdp.reconnect')}
                </Button>
              </div>
            </div>
          </div>
        )}
        {tab.status === 'blocked' && rdp.certificateChange && (
          <div className="absolute inset-0 flex items-center justify-center bg-background p-6">
            <RdpCertificateChangedAlert
              change={rdp.certificateChange}
              onClose={() => {
                closeTab(tab.id);
              }}
              onManage={() => {
                useUi.getState().setActiveSection('keys');
                useSessions.getState().activate(HOME_TAB_ID);
              }}
            />
          </div>
        )}
      </div>
      {tab.status === 'hostKey' && rdp.pendingCertificate && active && (
        <RdpCertificateDialog
          certificate={rdp.pendingCertificate}
          errorCode={tab.errorCode}
          onDecision={(accept) => {
            void rdpSession(tab.id).answerCertificate(accept);
          }}
        />
      )}
    </section>
  );
}
