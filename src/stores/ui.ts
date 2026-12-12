import { create } from 'zustand';

/** Sections de la barre latérale (APP-01). */
export const SECTIONS = ['hosts', 'local', 'keys', 'snippets', 'sftp', 'settings'] as const;
export type Section = (typeof SECTIONS)[number];

/** Onglets des Paramètres (étape 13bis, R3). */
export const SETTINGS_TABS = [
  'general',
  'terminal',
  'rdp',
  'security',
  'backup',
  'shortcuts',
  'about',
] as const;
export type SettingsTab = (typeof SETTINGS_TABS)[number];

interface UiState {
  activeSection: Section;
  setActiveSection: (section: Section) => void;
  /** Dernier onglet ouvert des Paramètres, gardé pendant la session. */
  settingsTab: SettingsTab;
  setSettingsTab: (tab: SettingsTab) => void;
}

/** État de navigation de l'interface (non persisté). */
export const useUi = create<UiState>()((set) => ({
  activeSection: 'hosts',
  setActiveSection: (activeSection) => {
    set({ activeSection });
  },
  settingsTab: 'general',
  setSettingsTab: (settingsTab) => {
    set({ settingsTab });
  },
}));
