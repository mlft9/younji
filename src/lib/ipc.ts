// Seul point d'appel au backend Rust. Chaque commande a sa fonction typée ;
// les composants n'appellent jamais `invoke` directement (règle ESLint).
import { Channel, invoke } from '@tauri-apps/api/core';
import i18next from 'i18next';

import type {
  AgentKeyEntry,
  AppError,
  BackupImportResult,
  BackupMode,
  ConfigImportPreview,
  ImportSource,
  KnownHostsImportPreview,
  AppInfo,
  AppSettings,
  ConflictAction,
  ConnectRequest,
  DownloadTarget,
  EditId,
  EntryId,
  HostRequest,
  IdentityRequest,
  KeyEntry,
  KeyDeployRequest,
  KeyFileRef,
  KeyGenerateRequest,
  KeyImportRequest,
  KnownHostEntry,
  RdpCertificateEntry,
  RdpEvent,
  RdpInput,
  RdpLaunchResult,
  RdpSessionId,
  UpdateInfo,
  UpdateProgress,
  LocalProfile,
  JobId,
  LocalListing,
  LocalRootId,
  LocalRootRef,
  RemoteListing,
  SessionEvent,
  SessionId,
  SnippetRequest,
  TerminalId,
  SettingsResponse,
  SftpEvent,
  SftpId,
  UploadSource,
  VaultEvent,
  SystemUnlockStatus,
  VaultSnapshot,
  VaultStatus,
} from './types';

/** Code utilisé quand une erreur ne vient pas du backend sous la forme attendue. */
export const UNKNOWN_ERROR_CODE = 'unknown';

/** Vérifie qu'une valeur reçue est bien une `AppError` (le backend reste la seule source des codes). */
export function isAppError(value: unknown): value is AppError {
  return (
    typeof value === 'object' &&
    value !== null &&
    'code' in value &&
    typeof value.code === 'string' &&
    /^[a-z0-9_]+(\.[a-z0-9_]+)*$/.test(value.code)
  );
}

/**
 * Normalise toute erreur en `AppError`. Le message brut éventuel n'est jamais propagé
 * vers l'interface : il pourrait contenir des données non maîtrisées.
 */
export function toAppError(error: unknown): AppError {
  return isAppError(error) ? { code: error.code } : { code: UNKNOWN_ERROR_CODE };
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    // L'appelant reçoit une AppError normalisée (objet simple, volontairement pas une instance d'Error).
    // eslint-disable-next-line @typescript-eslint/only-throw-error
    throw toAppError(error);
  }
}

/** Nom et version de l'application. */
export function appInfo(): Promise<AppInfo> {
  return call<AppInfo>('app_info');
}

/** Destinataires des flux d'une session SSH. */
export interface SessionListeners {
  /** Changement d'état (clé d'hôte, connexion, fin). */
  onEvent: (event: SessionEvent) => void;
  /** Sortie du terminal, en octets bruts, à acquitter avec `sshAck` une fois affichée. */
  onOutput: (data: Uint8Array) => void;
}

/**
 * Ouvre une session SSH. Le secret éventuel de `request.auth` n'est transmis qu'ici, une seule
 * fois ; il ne revient jamais du cœur.
 */
export function sshConnect(
  request: ConnectRequest,
  listeners: SessionListeners,
): Promise<SessionId> {
  return call<SessionId>('ssh_connect', { request, ...sessionChannels(listeners) });
}

/** Ouvre une session vers un hôte du carnet, avec son identité enregistrée (aucun secret ici). */
export function sshConnectHost(
  request: { hostId: EntryId; cols: number; rows: number },
  listeners: SessionListeners,
): Promise<SessionId> {
  return call<SessionId>('ssh_connect_host', { request, ...sessionChannels(listeners) });
}

function sessionChannels(listeners: SessionListeners) {
  const onEvent = new Channel<SessionEvent>(listeners.onEvent);
  const onOutput = new Channel<ArrayBuffer>((buffer) => {
    listeners.onOutput(new Uint8Array(buffer));
  });
  return { onEvent, onOutput };
}

/** Envoie une saisie. `binary` : chaque caractère représente un octet brut (0–255). */
export function sshWrite(sessionId: SessionId, data: string, binary = false): Promise<void> {
  return call<undefined>('ssh_write', { sessionId, data, binary });
}

