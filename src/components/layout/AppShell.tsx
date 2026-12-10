import { HostsView } from '@/features/hosts/HostsView';
import { KeysView } from '@/features/keys/KeysView';
import { LocalTerminalsView } from '@/features/local/LocalTerminalsView';
import { SettingsView } from '@/features/settings/SettingsView';
import { BroadcastBanner } from '@/features/broadcast/BroadcastBanner';
import { BroadcastDialog } from '@/features/broadcast/BroadcastDialog';
import { SnippetDialogs } from '@/features/snippets/SnippetDialogs';
import { SnippetsView } from '@/features/snippets/SnippetsView';
import { SftpSectionView } from '@/features/sftp/SftpSectionView';
import { RdpTabPanel } from '@/features/rdp/RdpTabPanel';
import { SftpTabPanel } from '@/features/sftp/SftpTabPanel';
import { useShortcuts } from '@/features/shortcuts/useShortcuts';
import { SessionPanel } from '@/features/terminal/SessionPanel';
import { cn } from '@/lib/utils';
import { HOME_TAB_ID, useSessions } from '@/stores/sessions';
import { useUi } from '@/stores/ui';

import { Sidebar } from './Sidebar';
import { TabBar } from './TabBar';

/** Mise en page principale : barre latérale + zone d'onglets (APP-01, SSH-03). */
export function AppShell() {
  const section = useUi((s) => s.activeSection);
  const allTabs = useSessions((s) => s.tabs);
  // Les panneaux secondaires sont affichés par l'onglet qui les contient (SSH-07).
  const tabs = allTabs.filter((t) => t.paneOf === null);
  const activeTabId = useSessions((s) => s.activeTabId);
  const homeActive = activeTabId === HOME_TAB_ID;
  useShortcuts();

  return (
    <div className="flex h-full">
      <Sidebar />
      <div className="flex min-w-0 flex-1 flex-col">
        <BroadcastBanner />
        <TabBar />
        <main
          id="panel-home"
          role="tabpanel"
          aria-labelledby="tab-home"
          hidden={!homeActive}
          className={cn('min-h-0 flex-1 overflow-auto', !homeActive && 'hidden')}
        >
          {section === 'settings' && <SettingsView />}
          {section === 'hosts' && <HostsView />}
          {section === 'local' && <LocalTerminalsView />}
          {section === 'keys' && <KeysView />}
          {section === 'sftp' && <SftpSectionView />}
          {section === 'snippets' && <SnippetsView />}
        </main>
        {/* Les sessions restent montées quand leur onglet est masqué : le terminal garde son tampon. */}
        {tabs.map((tab) =>
          tab.kind === 'sftp' ? (
            <SftpTabPanel key={tab.id} tab={tab} active={tab.id === activeTabId} />
          ) : tab.kind === 'rdp' ? (
            <RdpTabPanel key={tab.id} tab={tab} active={tab.id === activeTabId} />
          ) : (
            <SessionPanel key={tab.id} tab={tab} active={tab.id === activeTabId} />
          ),
        )}
      </div>
      <BroadcastDialog />
      <SnippetDialogs />
    </div>
  );
}
