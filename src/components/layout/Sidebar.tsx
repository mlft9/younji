import {
  FolderTree,
  KeyRound,
  type LucideIcon,
  Server,
  Settings,
  SquareCode,
  Terminal,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';

import { cn } from '@/lib/utils';
import { HOME_TAB_ID, useSessions } from '@/stores/sessions';
import { type Section, useUi } from '@/stores/ui';

const ITEMS: readonly { section: Section; icon: LucideIcon }[] = [
  { section: 'hosts', icon: Server },
  { section: 'local', icon: Terminal },
  { section: 'keys', icon: KeyRound },
  { section: 'snippets', icon: SquareCode },
  { section: 'sftp', icon: FolderTree },
];

function SidebarItem({
  section,
  icon: Icon,
  compact,
}: {
  section: Section;
  icon: LucideIcon;
  compact: boolean;
}) {
  const { t } = useTranslation();
  // Pendant une session, aucune section n'est « en cours » : seul l'onglet de session l'est.
  const active = useUi((s) => s.activeSection === section) && !compact;
  const activateTab = useSessions((s) => s.activate);
  const setActiveSection = useUi((s) => s.setActiveSection);
  const label = t(`nav.${section}`);

  return (
    <li>
      <button
        type="button"
        aria-current={active ? 'page' : undefined}
        // Barre repliée : le nom reste annoncé (aria-label) et affiché au survol (title).
        aria-label={compact ? label : undefined}
        title={compact ? label : undefined}
        onClick={() => {
          setActiveSection(section);
          // Les sections s'affichent dans l'onglet d'accueil.
          activateTab(HOME_TAB_ID);
        }}
        className={cn(
          'flex w-full items-center gap-3 rounded-lg py-2 text-sm outline-none transition-colors',
          compact ? 'justify-center px-0' : 'px-3',
          'hover:bg-sidebar-accent hover:text-sidebar-accent-foreground',
          'focus-visible:ring-[3px] focus-visible:ring-ring/50',
          active && 'bg-sidebar-accent font-semibold text-sidebar-accent-foreground',
        )}
      >
        <Icon aria-hidden="true" className={cn('size-4 shrink-0', active && 'text-primary')} />
        {!compact && <span>{label}</span>}
      </button>
    </li>
  );
}

/**
 * Barre latérale par sections, dans l'esprit de Termius (APP-01). Elle se replie en icônes
 * quand un onglet de session est affiché, pour laisser la place au terminal (étape 13bis, R2).
 * « Verrouiller » n'est plus ici : il est dans la pastille « Coffre » de la barre d'onglets.
 */
export function Sidebar() {
  const { t } = useTranslation();
  const compact = useSessions((s) => s.activeTabId !== HOME_TAB_ID);

  return (
    <aside
      data-compact={compact}
      className={cn(
        'flex shrink-0 flex-col border-r border-sidebar-border bg-sidebar text-sidebar-foreground transition-[width]',
        compact ? 'w-16' : 'w-56',
      )}
    >
      <div className={cn('py-4', compact ? 'px-2 text-center' : 'px-4')}>
        {compact ? (
          <p className="font-display text-base font-bold" title={t('app.name')}>
            <span aria-hidden="true">Y</span>
            <span className="sr-only">{t('app.name')}</span>
          </p>
        ) : (
          <>
            <p className="font-display text-base font-bold tracking-tight">{t('app.name')}</p>
            <p className="text-xs text-muted-foreground">{t('app.tagline')}</p>
          </>
        )}
      </div>
      <nav aria-label={t('nav.label')} className="flex flex-1 flex-col justify-between px-2 pb-3">
        <ul className="flex flex-col gap-1">
          {ITEMS.map((item) => (
            <SidebarItem key={item.section} {...item} compact={compact} />
          ))}
        </ul>
        <ul className="flex flex-col gap-1">
          <SidebarItem section="settings" icon={Settings} compact={compact} />
        </ul>
      </nav>
    </aside>
  );
}