/** Répercute la taille du terminal sur le serveur. */
export function sshResize(sessionId: SessionId, cols: number, rows: number): Promise<void> {
  return call<undefined>('ssh_resize', { sessionId, cols, rows });
}

/** Acquitte des octets de sortie affichés (contrôle de flux). */
export function sshAck(sessionId: SessionId, bytes: number): Promise<void> {
  return call<undefined>('ssh_ack', { sessionId, bytes });
}

/**
 * Répond aux questions du serveur (keyboard-interactive), ou annule (`null`). Les réponses
 * (codes TOTP…) ne sont transmises qu'ici, une fois ; elles ne reviennent jamais du cœur.
 */
export function sshAuthAnswer(
  sessionId: SessionId,
  round: number,
  answers: string[] | null,
): Promise<void> {
  return call<undefined>('ssh_auth_answer', { sessionId, round, answers });
}

/**
 * Accepte ou refuse une clé d'hôte inconnue. Pour un hôte du carnet avec secrets enregistrés,
 * un accord ouvre une confirmation native affichée par le cœur (ADR-061), qui seule décide.
 * La langue ne sert qu'à choisir le texte de cette confirmation.
 */
export function sshHostKeyDecision(sessionId: SessionId, accept: boolean): Promise<void> {
  return call<undefined>('ssh_host_key_decision', {
    sessionId,
    accept,
    language: i18next.resolvedLanguage ?? i18next.language,
  });
}

/** Ferme une session. */
export function sshClose(sessionId: SessionId): Promise<void> {
  return call<undefined>('ssh_close', { sessionId });
}

/** Ouvre la boîte de dialogue du système pour choisir une clé privée (`null` si annulé). */
export function sshPickKeyFile(): Promise<KeyFileRef | null> {
  return call<KeyFileRef | null>('ssh_pick_key_file');
}

/**
 * Demande l'ouverture d'un lien http(s) dans le navigateur du système. Le cœur revalide
 * l'adresse et affiche lui-même une confirmation native (ADR-051) : `false` si l'utilisateur
 * a refusé. La langue ne sert qu'à choisir le texte de cette confirmation.
 */
export function openExternalUrl(url: string): Promise<boolean> {
  return call<boolean>('open_external_url', {
    url,
    language: i18next.resolvedLanguage ?? i18next.language,
  });
}

// ------------------------------------------------------------------ terminal local

/** Détecte les shells installés ; seuls ces profils pourront être ouverts. */
export function termProfiles(): Promise<LocalProfile[]> {
  return call<LocalProfile[]>('term_profiles');
}

/**
 * Ouvre un terminal local avec un profil détecté (désigné par son identifiant : le programme
 * reste dans le cœur). Utilisable dès le retour ; la fin arrive par `onEvent` (`disconnected`).
 */
export function termOpen(
  request: { profileId: string; cols: number; rows: number },
  listeners: SessionListeners,
): Promise<TerminalId> {
  return call<TerminalId>('term_open', { ...request, ...sessionChannels(listeners) });
}

/** Envoie une saisie au terminal local (même convention que `sshWrite`). */
export function termWrite(terminalId: TerminalId, data: string, binary = false): Promise<void> {
  return call<undefined>('term_write', { terminalId, data, binary });
}

/** Répercute la taille du terminal local. */
export function termResize(terminalId: TerminalId, cols: number, rows: number): Promise<void> {
  return call<undefined>('term_resize', { terminalId, cols, rows });
}

/** Acquitte des octets affichés du terminal local. */
export function termAck(terminalId: TerminalId, bytes: number): Promise<void> {
  return call<undefined>('term_ack', { terminalId, bytes });
}

/** Ferme un terminal local (le processus est arrêté). */
export function termClose(terminalId: TerminalId): Promise<void> {
  return call<undefined>('term_close', { terminalId });
}

// ------------------------------------------------------------------ RDP

/**
 * Ouvre un hôte RDP du carnet dans le client du système (mstsc, xfreerdp). Le cœur lit l'hôte
 * et son identité dans le coffre : aucun secret ne passe par l'interface. Vers un serveur
 * jamais vérifié, l'envoi du mot de passe enregistré est d'abord confirmé par une fenêtre
 * native du cœur (ADR-061) ; la langue ne sert qu'à choisir son texte.
 */
