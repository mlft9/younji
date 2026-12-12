// Types partagés avec le backend. Ils reflètent les structures Rust de src-tauri
// (serde en camelCase) : toute modification doit être faite des deux côtés.

/** Erreur renvoyée par une commande : uniquement un code stable, traduit par `errors.<code>`. */
export interface AppError {
  code: string;
}

/** Réponse de la commande `app_info` (src-tauri/src/commands/app.rs). */
export interface AppInfo {
  name: string;
  version: string;
  /** Commit compilé (7 caractères), pour savoir quelle compilation est testée. */
  commit: string;
}

/** Identifiant opaque d'une session SSH, attribué par le cœur. */
export type SessionId = number;

/** Fichier de clé choisi dans la boîte de dialogue du système (le chemin reste dans le cœur). */
export interface KeyFileRef {
  id: number;
  name: string;
}

/** Moyen d'authentification envoyé une seule fois à `ssh_connect`. */
export type AuthRequest =
  | { kind: 'password'; password: string }
  | { kind: 'key'; keyFileId: number; passphrase: string | null }
  /** Aucun secret d'avance : les questions du serveur (2FA) sont posées au fil de l'eau. */
  | { kind: 'interactive' };

/** Demande de connexion (src-tauri/src/commands/ssh.rs, `ConnectRequest`). */
export interface ConnectRequest {
  host: string;
  port: number;
  username: string;
  auth: AuthRequest;
  cols: number;
  rows: number;
}

/** Description d'une clé d'hôte : algorithme et empreinte `SHA256:…`. */
export interface HostKeyInfo {
  algorithm: string;
  fingerprint: string;
}

/** Question posée par le serveur (keyboard-interactive), texte déjà nettoyé par le cœur. */
export interface PromptField {
  text: string;
  /** `true` : la réponse peut s'afficher pendant la saisie (choix du serveur). */
  echo: boolean;
}

/** Demande du serveur : un tour de questions (code TOTP, mot de passe PAM…). */
export interface AuthPromptInfo {
  /** Numéro de la demande, renvoyé avec les réponses (une réponse ne vaut que pour ce tour). */
  round: number;
  name: string;
  instructions: string;
  prompts: PromptField[];
}

/**
 * Paramètres de sécurité d'une session SSH (`SessionSecurityDto`, étape 13bis R5) : données
 * publiques négociées en clair pendant la poignée de main (aucun secret).
 */
export interface SessionSecurity {
  hostKey: HostKeyInfo | null;
  kex: string;
  cipher: string;
}

/** Événement d'état d'une session (`SessionEventDto`). */
export type SessionEvent =
  | { type: 'hostKeyUnknown'; key: HostKeyInfo }
  | {
      type: 'hostKeyChanged';
      key: HostKeyInfo;
      known: HostKeyInfo[];
      hostPattern: string;
    }
  | { type: 'authenticating' }
  | { type: 'securityKeyTouch' }
  | ({ type: 'authPrompt' } & AuthPromptInfo)
  | { type: 'keyDeployed'; added: boolean }
  | { type: 'connected'; security?: SessionSecurity }
  | { type: 'disconnected'; code: string };

// ------------------------------------------------------------------ terminal local (étape 7)

/** Famille d'un shell local détecté par le cœur. */
export type LocalProfileKind = 'powershell' | 'pwsh' | 'cmd' | 'wsl' | 'shell';

/** Shell local détecté par le cœur (`term_profiles`), désigné par son identifiant. */
export interface LocalProfile {
  id: string;
  name: string;
  kind: LocalProfileKind;
  isDefault: boolean;
}

/** Identifiant opaque d'un terminal local, attribué par le cœur. */
export type TerminalId = number;

// ------------------------------------------------------------------ import et sauvegarde (étape 9)

/** Fichier à importer : emplacement d'OpenSSH (`~/.ssh/…`) ou boîte de dialogue du cœur. */
export type ImportSource = 'default' | 'pick';

/** Entrée ignorée, avec le code de sa raison (`import.skip.<code>`). */
export interface ImportSkipped {
  entry: string;
  reason: string;
}

