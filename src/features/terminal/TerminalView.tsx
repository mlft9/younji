import '@xterm/xterm/css/xterm.css';

import { useCallback, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { resolveTheme, systemPrefersDark, watchSystemTheme } from '@/features/settings/theme';
import { formatShortcut } from '@/features/shortcuts/shortcuts';
import { useBroadcast } from '@/stores/broadcast';
import { useSessions } from '@/stores/sessions';
import { useSettings } from '@/stores/settings';

import type { PasteAnalysis } from './paste';
import { PasteConfirmDialog } from './PasteConfirmDialog';
import { TerminalContextMenu } from './TerminalContextMenu';
import { TerminalSearch } from './TerminalSearch';
import { terminalSession } from './TerminalSession';

/** Durée d'affichage de l'indication « collez avec le raccourci clavier ». */
const PASTE_HINT_MS = 5000;

interface TerminalViewProps {
  tabId: string;
  active: boolean;
  /** Vrai si la session est utilisable (le terminal peut prendre le focus). */
  interactive: boolean;
}

/** Terminal xterm.js d'un onglet (SSH-02, SSH-05). Reste monté quand l'onglet est masqué. */
export function TerminalView({ tabId, active, interactive }: TerminalViewProps) {
  const { t } = useTranslation();
  const containerRef = useRef<HTMLDivElement>(null);
  const searchOpen = useSessions((s) => s.tabs.find((t) => t.id === tabId)?.searchOpen ?? false);
  const update = useSessions((s) => s.update);
  const themePreference = useSettings((s) => s.theme);
  const [pasteRequest, setPasteRequest] = useState<PasteAnalysis | null>(null);
  // Cibles de la diffusion si ce terminal en fait partie : le collage leur sera envoyé.
  const targets = useBroadcast((s) => s.targets);
  const tabs = useSessions((s) => s.tabs);
  const broadcastTo =
    targets.length >= 2 && targets.includes(tabId)
      ? tabs.filter((tab) => targets.includes(tab.id))
      : [];
  const [menu, setMenu] = useState<{ x: number; y: number; canCopy: boolean } | null>(null);
  // Collage depuis le menu impossible (accès au presse-papiers refusé par la WebView).
  const [pasteBlocked, setPasteBlocked] = useState(false);

  useEffect(() => {
    const container = containerRef.current;
    if (!container) return undefined;
    const session = terminalSession(tabId);
    session.attach(container, { confirmPaste: setPasteRequest });
    return () => {
      session.detach();
    };
  }, [tabId]);

  // Thème du terminal aligné sur celui de l'application, y compris en mode « système ».
  useEffect(() => {
    const session = terminalSession(tabId);
    session.setTheme(resolveTheme(themePreference, systemPrefersDark()));
    if (themePreference !== 'system') return undefined;
    return watchSystemTheme((dark) => {
      session.setTheme(resolveTheme('system', dark));
    });
  }, [tabId, themePreference]);

  useEffect(() => {
    if (active && interactive && !searchOpen) terminalSession(tabId).focus();
  }, [active, interactive, searchOpen, tabId]);

  const closeSearch = useCallback(() => {
    terminalSession(tabId).clearSearch();
    update(tabId, { searchOpen: false });
    terminalSession(tabId).focus();
  }, [tabId, update]);

  const closeMenu = useCallback(() => {
    setMenu(null);
  }, []);

  // Le menu prend le focus pour la navigation au clavier : après une action ou Échap, il
  // revient au terminal pour pouvoir taper (Entrée) sans recliquer.
  const dismissMenu = useCallback(() => {
    setMenu(null);
    terminalSession(tabId).focus();
  }, [tabId]);

  useEffect(() => {
    if (!pasteBlocked) return undefined;
    const timer = window.setTimeout(() => {
      setPasteBlocked(false);
    }, PASTE_HINT_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [pasteBlocked]);

  async function pasteFromClipboard() {
    // Focus rendu avant la lecture : si le collage demande une confirmation, la fenêtre de
    // confirmation le prendra ensuite.
    terminalSession(tabId).focus();
    let text: string;
    try {
      text = await navigator.clipboard.readText();
    } catch {
      // Lecture refusée (autorisation « Bloquer » de WebView2, choix recommandé : sinon tout
      // script de l'interface pourrait lire le presse-papiers). Le raccourci clavier passe par
      // l'événement natif de collage et n'a pas besoin de cette autorisation.
      setPasteBlocked(true);
      return;
    }
    terminalSession(tabId).paste(text);
  }

  return (
    <div className="relative h-full w-full">
      <div
        ref={containerRef}
        className="h-full w-full px-2 pt-1"
        onContextMenu={(event) => {
          event.preventDefault();
          setMenu({
            x: event.clientX,
            y: event.clientY,
            canCopy: terminalSession(tabId).terminal.hasSelection(),
          });
        }}
      />
      {searchOpen && (
        <TerminalSearch
          findNext={(term) => terminalSession(tabId).findNext(term)}
          findPrevious={(term) => terminalSession(tabId).findPrevious(term)}
          onClose={closeSearch}
        />
      )}
      {menu && (
        <TerminalContextMenu
          {...menu}
          onCopy={() => {
            const session = terminalSession(tabId);
            session.focus();
            void session.copySelection().catch(() => undefined);
          }}
          onPaste={() => void pasteFromClipboard()}
          onSearch={() => {
            update(tabId, { searchOpen: true });
          }}
          onClose={closeMenu}
          onDismiss={dismissMenu}
        />
      )}
      {pasteBlocked && (
        <p
          role="status"
          className="absolute top-2 left-1/2 z-40 -translate-x-1/2 rounded-md border bg-popover px-3 py-2 text-sm text-popover-foreground shadow-md"
        >
          {t('terminal.pasteBlocked', { shortcut: formatShortcut('paste', t) })}
        </p>
      )}
      {pasteRequest && (
        <PasteConfirmDialog
          analysis={pasteRequest}
          broadcastTo={broadcastTo}
          onConfirm={() => {
            terminalSession(tabId).pasteConfirmed(pasteRequest);
            setPasteRequest(null);
          }}
          onCancel={() => {
            setPasteRequest(null);
            terminalSession(tabId).focus();
          }}
        />
      )}
    </div>
  );
}