export function rdpLaunch(hostId: EntryId): Promise<RdpLaunchResult> {
  return call<RdpLaunchResult>('rdp_launch', {
    hostId,
    language: i18next.resolvedLanguage ?? i18next.language,
  });
}

/** Rappels d'une session RDP intégrée. */
export interface RdpListeners {
  onEvent: (event: RdpEvent) => void;
  /** Région d'image : en-tête `x, y, largeur, hauteur` (u16 LE), puis pixels RGBA. */
  onFrame: (data: ArrayBuffer) => void;
}

/**
 * Ouvre un hôte RDP du carnet dans un onglet (moteur intégré). Le cœur lit l'hôte et son mot
 * de passe dans le coffre : l'interface ne désigne que l'hôte. `password` n'est envoyé que si
 * le coffre n'en a aucun (saisi dans l'onglet, pour cette seule ouverture, jamais enregistré).
 */
export function rdpNativeOpen(
  request: {
    hostId: EntryId;
    width: number;
    height: number;
    keyboardLayout: number;
    password?: string;
  },
  listeners: RdpListeners,
): Promise<RdpSessionId> {
  return call<RdpSessionId>('rdp_native_open', {
    ...request,
    password: request.password ?? null,
    onEvent: new Channel<RdpEvent>(listeners.onEvent),
    onFrame: new Channel<ArrayBuffer>(listeners.onFrame),
  });
}

/**
 * Décision sur un certificat inconnu. Si le mot de passe vient du coffre, un accord ouvre une
 * confirmation native affichée par le cœur (ADR-061), qui seule décide. La langue ne sert qu'à
 * choisir le texte de cette confirmation.
 */
export function rdpNativeCertificateDecision(
  sessionId: RdpSessionId,
  accept: boolean,
): Promise<void> {
  return call<undefined>('rdp_native_certificate_decision', {
    sessionId,
    accept,
    language: i18next.resolvedLanguage ?? i18next.language,
  });
}

/** Événements clavier / souris (au plus 128 par appel). */
export function rdpNativeInput(sessionId: RdpSessionId, events: RdpInput[]): Promise<void> {
  return call<undefined>('rdp_native_input', { sessionId, events });
}

/** Nouvelle taille du bureau distant. */
export function rdpNativeResize(
  sessionId: RdpSessionId,
  width: number,
  height: number,
): Promise<void> {
  return call<undefined>('rdp_native_resize', { sessionId, width, height });
}

/** Acquitte des octets d'image dessinés (contrôle de flux du rendu RDP). */
export function rdpNativeFrameAck(sessionId: RdpSessionId, bytes: number): Promise<void> {
  return call<undefined>('rdp_native_frame_ack', { sessionId, bytes });
}

/** Propose au serveur le presse-papiers local (lu par le cœur, jamais par l'interface). */
export function rdpNativeClipboardSync(sessionId: RdpSessionId): Promise<void> {
  return call<undefined>('rdp_native_clipboard_sync', { sessionId });
}

/** Ferme une session RDP intégrée. */
export function rdpNativeClose(sessionId: RdpSessionId): Promise<void> {
  return call<undefined>('rdp_native_close', { sessionId });
}

/** Certificats RDP acceptés. */
export function rdpCertificateList(): Promise<RdpCertificateEntry[]> {
  return call<RdpCertificateEntry[]>('rdp_certificate_list');
}

/** Supprime un certificat accepté (la prochaine connexion redemandera une décision). */
export function rdpCertificateDelete(certificate: RdpCertificateEntry): Promise<void> {
  return call<undefined>('rdp_certificate_delete', { certificate });
}

/** Vérifie si une nouvelle version est publiée (appel réseau, uniquement sur demande). */
export function appUpdateCheck(): Promise<UpdateInfo | null> {
  return call<UpdateInfo | null>('app_update_check');
}

/** Télécharge, vérifie la signature, installe la mise à jour, puis redémarre. */
export function appUpdateInstall(onProgress: (progress: UpdateProgress) => void): Promise<void> {
  return call<undefined>('app_update_install', {
    onProgress: new Channel<UpdateProgress>(onProgress),
  });
}