/** Hôte proposé par l'import de `~/.ssh/config` (valeurs déjà validées par le cœur). */
export interface ConfigImportHost {
  index: number;
  alias: string;
  address: string;
  port: number;
  username: string;
  /** Codes `import.warning.<code>`. */
  warnings: string[];
  identityFiles: string[];
  alreadyInVault: boolean;
}

/** Aperçu de l'import de `~/.ssh/config`, gardé par le cœur sous `previewId`. */
export interface ConfigImportPreview {
  previewId: number;
  hosts: ConfigImportHost[];
  skipped: ImportSkipped[];
}

/** Aperçu de l'import de `known_hosts`. */
export interface KnownHostsImportPreview {
  previewId: number;
  addedCount: number;
  added: { hosts: string; algorithm: string }[];
  duplicates: number;
  skippedCount: number;
  skipped: { line: number; hosts: string; reason: string }[];
}

/** Mode d'import d'une sauvegarde chiffrée. */
export type BackupMode = 'merge' | 'replace';

/** Bilan d'un import de sauvegarde. */
export interface BackupImportResult {
  hosts: number;
  groups: number;
  identities: number;
  keys: number;
  snippets: number;
  knownHosts: number;
  skipped: number;
}

// ------------------------------------------------------------------ coffre (étape 2)

/** État du coffre (`vault_status`). */
export type VaultStatus = 'missing' | 'locked' | 'unlocked';

/** Mécanisme de déverrouillage par le système (VLT-05). */
export type SystemUnlockMethod = 'windowsHello' | 'secretService';

/** État du déverrouillage par le système (aucune donnée sensible). */
export interface SystemUnlockStatus {
  /** Mécanisme de la plateforme, ou `null` s'il n'y en a pas. */
  method: SystemUnlockMethod | null;
  /** Option activée pour ce coffre. */
  enabled: boolean;
}

/** Cause d'un verrouillage. */
export type LockReason = 'manual' | 'idle' | 'reload' | 'update';

/** Événement du coffre reçu par le `Channel` de `vault_watch`. */
export interface VaultEvent {
  type: 'locked';
  reason: LockReason;
}

/** Identifiant opaque d'une entrée du coffre (UUID). */
export type EntryId = string;

/** Résolution d'une session RDP. */
export type RdpResolution =
  { mode: 'fullscreen' } | { mode: 'fixed'; width: number; height: number };

/** Protocole d'un hôte (étape 8) : SSH, ou RDP ouvert dans le client du système. */
export type HostProtocol =
  { kind: 'ssh' } | { kind: 'rdp'; domain: string; resolution: RdpResolution };

/** Hôte du carnet (aucun secret). */
export interface HostEntry {
  id: EntryId;
  name: string;
  address: string;
  port: number;
  username: string;
  identityId: EntryId | null;
  groupId: EntryId | null;
  tags: string[];
  notes: string;
  protocol: HostProtocol;
  /** Clé du coffre propre à l'hôte (exclusive avec `identityId`). */
  keyId: EntryId | null;
  /** Un mot de passe propre à l'hôte est enregistré ; sa valeur ne quitte jamais le cœur. */
  hasPassword: boolean;
}

/** Résultat de l'ouverture d'un hôte RDP. */
export interface RdpLaunchResult {
  /** Windows : un identifiant déjà enregistré par l'utilisateur pour ce serveur a été utilisé. */
  existingCredential: boolean;
}

/** Groupe d'hôtes. */
export interface GroupEntry {
  id: EntryId;
  name: string;
}

/** Identité : le mot de passe ne quitte jamais le cœur, seule sa présence est connue. */
export interface IdentityEntry {
  id: EntryId;
  name: string;
  username: string;
  hasPassword: boolean;
  keyId: EntryId | null;
  /** Clé de sécurité FIDO2 (clé publique `sk-*`, non secrète), utilisée via l'agent OpenSSH. */
  agentKey: string | null;
  /** Empreinte `SHA256:…` de la clé FIDO2. */
  agentKeyFingerprint: string | null;
}

/** Clé de sécurité FIDO2 détenue par l'agent OpenSSH (données publiques). */
export interface AgentKeyEntry {
  algorithm: string;
  fingerprint: string;
  publicKey: string;
  comment: string;
}

/** Clé importée : partie publique uniquement. */
export interface KeyEntry {
  id: EntryId;
  name: string;
  algorithm: string;
  fingerprint: string;
  publicKey: string;
}

/** Contenu affichable du coffre (`vault_snapshot`). */
export interface VaultSnapshot {
  hosts: HostEntry[];
  groups: GroupEntry[];
  identities: IdentityEntry[];
  keys: KeyEntry[];
  snippets: SnippetEntry[];
  autoLockMinutes: number;
}

/** Snippet du coffre (SNP-01). Ce n'est pas un secret : il est affiché et envoyé au terminal. */
export interface SnippetEntry {
  id: EntryId;
  name: string;
  content: string;
  description: string;
  /** Variables `{{nom}}`, dans l'ordre d'apparition (calculées par le cœur). */
  variables: string[];
}

/** Création (`id` nul) ou modification d'un snippet. */
export interface SnippetRequest {
  id: EntryId | null;
  name: string;
  content: string;
  description: string;
}

/** Création (`id` nul) ou modification d'un hôte. */
export type HostRequest = Omit<HostEntry, 'id' | 'hasPassword'> & {
  id: EntryId | null;
  /** Mot de passe propre à l'hôte (exclusif avec `identityId`). */
  password: PasswordRequest;
};

/** Changement d'un mot de passe enregistré (identité ou hôte). */
export type PasswordRequest =
  { action: 'keep' } | { action: 'clear' } | { action: 'set'; value: string };

/** Création (`id` nul) ou modification d'une identité. */
export interface IdentityRequest {
  id: EntryId | null;
  name: string;
  username: string;
  password: PasswordRequest;
  keyId: EntryId | null;
  /** Clé de sécurité FIDO2 choisie dans l'agent (exclusive avec `keyId`). */
  agentKey: string | null;
}

/** Import d'une clé choisie par `ssh_pick_key_file`. */
export interface KeyImportRequest {
  keyFileId: number;
  name: string;
  passphrase: string | null;
}

/** Type de clé à générer (KEY-01). */
export type KeyKind = 'ed25519' | 'ecdsaP256' | 'ecdsaP384' | 'ecdsaP521' | 'rsa4096';

/** Génération d'une clé dans le coffre. */
export interface KeyGenerateRequest {
  name: string;
  kind: KeyKind;
}

/** Déploiement d'une clé du coffre sur un hôte du carnet (KEY-03). */
export interface KeyDeployRequest {
  hostId: EntryId;
  keyId: EntryId;
  /** Uniquement si l'hôte n'a pas d'identité ; sinon `null`. */
  password: string | null;
}

/** Clé d'hôte connue (HKY-04). */
export interface KnownHostEntry {
  /** Position de la ligne : désigne l'entrée à supprimer. */
  line: number;
  hosts: string;
  algorithm: string;
  fingerprint: string;
  revoked: boolean;
}

/** Paramètres d'apparence (`settings.json`). */
export interface AppSettings extends AppSettingsRdp {
  language: 'system' | 'fr' | 'en';
  theme: 'system' | 'light' | 'dark';
  terminalFontSize: number;
}

/** Paramètres des sessions RDP intégrées (`settings.json`). */
export interface AppSettingsRdp {
  /** Disposition du clavier envoyée aux serveurs RDP (identifiant Windows, 0 : automatique). */
  rdpKeyboardLayout: number;
  /** Partage du presse-papiers (texte) avec les sessions RDP intégrées. */
  rdpClipboard: boolean;
}

/** Réponse de `settings_get`. */
export interface SettingsResponse {
  settings: AppSettings;
  /** Aucun fichier encore écrit : reprendre les anciennes préférences éventuelles. */
  firstRun: boolean;
}

// ---------------------------------------------------------------------- SFTP (étape 4)

/** Identifiant opaque d'un client SFTP, attribué par le cœur. */
export type SftpId = number;
/** Identifiant d'un transfert. */
export type JobId = number;
/** Identifiant opaque d'un dossier local choisi dans la boîte de dialogue du cœur. */
export type LocalRootId = number;
/** Identifiant d'une édition en cours. */
export type EditId = number;