// ------------------------------------------------------------------ import et sauvegarde

/** Aperçu de l'import de `~/.ssh/config` (`null` : choix du fichier annulé). */
export function importSshConfigPreview(source: ImportSource): Promise<ConfigImportPreview | null> {
  return call<ConfigImportPreview | null>('import_ssh_config_preview', { source });
}

/** Ajoute au carnet les hôtes choisis de l'aperçu. Renvoie le nombre d'hôtes ajoutés. */
export function importSshConfigApply(previewId: number, indices: number[]): Promise<number> {
  return call<number>('import_ssh_config_apply', { previewId, indices });
}

/** Aperçu de l'import de `known_hosts` (`null` : choix du fichier annulé). */
export function importKnownHostsPreview(
  source: ImportSource,
): Promise<KnownHostsImportPreview | null> {
  return call<KnownHostsImportPreview | null>('import_known_hosts_preview', { source });
}

/** Enregistre les clés d'hôte de l'aperçu. */
export function importKnownHostsApply(previewId: number): Promise<void> {
  return call<undefined>('import_known_hosts_apply', { previewId });
}

/**
 * Exporte une sauvegarde chiffrée (fichier choisi dans la boîte de dialogue du cœur). La phrase
 * de passe n'est transmise qu'ici. Renvoie `false` si le choix du fichier est annulé.
 */
export function backupExport(passphrase: string): Promise<boolean> {
  return call<boolean>('backup_export', { passphrase });
}

/** Importe une sauvegarde chiffrée (`null` : choix du fichier annulé). */
export function backupImport(
  passphrase: string,
  mode: BackupMode,
): Promise<BackupImportResult | null> {
  return call<BackupImportResult | null>('backup_import', { passphrase, mode });
}

// ------------------------------------------------------------------ coffre

/** État du coffre : absent, verrouillé ou déverrouillé. */
export function vaultStatus(): Promise<VaultStatus> {
  return call<VaultStatus>('vault_status');
}

/** Crée le coffre (mot de passe transmis une seule fois, politique vérifiée par le cœur). */
export function vaultCreate(password: string): Promise<void> {
  return call<undefined>('vault_create', { password });
}

/** Déverrouille le coffre. */
export function vaultUnlock(password: string): Promise<void> {
  return call<undefined>('vault_unlock', { password });
}

/** État du déverrouillage par le système (Windows Hello, trousseau). */
export function vaultSystemUnlockStatus(): Promise<SystemUnlockStatus> {
  return call<SystemUnlockStatus>('vault_system_unlock_status');
}

/** Attente restante (ms) avant la prochaine tentative de déverrouillage, pour le compte à rebours. */
export function vaultUnlockWait(): Promise<number> {
  return call<number>('vault_unlock_wait');
}

/** Déverrouille le coffre par le système (geste demandé par le système, jamais automatique). */
export function vaultUnlockSystem(): Promise<void> {
  return call<undefined>('vault_unlock_system');
}

/** Active le déverrouillage par le système (mot de passe maître exigé, transmis une fois). */
export function vaultSystemUnlockEnable(password: string): Promise<void> {
  return call<undefined>('vault_system_unlock_enable', { password });
}

/** Désactive le déverrouillage par le système (DEK protégée et secret du système effacés). */
export function vaultSystemUnlockDisable(): Promise<void> {
  return call<undefined>('vault_system_unlock_disable');
}

/** Verrouille le coffre ; le cœur ferme aussi toutes les sessions. */
export function vaultLock(): Promise<void> {
  return call<undefined>('vault_lock');
}

/** Change le mot de passe maître. */
export function vaultChangePassword(current: string, next: string): Promise<void> {
  return call<undefined>('vault_change_password', { current, new: next });
}

/** Signale une activité de l'utilisateur au minuteur de verrouillage du cœur. */
export function vaultTouch(): Promise<void> {
  return call<undefined>('vault_touch');
}

/** S'abonne aux événements du coffre (verrouillage automatique). */
export async function vaultWatch(onEvent: (event: VaultEvent) => void): Promise<void> {
  // `async` : hors de Tauri, la création du Channel échoue en rejet plutôt qu'en exception.
  await call<undefined>('vault_watch', { onEvent: new Channel<VaultEvent>(onEvent) });
}

/** Change le délai de verrouillage automatique. */
export function vaultSetAutoLock(minutes: number): Promise<void> {
  return call<undefined>('vault_set_auto_lock', { minutes });
}

/** Contenu affichable du coffre (sans secret). */
export function vaultSnapshot(): Promise<VaultSnapshot> {
  return call<VaultSnapshot>('vault_snapshot');
}

// ------------------------------------------------------------------ carnet et clés

/** Crée ou modifie un hôte. */
export function hostSave(request: HostRequest): Promise<EntryId> {
  return call<EntryId>('host_save', { request });
}

/** Supprime un hôte. */
export function hostDelete(id: EntryId): Promise<void> {
  return call<undefined>('host_delete', { id });
}

/** Crée ou renomme un groupe. */
export function groupSave(request: { id: EntryId | null; name: string }): Promise<EntryId> {
  return call<EntryId>('group_save', { request });
}

/** Supprime un groupe (ses hôtes passent « sans groupe »). */
export function groupDelete(id: EntryId): Promise<void> {
  return call<undefined>('group_delete', { id });
}

/** Crée ou modifie un snippet (SNP-01). */
export function snippetSave(request: SnippetRequest): Promise<EntryId> {
  return call<EntryId>('snippet_save', { request });
}

/** Supprime un snippet. */
export function snippetDelete(id: EntryId): Promise<void> {
  return call<undefined>('snippet_delete', { id });
}

/** Crée ou modifie une identité (le mot de passe éventuel n'est transmis qu'ici). */
export function identitySave(request: IdentityRequest): Promise<EntryId> {
  return call<EntryId>('identity_save', { request });
}

/** Clés de sécurité FIDO2 (`sk-*`) de l'agent OpenSSH ; les autres clés ne sont jamais listées. */
export function sshAgentSkKeys(): Promise<AgentKeyEntry[]> {
  return call<AgentKeyEntry[]>('ssh_agent_sk_keys');
}

/** Supprime une identité. */
export function identityDelete(id: EntryId): Promise<void> {
  return call<undefined>('identity_delete', { id });
}

/** Importe dans le coffre une clé choisie par `sshPickKeyFile`. */
export function keyImport(request: KeyImportRequest): Promise<KeyEntry> {
  return call<KeyEntry>('key_import', { request });
}

/** Génère une clé dans le coffre ; seule la partie publique revient. */
export function keyGenerate(request: KeyGenerateRequest): Promise<KeyEntry> {
  return call<KeyEntry>('key_generate', { request });
}

/** Exporte la clé publique dans un fichier choisi par le système (`false` si annulé). */
export function keyExportPublic(id: EntryId): Promise<boolean> {
  return call<boolean>('key_export_public', { id });
}

/**
 * Déploie une clé du coffre sur un hôte du carnet. Le déroulé (clé d'hôte, questions du
 * serveur, issue) arrive par `onEvent` ; la session se pilote comme une session SSH
 * (`sshHostKeyDecision`, `sshAuthAnswer`, `sshClose`).
 */
export async function keyDeploy(
  request: KeyDeployRequest,
  onEvent: (event: SessionEvent) => void,
): Promise<SessionId> {
  return call<SessionId>('key_deploy', { request, onEvent: new Channel<SessionEvent>(onEvent) });
}

/** Renomme une clé. */
export function keyRename(id: EntryId, name: string): Promise<void> {
  return call<undefined>('key_rename', { id, name });
}

/** Supprime une clé. */
export function keyDelete(id: EntryId): Promise<void> {
  return call<undefined>('key_delete', { id });
}

/** Clés d'hôte connues (HKY-04). */
export function knownHostList(): Promise<KnownHostEntry[]> {
  return call<KnownHostEntry[]>('known_host_list');
}

/** Supprime une clé d'hôte connue ; renvoie le nombre de lignes retirées. */
export function knownHostDelete(entry: KnownHostEntry): Promise<number> {
  return call<number>('known_host_delete', { entry });
}

// ------------------------------------------------------------------ paramètres

/** Paramètres d'apparence enregistrés. */
export function settingsGet(): Promise<SettingsResponse> {
  return call<SettingsResponse>('settings_get');
}