export type EntryKind = 'file' | 'dir' | 'symlink' | 'other';

/** Élément d'un dossier distant. `name` est le nom exact (à ne pas afficher tel quel). */
export interface RemoteEntry {
  name: string;
  /** Nom affichable : caractères de contrôle et invisibles remplacés par le cœur. */
  displayName: string;
  /** Nom modifié pour l'affichage ou impropre à une écriture locale. */
  suspicious: boolean;
  kind: EntryKind;
  size: number;
  modified: number | null;
  permissions: number | null;
  /** Type de la cible d'un lien symbolique, si elle a pu être résolue. */
  linkTarget: EntryKind | null;
}

export interface RemoteListing {
  path: string;
  entries: RemoteEntry[];
  truncated: boolean;
}

export interface LocalEntry {
  name: string;
  kind: EntryKind;
  size: number;
  modified: number | null;
}

export interface LocalListing {
  entries: LocalEntry[];
  truncated: boolean;
}

/** Dossier local choisi : identifiant et nom, jamais le chemin. */
export interface LocalRootRef {
  id: LocalRootId;
  name: string;
}

export type ConflictAction = 'overwrite' | 'skip' | 'rename';

export type DownloadTarget = { kind: 'pick' } | { kind: 'root'; rootId: LocalRootId; path: string };

export type UploadSource =
  | { kind: 'pickFiles' }
  | { kind: 'pickFolder' }
  | { kind: 'root'; rootId: LocalRootId; paths: string[] };

/** Événement d'un client SFTP (transferts et éditions). */
export type SftpEvent =
  | {
      type: 'transferQueued';
      job: JobId;
      direction: 'download' | 'upload';
      label: string;
      count: number;
    }
  | { type: 'transferStarted'; job: JobId }
  | {
      type: 'transferProgress';
      job: JobId;
      bytesDone: number;
      bytesTotal: number;
      filesDone: number;
      filesTotal: number;
    }
  | { type: 'transferConflict'; job: JobId; name: string }
  | {
      type: 'transferFinished';
      job: JobId;
      transferred: number;
      skipped: number;
      ignored: number;
      refused: number;
      failed: number;
      code: string | null;
    }
  | { type: 'editUploaded'; edit: EditId }
  | { type: 'editConflict'; edit: EditId }
  | { type: 'editFailed'; edit: EditId; code: string };

// ------------------------------------------------------------ RDP intégré (étape 12)

/** Identifiant opaque d'une session RDP intégrée, attribué par le cœur. */
export type RdpSessionId = number;

/** Événement d'une session RDP intégrée. */
export type RdpEvent =
  | { type: 'stage'; stage: 'connecting' | 'authenticating' }
  | { type: 'certificateUnknown'; sha256: string; endpoint: string }
  | { type: 'certificateChanged'; expected: string; presented: string; endpoint: string }
  | { type: 'connected'; width: number; height: number }
  | { type: 'ended'; code: string | null };

/** Événement d'entrée envoyé au serveur RDP (codes physiques, pixels du bureau distant). */
export type RdpInput =
  | { type: 'key'; scancode: number; extended: boolean; pressed: boolean }
  | { type: 'mouseMove'; x: number; y: number }
  | { type: 'mouseButton'; button: 'left' | 'right' | 'middle' | 'x1' | 'x2'; pressed: boolean }
  | { type: 'wheel'; delta: number; horizontal: boolean }
  | { type: 'releaseAll' };

/** Certificat RDP accepté (TOFU). */
export interface RdpCertificateEntry {
  /** `hôte:port` (ou `[ipv6]:port`). */
  endpoint: string;
  /** Empreinte SHA-256 (hexadécimal). */
  sha256: string;
}

// ------------------------------------------------------------ mises à jour (étape 12)

/** Mise à jour disponible. */
export interface UpdateInfo {
  version: string;
  currentVersion: string;
  /** Notes de version (texte brut, non fiable, jamais interprété comme du HTML). */
  notes: string | null;
}

/** Progression d'une installation. */
export type UpdateProgress =
  { type: 'progress'; downloaded: number; total: number | null } | { type: 'installing' };