/** Enregistre les paramètres d'apparence. */
export function settingsSet(settings: AppSettings): Promise<void> {
  return call<undefined>('settings_set', { settings });
}

// ---------------------------------------------------------------------- SFTP (étape 4)

/**
 * Ouvre un client SFTP sur la connexion d'une session de terminal (sans nouvelle
 * authentification). Les transferts et éditions de ce client émettent sur `onEvent`.
 */
export async function sftpOpen(
  sessionId: SessionId,
  onEvent: (event: SftpEvent) => void,
): Promise<SftpId> {
  return call<SftpId>('sftp_open', { sessionId, onEvent: new Channel<SftpEvent>(onEvent) });
}

export function sftpClose(sftpId: SftpId): Promise<void> {
  return call<undefined>('sftp_close', { sftpId });
}

/** Dossier personnel de l'utilisateur distant. */
export function sftpHome(sftpId: SftpId): Promise<string> {
  return call<string>('sftp_home', { sftpId });
}

export function sftpList(sftpId: SftpId, path: string): Promise<RemoteListing> {
  return call<RemoteListing>('sftp_list', { sftpId, path });
}

export function sftpMkdir(sftpId: SftpId, path: string): Promise<void> {
  return call<undefined>('sftp_mkdir', { sftpId, path });
}

/** Renomme sans jamais écraser (la destination ne doit pas exister). */
export function sftpRename(sftpId: SftpId, from: string, to: string): Promise<void> {
  return call<undefined>('sftp_rename', { sftpId, from, to });
}

/** Supprime un élément (récursif pour un dossier, sans suivre les liens). */
export function sftpRemove(sftpId: SftpId, path: string): Promise<void> {
  return call<undefined>('sftp_remove', { sftpId, path });
}

export function sftpChmod(sftpId: SftpId, path: string, mode: number): Promise<void> {
  return call<undefined>('sftp_chmod', { sftpId, path, mode });
}

/**
 * Ajoute un téléchargement à la file ; `null` si la boîte de dialogue a été annulée. Les
 * conflits sont toujours posés à l'utilisateur (aucun écrasement décidé d'avance).
 */
export function sftpDownload(
  sftpId: SftpId,
  paths: string[],
  target: DownloadTarget,
): Promise<JobId | null> {
  return call<JobId | null>('sftp_download', { sftpId, paths, target });
}

/** Ajoute un envoi à la file ; `null` si la boîte de dialogue a été annulée. */
export function sftpUpload(
  sftpId: SftpId,
  source: UploadSource,
  remoteDir: string,
): Promise<JobId | null> {
  return call<JobId | null>('sftp_upload', { sftpId, source, remoteDir });
}

export function sftpTransferCancel(sftpId: SftpId, job: JobId): Promise<void> {
  return call<undefined>('sftp_transfer_cancel', { sftpId, job });
}

export function sftpConflictDecision(
  sftpId: SftpId,
  job: JobId,
  action: ConflictAction,
  applyToAll: boolean,
): Promise<void> {
  return call<undefined>('sftp_conflict_decision', { sftpId, job, action, applyToAll });
}

/** Ouvre le fichier dans l'éditeur de texte local ; chaque enregistrement est renvoyé. */
export async function sftpEdit(
  sftpId: SftpId,
  path: string,
  onEvent: (event: SftpEvent) => void,
): Promise<EditId> {
  return call<EditId>('sftp_edit', { sftpId, path, onEvent: new Channel<SftpEvent>(onEvent) });
}

export function sftpEditClose(editId: EditId): Promise<void> {
  return call<undefined>('sftp_edit_close', { editId });
}

/** Renvoie la copie locale malgré un conflit (écrase le fichier distant). */
export function sftpEditForce(editId: EditId): Promise<void> {
  return call<undefined>('sftp_edit_force', { editId });
}

/** Choisit un dossier local dans la boîte de dialogue du cœur ; `null` si annulé. */
export function localPickRoot(): Promise<LocalRootRef | null> {
  return call<LocalRootRef | null>('local_pick_root');
}

/** Liste un dossier (chemin relatif, `/` comme séparateur) d'un dossier local choisi. */
export function localList(rootId: LocalRootId, path: string): Promise<LocalListing> {
  return call<LocalListing>('local_list', { rootId, path });
}
