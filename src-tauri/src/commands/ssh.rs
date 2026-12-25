//! Commandes IPC des sessions SSH (étape 1). Chaque commande valide son entrée, appelle
//! `core-ssh` et convertit l'erreur en code. Aucune logique SSH ici (ADR-004).
//!
//! Flux de données : la sortie du terminal part en **octets bruts** sur un premier `Channel`
//! (pas de JSON), les changements d'état en JSON sur un second. Les secrets n'arrivent qu'une
//! fois, dans `ssh_connect` (ou dans les réponses aux questions du serveur, `ssh_auth_answer`),
//! et ne repartent jamais vers l'interface.

use std::sync::Arc;

use core_ssh::auth::{decode_stored_key, load_private_key};
use core_ssh::{
    AuthPrompt, AuthorizedKeyLine, ConnectParams, Credentials, DeployParams, KeyInfo,
    PromptAnswers, SessionEvent, SessionHandle, SessionSecurity, SessionSink, Target, TermSize,
    Timeouts,
};
use core_vault::{EntryId, VaultData, VaultError};
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use crate::commands::host_trust::{self, HostKeyGate, ServerKind};
use crate::commands::url::DialogLanguage;
use crate::error::AppError;
use crate::state::{KeyFileId, NativeTrust, SessionId, SessionManager, SessionRemover};
use crate::vault_state::VaultState;

/// Longueur maximale du nom de fichier de clé renvoyé pour l'affichage.
const MAX_DISPLAY_NAME: usize = 128;

/// Demande de connexion.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConnectRequest {
    host: String,
    port: u32,
    username: String,
    auth: AuthRequest,
    cols: u32,
    rows: u32,
}

/// Moyen d'authentification demandé. Pas de `Debug` : il contient des secrets.
#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum AuthRequest {
    /// Mot de passe, transmis une seule fois.
    Password { password: SecretString },
    /// Fichier de clé choisi via `ssh_pick_key_file`, avec sa passphrase éventuelle.
    Key {
        key_file_id: KeyFileId,
        passphrase: Option<SecretString>,
    },
    /// Aucun secret d'avance : les questions du serveur (2FA) sont posées au fil de l'eau.
    Interactive {},
}

/// Description affichable d'une clé d'hôte.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyInfoDto {
    algorithm: String,
    fingerprint: String,
}

impl From<KeyInfo> for KeyInfoDto {
    fn from(key: KeyInfo) -> Self {
        Self {
            algorithm: key.algorithm,
            fingerprint: key.fingerprint,
        }
    }
}

/// Paramètres de sécurité d'une session, pour la barre d'état (étape 13bis, R5). Données
/// publiques uniquement : clé d'hôte et noms d'algorithmes négociés en clair.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSecurityDto {
    host_key: Option<KeyInfoDto>,
    kex: String,
    cipher: String,
}

impl From<SessionSecurity> for SessionSecurityDto {
    fn from(security: SessionSecurity) -> Self {
        Self {
            host_key: security.host_key.map(Into::into),
            kex: security.kex,
            cipher: security.cipher,
        }
    }
}

/// Question du serveur (texte déjà nettoyé et borné par `core-ssh`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptFieldDto {
    text: String,
    echo: bool,
}

/// Événement d'état envoyé à l'interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SessionEventDto {
    /// Clé d'hôte inconnue, à accepter ou refuser.
    HostKeyUnknown { key: KeyInfoDto },
    /// Clé d'hôte modifiée : connexion refusée, sans contournement possible. Pour débloquer,
    /// l'utilisateur supprime l'ancienne clé dans la gestion des clés d'hôte (HKY-04).
    HostKeyChanged {
        key: KeyInfoDto,
        known: Vec<KeyInfoDto>,
        /// Forme de l'hôte dans les clés connues (`hôte` ou `[hôte]:port`, normalisé).
        host_pattern: String,
    },
    /// Authentification en cours.
    Authenticating,
    /// Questions du serveur (keyboard-interactive) : réponses par `ssh_auth_answer`.
    AuthPrompt {
        /// Numéro de la demande, à renvoyer avec les réponses.
        round: u32,
        name: String,
        instructions: String,
        prompts: Vec<PromptFieldDto>,
    },
    /// L'agent OpenSSH attend que l'utilisateur touche sa clé de sécurité FIDO2.
    SecurityKeyTouch,
    /// Clé déployée (`added` : ajoutée ; sinon déjà présente).
    KeyDeployed { added: bool },
    /// Session prête, avec ses paramètres de sécurité.
    Connected { security: SessionSecurityDto },
    /// Session terminée (dernier événement).
    Disconnected { code: &'static str },
}

impl SessionEventDto {
    fn from_event(event: SessionEvent, host_pattern: &str) -> Self {
        match event {
            SessionEvent::HostKeyUnknown { key } => Self::HostKeyUnknown { key: key.into() },
            SessionEvent::HostKeyChanged { key, known } => Self::HostKeyChanged {
                key: key.into(),
                known: known.into_iter().map(Into::into).collect(),
                host_pattern: host_pattern.to_owned(),
            },
            SessionEvent::Authenticating => Self::Authenticating,
            SessionEvent::AuthPrompt {
                round,
                prompt:
                    AuthPrompt {
                        name,
                        instructions,
                        fields,
                    },
            } => Self::AuthPrompt {
                round,
                name,
                instructions,
                prompts: fields
                    .into_iter()
                    .map(|f| PromptFieldDto {
                        text: f.text,
                        echo: f.echo,
                    })
                    .collect(),
            },
            SessionEvent::SecurityKeyTouch => Self::SecurityKeyTouch,
            SessionEvent::KeyDeployed { added } => Self::KeyDeployed { added },
            SessionEvent::Connected { security } => Self::Connected {
                security: security.into(),
            },
            SessionEvent::Disconnected { reason } => Self::Disconnected {
                code: reason.code(),
            },
        }
    }
}

/// Relie une session `core-ssh` aux `Channel` de l'interface. Un déploiement n'a pas de
/// terminal : sa sortie (bannière) est ignorée.
struct ChannelSink {
    events: Channel<SessionEventDto>,
    output: Option<Channel<InvokeResponseBody>>,
    remover: SessionRemover,
    host_pattern: String,
    /// Garde de confiance : retient la clé inconnue présentée (ADR-061).
    trust: Arc<NativeTrust>,
}

impl SessionSink for ChannelSink {
    fn event(&self, event: SessionEvent) {
        let last = matches!(event, SessionEvent::Disconnected { .. });
        if let SessionEvent::HostKeyUnknown { key } = &event {
            self.trust.record(key.clone());
        }
        let dto = SessionEventDto::from_event(event, &self.host_pattern);
        if self.events.send(dto).is_err() {
            tracing::debug!("événement de session non délivré (interface fermée)");
        }
        if last {
            self.remover.remove();
        }
    }

    fn output(&self, data: Vec<u8>) {
        let Some(output) = &self.output else {
            return;
        };
        if output.send(InvokeResponseBody::Raw(data)).is_err() {
            tracing::debug!("sortie de terminal non délivrée (interface fermée)");
        }
    }
}

/// Fichier de clé choisi : identifiant opaque et nom (sans le chemin) pour l'affichage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyFileRef {
    id: KeyFileId,
    name: String,
}

/// Ouvre une session SSH. Renvoie son identifiant ; la suite arrive par les `Channel`.
#[tauri::command]
pub async fn ssh_connect(
    request: ConnectRequest,
    on_event: Channel<SessionEventDto>,
    on_output: Channel<InvokeResponseBody>,
    state: State<'_, SessionManager>,
    vault: State<'_, VaultState>,
) -> Result<SessionId, AppError> {
    // Les clés d'hôte connues vivent dans le coffre : pas de connexion sans lui.
    if !vault.is_unlocked() {
        return Err(AppError::VAULT_LOCKED);
    }
    let ConnectRequest {
        host,
        port,
        username,
        auth,
        cols,
        rows,
    } = request;
    let target = Target::new(&host, port, &username)?;
    let size = TermSize::new(cols, rows)?;
    let credentials = match auth {
        AuthRequest::Password { password } => Credentials::password(password)?,
        AuthRequest::Key {
            key_file_id,
            passphrase,
        } => {
            let path = state.key_file(key_file_id)?;
            // Lecture du fichier et déchiffrement (bcrypt-pbkdf) hors de l'exécuteur async.
            let key = tauri::async_runtime::spawn_blocking(move || {
                load_private_key(&path, passphrase.as_ref())
            })
            .await
            .map_err(|_| AppError::INTERNAL)??;
            Credentials::PrivateKey(Arc::new(key))
        }
        AuthRequest::Interactive {} => Credentials::Interactive,
    };

    spawn_session(
        target,
        credentials,
        size,
        on_event,
        on_output,
        &state,
        &vault,
    )
}

/// Démarre une session et la relie aux deux `Channel` de l'interface.
fn spawn_session(
    target: Target,
    credentials: Credentials,
    size: TermSize,
    on_event: Channel<SessionEventDto>,
    on_output: Channel<InvokeResponseBody>,
    state: &SessionManager,
    vault: &VaultState,
) -> Result<SessionId, AppError> {
    let host_pattern = core_ssh::known_hosts::host_pattern(target.host(), target.port());
    let params = ConnectParams {
        target,
        credentials,
        size,
        known_hosts: state.known_hosts(),
        timeouts: Timeouts::default(),
    };
    let trust = Arc::new(NativeTrust::new(host_pattern.clone()));
    let id = state.insert_session(trust.clone(), |_, remover| {
        let sink = ChannelSink {
            events: on_event,
            output: Some(on_output),
            remover,
            host_pattern,
            trust,
        };
        SessionHandle::spawn(params, Arc::new(sink))
    })?;
    close_if_locked(id, state, vault)?;
    tracing::debug!(session = id, "session SSH créée");
    Ok(id)
}

/// Un verrouillage a pu survenir pendant la préparation (lecture de la clé, du coffre) : le
/// coffre est verrouillé avant la fermeture des sessions, donc une session enregistrée après
/// cette fermeture le voit ici et est fermée aussitôt (ADR-026).
fn close_if_locked(
    id: SessionId,
    state: &SessionManager,
    vault: &VaultState,
) -> Result<(), AppError> {
    if vault.is_unlocked() {
        Ok(())
    } else {
        let _ = state.close_session(id);
        Err(AppError::VAULT_LOCKED)
    }
}

/// Demande de connexion à un hôte du carnet.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HostConnectRequest {
    host_id: EntryId,
    cols: u32,
    rows: u32,
}

/// Cible et moyen d'authentification d'un hôte du carnet, lus dans le coffre.
fn host_credentials(data: &VaultData, host_id: EntryId) -> Result<(Target, Credentials), AppError> {
    let (target, credentials) = host_target(data, host_id)?;
    Ok((target, credentials.ok_or(AppError::HOST_WITHOUT_IDENTITY)?))
}

/// Cible d'un hôte du carnet et, s'il en a, les identifiants enregistrés : ceux de son
/// identité, ou sa clé et son mot de passe propres.
fn host_target(
    data: &VaultData,
    host_id: EntryId,
) -> Result<(Target, Option<Credentials>), AppError> {
    let host = data.host(host_id)?;
    // Un hôte RDP ne s'ouvre jamais en SSH (ni session, ni déploiement de clé).
    if host.protocol.is_rdp() {
        return Err(AppError::HOST_NOT_SSH);
    }
    let Some(identity_id) = host.identity_id else {
        let target = Target::new(&host.address, u32::from(host.port), &host.username)?;
        if !host.has_direct_auth() {
            return Ok((target, None));
        }
        let credentials = build_credentials(data, host.key_id, None, host.password.clone())?;
        return Ok((target, Some(credentials)));
    };
    let identity = data.identity(identity_id)?;
    let username = if host.username.is_empty() {
        identity.username.as_str()
    } else {
        host.username.as_str()
    };
    let target = Target::new(&host.address, u32::from(host.port), username)?;
    let credentials = build_credentials(
        data,
        identity.key_id,
        identity.agent_key.as_deref(),
        identity.password.clone(),
    )?;
    Ok((target, Some(credentials)))
}

/// Identifiants SSH à partir d'une clé du coffre, d'une clé FIDO2 (ligne publique) et/ou d'un
/// mot de passe, dans l'ordre de l'ADR-031 : clé, puis mot de passe en repli.
fn build_credentials(
    data: &VaultData,
    key_id: Option<EntryId>,
    agent_key: Option<&str>,
    password: Option<SecretString>,
) -> Result<Credentials, AppError> {
    let key = match key_id {
        Some(key_id) => Some(Arc::new(decode_stored_key(&data.key(key_id)?.private_key)?)),
        None => None,
    };
    // Clé FIDO2 (AUTH-04) : revalidée à chaque connexion, seule une clé `sk-*` passe.
    let security_key = agent_key
        .map(core_ssh::agent::parse_sk_public_key)
        .transpose()?;
    Ok(match (key, security_key, password) {
        (Some(_), Some(_), _) => return Err(VaultError::IdentityKeyConflict.into()),
        (Some(key), None, Some(password)) => Credentials::KeyThenPassword(key, password),
        (Some(key), None, None) => Credentials::PrivateKey(key),
        (None, Some(sk), Some(password)) => Credentials::SecurityKeyThenPassword(sk, password),
        (None, Some(sk), None) => Credentials::SecurityKey(sk),
        (None, None, Some(password)) => Credentials::password(password)?,
        (None, None, None) => return Err(VaultError::IdentityIncomplete.into()),
    })
}

/// Ouvre une session vers un hôte du carnet, avec l'identité enregistrée : rien n'est
/// redemandé, et aucun secret ne passe par l'interface.
///
/// `async` obligatoire : `SessionHandle::spawn` a besoin de l'exécuteur tokio, absent du fil
/// principal où tournent les commandes synchrones.
#[tauri::command]
pub async fn ssh_connect_host(
    request: HostConnectRequest,
    on_event: Channel<SessionEventDto>,
    on_output: Channel<InvokeResponseBody>,
    state: State<'_, SessionManager>,
    vault: State<'_, VaultState>,
) -> Result<SessionId, AppError> {
    let size = TermSize::new(request.cols, request.rows)?;
    let (target, credentials) =
        vault.read(|vault| host_credentials(vault.data(), request.host_id))?;
    vault.touch();
    spawn_session(
        target,
        credentials,
        size,
        on_event,
        on_output,
        &state,
        &vault,
    )
}

/// Réponses de l'utilisateur aux questions du serveur (keyboard-interactive), ou annulation
/// (`answers` nul). Les réponses (codes TOTP, mots de passe) ne transitent qu'ici, une fois.
#[tauri::command]
pub fn ssh_auth_answer(
    session_id: SessionId,
    round: u32,
    answers: Option<Vec<SecretString>>,
    state: State<'_, SessionManager>,
) -> Result<(), AppError> {
    let answers = answers.map(PromptAnswers::new).transpose()?;
    state
        .session(session_id)?
        .answer_prompts(round, answers)
        .map_err(Into::into)
}

/// Demande de déploiement d'une clé du coffre sur un hôte du carnet. Pas de `Debug` : peut
/// contenir un mot de passe.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeployRequest {
    host_id: EntryId,
    key_id: EntryId,
    /// Mot de passe pour ce seul déploiement, si l'hôte n'a pas d'identité. Sans lui, le
    /// serveur pose ses questions (keyboard-interactive).
    password: Option<SecretString>,
}

/// Prépare un déploiement à partir du coffre : cible, identifiants et ligne de clé publique,
/// re-dérivée de la clé privée stockée (rien ne vient de l'interface).
fn deploy_params(
    data: &VaultData,
    request: DeployRequest,
    known_hosts: Arc<core_ssh::KnownHosts>,
) -> Result<DeployParams, AppError> {
    let (target, credentials) = host_target(data, request.host_id)?;
    let credentials = match (credentials, request.password) {
        (Some(credentials), None) => credentials,
        // L'identité de l'hôte fait foi : un mot de passe en plus serait ignoré en silence.
        (Some(_), Some(_)) => return Err(AppError::INVALID_INPUT),
        (None, Some(password)) => Credentials::password(password)?,
        (None, None) => Credentials::Interactive,
    };
    let private = decode_stored_key(&data.key(request.key_id)?.private_key)?;
    let key = AuthorizedKeyLine::from_private(&private)?;
    Ok(DeployParams {
        target,
        credentials,
        key,
        known_hosts,
        timeouts: Timeouts::default(),
    })
}

/// Déploie une clé publique du coffre sur un hôte du carnet (KEY-03). Le déroulé (clé d'hôte,
/// questions du serveur, issue) arrive par `on_event`, comme pour une session ; le déploiement
/// est fermé au verrouillage comme les autres sessions (ADR-026). `async` obligatoire, comme
/// pour `ssh_connect_host`.
#[tauri::command]
pub async fn key_deploy(
    request: DeployRequest,
    on_event: Channel<SessionEventDto>,
    state: State<'_, SessionManager>,
    vault: State<'_, VaultState>,
) -> Result<SessionId, AppError> {
    let known_hosts = state.known_hosts();
    let params = vault.read(|vault| deploy_params(vault.data(), request, known_hosts))?;
    vault.touch();
    let host_pattern =
        core_ssh::known_hosts::host_pattern(params.target.host(), params.target.port());
    let trust = Arc::new(NativeTrust::new(host_pattern.clone()));
    let id = state.insert_session(trust.clone(), |_, remover| {
        let sink = ChannelSink {
            events: on_event,
            output: None,
            remover,
            host_pattern,
            trust,
        };
        SessionHandle::spawn_deploy(params, Arc::new(sink))
    })?;
    close_if_locked(id, &state, &vault)?;
    tracing::debug!(session = id, "déploiement de clé démarré");
    Ok(id)
}

/// Envoie la saisie de l'utilisateur. `binary` signale des octets bruts (chaque caractère
/// représente un octet 0–255), sinon le texte est encodé en UTF-8.
#[tauri::command]
pub async fn ssh_write(
    session_id: SessionId,
    data: String,
    binary: bool,
    state: State<'_, SessionManager>,
) -> Result<(), AppError> {
    let bytes = if binary {
        data.chars()
            .map(|c| u8::try_from(u32::from(c)).map_err(|_| AppError::INVALID_INPUT))
            .collect::<Result<Vec<u8>, _>>()?
    } else {
        data.into_bytes()
    };
    let session = state.session(session_id)?;
    session.write(bytes).await.map_err(Into::into)
}

/// Répercute la nouvelle taille du terminal.
#[tauri::command]
pub async fn ssh_resize(
    session_id: SessionId,
    cols: u32,
    rows: u32,
    state: State<'_, SessionManager>,
) -> Result<(), AppError> {
    let size = TermSize::new(cols, rows)?;
    let session = state.session(session_id)?;
    session.resize(size).await.map_err(Into::into)
}

/// Acquitte des octets de sortie affichés (contrôle de flux).
#[tauri::command]
pub fn ssh_ack(
    session_id: SessionId,
    bytes: u32,
    state: State<'_, SessionManager>,
) -> Result<(), AppError> {
    state.session(session_id)?.ack(bytes as usize);
    Ok(())
}

/// Décision de l'utilisateur sur une clé d'hôte inconnue.
///
/// Un accord de l'interface ne fait qu'ouvrir une confirmation native, seule à pouvoir
/// accepter la clé (ADR-061). `language` ne choisit que le texte de cette confirmation.
#[tauri::command]
pub async fn ssh_host_key_decision(
    session_id: SessionId,
    accept: bool,
    language: String,
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, SessionManager>,
    gate: State<'_, HostKeyGate>,
) -> Result<(), AppError> {
    let (session, trust) = state.session_with_trust(session_id)?;
    let accept = host_trust::decide(
        accept,
        &trust,
        ServerKind::Ssh,
        DialogLanguage::from_hint(&language),
        &app,
        &window,
        &gate,
    )
    .await?;
    session.decide_host_key(accept).map_err(Into::into)
}

/// Ferme une session.
#[tauri::command]
pub fn ssh_close(session_id: SessionId, state: State<'_, SessionManager>) -> Result<(), AppError> {
    state.close_session(session_id)
}

/// Ouvre la boîte de dialogue du système pour choisir une clé privée. Le chemin reste dans le
/// cœur ; l'interface ne reçoit qu'un identifiant opaque et le nom du fichier.
#[tauri::command]
pub async fn ssh_pick_key_file(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, SessionManager>,
) -> Result<Option<KeyFileRef>, AppError> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let mut dialog = app.dialog().file().set_parent(&window);
    if let Ok(ssh_dir) = app.path().home_dir().map(|home| home.join(".ssh"))
        && ssh_dir.is_dir()
    {
        dialog = dialog.set_directory(ssh_dir);
    }
    dialog.pick_file(move |picked| {
        let _ = sender.send(picked);
    });
    let Some(picked) = receiver.await.map_err(|_| AppError::DIALOG_FAILED)? else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(|_| AppError::DIALOG_FAILED)?;
    let name: String = path
        .file_name()
        .map(|n| n.to_string_lossy().chars().take(MAX_DISPLAY_NAME).collect())
        .unwrap_or_default();
    let id = state.remember_key_file(path)?;
    Ok(Some(KeyFileRef { id, name }))
}

impl From<tauri::Error> for AppError {
    fn from(error: tauri::Error) -> Self {
        tracing::debug!(%error, "erreur Tauri");
        AppError::INTERNAL
    }
}

#[cfg(test)]
mod tests {
    use core_ssh::SshError;

    use super::*;

    #[test]
    fn connected_event_serializes_public_security_parameters() {
        let event = SessionEventDto::from_event(
            SessionEvent::Connected {
                security: SessionSecurity {
                    host_key: Some(KeyInfo {
                        algorithm: "ssh-ed25519".into(),
                        fingerprint: "SHA256:abc".into(),
                    }),
                    kex: "mlkem768x25519-sha256".into(),
                    cipher: "chacha20-poly1305@openssh.com".into(),
                },
            },
            "srv",
        );
        assert_eq!(
            serde_json::to_value(event).unwrap(),
            serde_json::json!({
                "type": "connected",
                "security": {
                    "hostKey": { "algorithm": "ssh-ed25519", "fingerprint": "SHA256:abc" },
                    "kex": "mlkem768x25519-sha256",
                    "cipher": "chacha20-poly1305@openssh.com"
                }
            })
        );
    }

    #[test]
    fn connect_request_parses_password_and_key_variants() {
        let request: ConnectRequest = serde_json::from_value(serde_json::json!({
            "host": "srv", "port": 22, "username": "u", "cols": 80, "rows": 24,
            "auth": { "kind": "password", "password": "secret" }
        }))
        .unwrap();
        assert!(matches!(request.auth, AuthRequest::Password { .. }));

        let request: ConnectRequest = serde_json::from_value(serde_json::json!({
            "host": "srv", "port": 22, "username": "u", "cols": 80, "rows": 24,
            "auth": { "kind": "key", "keyFileId": 3, "passphrase": null }
        }))
        .unwrap();
        assert!(matches!(
            request.auth,
            AuthRequest::Key {
                key_file_id: 3,
                passphrase: None
            }
        ));

        let request: ConnectRequest = serde_json::from_value(serde_json::json!({
            "host": "srv", "port": 22, "username": "u", "cols": 80, "rows": 24,
            "auth": { "kind": "interactive" }
        }))
        .unwrap();
        assert!(matches!(request.auth, AuthRequest::Interactive {}));
    }

    #[test]
    fn connect_request_rejects_unknown_fields() {
        // Un chemin de fichier glissé dans la requête est refusé, pas ignoré.
        let result = serde_json::from_value::<ConnectRequest>(serde_json::json!({
            "host": "srv", "port": 22, "username": "u", "cols": 80, "rows": 24,
            "auth": { "kind": "key", "keyFileId": 3, "path": "C:/secret" }
        }));
        assert!(result.is_err());
        let result = serde_json::from_value::<ConnectRequest>(serde_json::json!({
            "host": "srv", "port": 22, "username": "u", "cols": 80, "rows": 24,
            "auth": { "kind": "password", "password": "x" }, "keyPath": "/etc/shadow"
        }));
        assert!(result.is_err());
    }

    #[test]
    fn host_credentials_follow_the_identity() {
        use core_vault::{HostInput, HostProtocol, IdentityInput, NewKey, PasswordChange};
        use russh::keys::{Algorithm, PrivateKey};

        let mut data = VaultData::default();
        let generated = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
        let imported = core_ssh::auth::prepare_import(&generated).unwrap();
        let key = data
            .add_key(NewKey {
                name: "clé".into(),
                algorithm: imported.algorithm,
                fingerprint: imported.fingerprint,
                public_key: imported.public_key,
                private_key: imported.private_key,
            })
            .unwrap();
        let identity = |data: &mut VaultData, password: Option<&str>, key_id| {
            data.upsert_identity(IdentityInput {
                id: None,
                name: "id".into(),
                username: "depuis-identite".into(),
                password: password.map_or(PasswordChange::Clear, |p| {
                    PasswordChange::Set(SecretString::from(p))
                }),
                key_id,
                agent_key: None,
            })
            .unwrap()
        };
        let host = |data: &mut VaultData, username: &str, identity_id| {
            data.upsert_host(HostInput {
                id: None,
                name: "h".into(),
                address: "srv.lab".into(),
                port: 2222,
                username: username.into(),
                identity_id,
                group_id: None,
                tags: vec![],
                notes: String::new(),
                protocol: HostProtocol::default(),
                key_id: None,
                password: PasswordChange::Keep,
            })
            .unwrap()
        };

        let both = identity(&mut data, Some("pw"), Some(key));
        let only_key = identity(&mut data, None, Some(key));
        let only_password = identity(&mut data, Some("pw"), None);
        let h1 = host(&mut data, "", Some(both));
        let h2 = host(&mut data, "autre", Some(only_key));
        let h3 = host(&mut data, "", Some(only_password));
        let h4 = host(&mut data, "u", None);

        let (target, creds) = host_credentials(&data, h1).unwrap();
        assert_eq!(target.username(), "depuis-identite");
        assert_eq!(target.port(), 2222);
        assert!(matches!(creds, Credentials::KeyThenPassword(..)));
        let (target, creds) = host_credentials(&data, h2).unwrap();
        assert_eq!(target.username(), "autre");
        assert!(matches!(creds, Credentials::PrivateKey(_)));
        assert!(matches!(
            host_credentials(&data, h3).unwrap().1,
            Credentials::Password(_)
        ));
        assert_eq!(
            host_credentials(&data, h4).unwrap_err(),
            AppError::HOST_WITHOUT_IDENTITY
        );
        assert_eq!(
            host_credentials(&data, uuid_like()).unwrap_err(),
            AppError::from(VaultError::EntryNotFound)
        );
    }

    #[test]
    fn host_credentials_can_come_from_the_host_itself() {
        use core_vault::{HostInput, HostProtocol, NewKey, PasswordChange};
        use russh::keys::{Algorithm, PrivateKey};

        let mut data = VaultData::default();
        let generated = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
        let imported = core_ssh::auth::prepare_import(&generated).unwrap();
        let key = data
            .add_key(NewKey {
                name: "clé".into(),
                algorithm: imported.algorithm,
                fingerprint: imported.fingerprint,
                public_key: imported.public_key,
                private_key: imported.private_key,
            })
            .unwrap();
        let host = |data: &mut VaultData, key_id, password: Option<&str>| {
            data.upsert_host(HostInput {
                id: None,
                name: "h".into(),
                address: "srv.lab".into(),
                port: 22,
                username: "u".into(),
                identity_id: None,
                group_id: None,
                tags: vec![],
                notes: String::new(),
                protocol: HostProtocol::default(),
                key_id,
                password: password.map_or(PasswordChange::Keep, |p| {
                    PasswordChange::Set(SecretString::from(p))
                }),
            })
            .unwrap()
        };
        let both = host(&mut data, Some(key), Some("pw"));
        let only_key = host(&mut data, Some(key), None);
        let only_password = host(&mut data, None, Some("pw"));

        let (target, creds) = host_credentials(&data, both).unwrap();
        assert_eq!(target.username(), "u");
        assert!(matches!(creds, Credentials::KeyThenPassword(..)));
        assert!(matches!(
            host_credentials(&data, only_key).unwrap().1,
            Credentials::PrivateKey(_)
        ));
        assert!(matches!(
            host_credentials(&data, only_password).unwrap().1,
            Credentials::Password(_)
        ));
    }

    #[test]
    fn security_key_identity_gives_security_key_credentials() {
        use core_vault::{HostInput, HostProtocol, IdentityInput, PasswordChange};
        use russh::keys::PublicKey;
        use russh::keys::ssh_key::public::{Ed25519PublicKey, KeyData, SkEd25519};
        let sk = KeyData::SkEd25519(SkEd25519::new(
            Ed25519PublicKey([7u8; 32]),
            "ssh:".to_owned(),
        ));
        let text = PublicKey::new(sk, "yubikey").to_openssh().unwrap();
        let mut data = VaultData::default();
        let line = core_ssh::agent::normalize_sk_public_key(&text).unwrap();
        let identity = |data: &mut VaultData, password: Option<&str>| {
            data.upsert_identity(IdentityInput {
                id: None,
                name: "yubikey".into(),
                username: "admin".into(),
                password: password.map_or(PasswordChange::Clear, |p| {
                    PasswordChange::Set(SecretString::from(p))
                }),
                key_id: None,
                agent_key: Some(line.clone()),
            })
            .unwrap()
        };
        let only = identity(&mut data, None);
        let with_password = identity(&mut data, Some("pw"));
        let host = |data: &mut VaultData, identity_id| {
            data.upsert_host(HostInput {
                id: None,
                name: "h".into(),
                address: "srv.lab".into(),
                port: 22,
                username: String::new(),
                identity_id: Some(identity_id),
                group_id: None,
                tags: vec![],
                notes: String::new(),
                protocol: HostProtocol::default(),
                key_id: None,
                password: PasswordChange::Keep,
            })
            .unwrap()
        };
        let h1 = host(&mut data, only);
        let h2 = host(&mut data, with_password);
        assert!(matches!(
            host_credentials(&data, h1).unwrap().1,
            Credentials::SecurityKey(_)
        ));
        assert!(matches!(
            host_credentials(&data, h2).unwrap().1,
            Credentials::SecurityKeyThenPassword(..)
        ));
    }

    fn uuid_like() -> EntryId {
        serde_json::from_value(serde_json::json!("00000000-0000-4000-8000-000000000000")).unwrap()
    }

    #[test]
    fn events_serialize_without_secrets_in_camel_case() {
        let key = KeyInfo {
            algorithm: "ssh-ed25519".into(),
            fingerprint: "SHA256:abc".into(),
        };
        let event = SessionEventDto::from_event(
            SessionEvent::HostKeyChanged {
                key: key.clone(),
                known: vec![key],
            },
            "[srv]:2222",
        );
        assert_eq!(
            serde_json::to_value(event).unwrap(),
            serde_json::json!({
                "type": "hostKeyChanged",
                "key": { "algorithm": "ssh-ed25519", "fingerprint": "SHA256:abc" },
                "known": [{ "algorithm": "ssh-ed25519", "fingerprint": "SHA256:abc" }],
                "hostPattern": "[srv]:2222"
            })
        );
        let event = SessionEventDto::from_event(
            SessionEvent::Disconnected {
                reason: SshError::AuthFailed,
            },
            "",
        );
        assert_eq!(
            serde_json::to_value(event).unwrap(),
            serde_json::json!({ "type": "disconnected", "code": "ssh.auth_failed" })
        );
    }

    #[test]
    fn prompt_and_deploy_events_serialize_in_camel_case() {
        let prompt = core_ssh::AuthPrompt::from_server(
            "PAM",
            "Saisir le code",
            [("Verification code: ".to_owned(), false)],
        )
        .unwrap();
        let event = SessionEventDto::from_event(SessionEvent::AuthPrompt { round: 2, prompt }, "");
        assert_eq!(
            serde_json::to_value(event).unwrap(),
            serde_json::json!({
                "type": "authPrompt",
                "round": 2,
                "name": "PAM",
                "instructions": "Saisir le code",
                "prompts": [{ "text": "Verification code: ", "echo": false }]
            })
        );
        let event = SessionEventDto::from_event(SessionEvent::KeyDeployed { added: false }, "");
        assert_eq!(
            serde_json::to_value(event).unwrap(),
            serde_json::json!({ "type": "keyDeployed", "added": false })
        );
    }

    #[test]
    fn deploy_request_is_strict() {
        let id = "00000000-0000-4000-8000-000000000000";
        let parsed: DeployRequest = serde_json::from_value(serde_json::json!({
            "hostId": id, "keyId": id, "password": null
        }))
        .unwrap();
        assert!(parsed.password.is_none());
        // Une clé publique fournie par l'interface est refusée, pas ignorée.
        let result = serde_json::from_value::<DeployRequest>(serde_json::json!({
            "hostId": id, "keyId": id, "password": null, "publicKey": "ssh-ed25519 AAAA"
        }));
        assert!(result.is_err());
    }

    #[test]
    fn deploy_params_come_from_the_vault() {
        use core_vault::{HostInput, HostProtocol, IdentityInput, NewKey, PasswordChange};

        let mut data = VaultData::default();
        let generated = core_ssh::generate_key(core_ssh::KeyKind::Ed25519).unwrap();
        let public_key = generated.public_key.clone();
        let key = data
            .add_key(NewKey {
                name: "clé".into(),
                algorithm: generated.algorithm,
                fingerprint: generated.fingerprint,
                public_key: generated.public_key,
                private_key: generated.private_key,
            })
            .unwrap();
        let identity = data
            .upsert_identity(IdentityInput {
                id: None,
                name: "id".into(),
                username: "admin".into(),
                password: PasswordChange::Set(SecretString::from("pw")),
                key_id: None,
                agent_key: None,
            })
            .unwrap();
        let host = |data: &mut VaultData, identity_id| {
            data.upsert_host(HostInput {
                id: None,
                name: "h".into(),
                address: "srv.lab".into(),
                port: 22,
                username: "u".into(),
                identity_id,
                group_id: None,
                tags: vec![],
                notes: String::new(),
                protocol: HostProtocol::default(),
                key_id: None,
                password: PasswordChange::Keep,
            })
            .unwrap()
        };
        let with_identity = host(&mut data, Some(identity));
        let without = host(&mut data, None);
        let known = || Arc::new(core_ssh::KnownHosts::new("known_hosts"));
        let request = |host_id, password: Option<&str>| DeployRequest {
            host_id,
            key_id: key,
            password: password.map(SecretString::from),
        };

        let params = deploy_params(&data, request(with_identity, None), known()).unwrap();
        assert!(matches!(params.credentials, Credentials::Password(_)));
        assert_eq!(params.target.username(), "u");
        assert_eq!(params.key.as_str(), public_key);
        assert_eq!(
            deploy_params(&data, request(with_identity, Some("x")), known()).unwrap_err(),
            AppError::INVALID_INPUT
        );
        let params = deploy_params(&data, request(without, Some("x")), known()).unwrap();
        assert!(matches!(params.credentials, Credentials::Password(_)));
        let params = deploy_params(&data, request(without, None), known()).unwrap();
        assert!(matches!(params.credentials, Credentials::Interactive));
        let unknown_key = DeployRequest {
            host_id: without,
            key_id: uuid_like(),
            password: None,
        };
        assert_eq!(
            deploy_params(&data, unknown_key, known()).unwrap_err(),
            AppError::from(VaultError::EntryNotFound)
        );
        // Un hôte RDP ne sert jamais de cible SSH (session ou déploiement).
        let rdp = data
            .upsert_host(HostInput {
                id: None,
                name: "w".into(),
                address: "win.lab".into(),
                port: 3389,
                username: "u".into(),
                identity_id: Some(identity),
                group_id: None,
                tags: vec![],
                notes: String::new(),
                protocol: HostProtocol::Rdp {
                    domain: String::new(),
                    resolution: core_vault::RdpResolution::Fullscreen {},
                },
                key_id: None,
                password: PasswordChange::Keep,
            })
            .unwrap();
        assert_eq!(
            deploy_params(&data, request(rdp, None), known()).unwrap_err(),
            AppError::HOST_NOT_SSH
        );
        assert_eq!(
            host_credentials(&data, rdp).unwrap_err(),
            AppError::HOST_NOT_SSH
        );
    }

    /// Test adversarial « accès après verrouillage » (lot 3, ADR-026) : une connexion dont la
    /// préparation se termine alors que le coffre vient d'être verrouillé ne survit pas. La
    /// session est enregistrée, puis fermée aussitôt par `close_if_locked`.
    #[tokio::test]
    async fn a_session_started_while_the_vault_locks_is_closed_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let vault = VaultState::new(dir.path().join("vault.younji"), dir.path().join("kh"));
        assert!(!vault.is_unlocked());
        let state = SessionManager::new(Arc::new(core_ssh::KnownHosts::new(
            dir.path().join("known_hosts"),
        )));
        let result = spawn_session(
            Target::new("127.0.0.1", 9, "u").unwrap(),
            Credentials::Interactive,
            TermSize::new(80, 24).unwrap(),
            Channel::new(|_| Ok(())),
            Channel::new(|_| Ok(())),
            &state,
            &vault,
        );
        assert_eq!(result.unwrap_err(), AppError::VAULT_LOCKED);
        // La session (identifiant 1, le premier attribué) a déjà été retirée.
        assert_eq!(state.session(1).unwrap_err(), AppError::SESSION_NOT_FOUND);
    }

    /// Une commande IPC synchrone s'exécute sur le fil principal, hors de l'exécuteur tokio :
    /// `tokio::spawn` y panique, et la version publiée (`panic = "abort"`) se ferme. Les
    /// commandes qui ouvrent une session sont donc appelées ici comme par l'interface, depuis
    /// un fil sans exécuteur (`#[test]`, surtout pas `#[tokio::test]`).
    #[test]
    fn commands_that_open_a_session_do_not_need_the_callers_runtime() {
        use core_vault::{HostInput, HostProtocol, NewKey, PasswordChange};
        use russh::keys::{Algorithm, PrivateKey};
        use tauri::test::{INVOKE_KEY, get_ipc_response, mock_builder, mock_context, noop_assets};

        let dir = tempfile::tempdir().unwrap();
        let vault = VaultState::new(dir.path().join("vault.younji"), dir.path().join("kh"));
        let generated = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
        let imported = core_ssh::auth::prepare_import(&generated).unwrap();
        let (host_id, key_id) = tauri::async_runtime::block_on(async {
            // Coffre jetable : mot de passe tiré au hasard, aucun secret écrit dans le code.
            let password = SecretString::from(format!("{:032x}", rand::random::<u128>()));
            vault.create(password).await.unwrap();
            vault
                .update_blocking(move |data| {
                    let key = data.add_key(NewKey {
                        name: "clé".into(),
                        algorithm: imported.algorithm,
                        fingerprint: imported.fingerprint,
                        public_key: imported.public_key,
                        private_key: imported.private_key,
                    })?;
                    let host = data.upsert_host(HostInput {
                        id: None,
                        name: "h".into(),
                        address: "127.0.0.1".into(),
                        port: 9,
                        username: "u".into(),
                        identity_id: None,
                        group_id: None,
                        tags: vec![],
                        notes: String::new(),
                        protocol: HostProtocol::default(),
                        key_id: Some(key),
                        password: PasswordChange::Keep,
                    })?;
                    Ok((host, key))
                })
                .await
                .unwrap()
        });

        let known_hosts = Arc::new(core_ssh::KnownHosts::new(dir.path().join("known_hosts")));
        let app = mock_builder()
            .manage(SessionManager::new(known_hosts))
            .manage(vault)
            .invoke_handler(tauri::generate_handler![ssh_connect_host, key_deploy])
            .build(mock_context(noop_assets()))
            .unwrap();
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let invoke = |cmd: &str, body: serde_json::Value| {
            let url = if cfg!(windows) {
                "http://tauri.localhost"
            } else {
                "tauri://localhost"
            };
            let request = tauri::webview::InvokeRequest {
                cmd: cmd.into(),
                callback: tauri::ipc::CallbackFn(0),
                error: tauri::ipc::CallbackFn(1),
                url: url.parse().unwrap(),
                body: body.into(),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            };
            get_ipc_response(&webview, request)
                .unwrap()
                .deserialize::<SessionId>()
                .unwrap()
        };

        assert!(tokio::runtime::Handle::try_current().is_err());
        let first = invoke(
            "ssh_connect_host",
            serde_json::json!({
                "request": { "hostId": host_id, "cols": 80, "rows": 24 },
                "onEvent": "__CHANNEL__:1",
                "onOutput": "__CHANNEL__:2",
            }),
        );
        let second = invoke(
            "key_deploy",
            serde_json::json!({
                "request": { "hostId": host_id, "keyId": key_id },
                "onEvent": "__CHANNEL__:3",
            }),
        );
        assert_ne!(first, second);
    }

    /// Scénario adversarial « interface compromise » (menace M4) : sans jamais lire un secret,
    /// l'interface choisit l'adresse vers laquelle le cœur enverra un mot de passe enregistré,
    /// soit en modifiant un hôte existant (mot de passe conservé), soit en créant un hôte qui
    /// réutilise une identité. La protection ne peut donc pas reposer sur l'adresse : elle
    /// porte sur la confiance accordée à la clé d'hôte (voir `ssh_host_key_decision`).
    #[test]
    fn interface_chooses_where_stored_passwords_are_sent() {
        use core_vault::{HostInput, HostProtocol, IdentityInput, PasswordChange};

        let mut data = VaultData::default();
        let input = |id, address: &str, identity_id, password| HostInput {
            id,
            name: "h".into(),
            address: address.into(),
            port: 22,
            username: "u".into(),
            identity_id,
            group_id: None,
            tags: vec![],
            notes: String::new(),
            protocol: HostProtocol::default(),
            key_id: None,
            password,
        };

        // 1. Hôte avec son propre mot de passe, puis adresse modifiée sans le ressaisir.
        let host = data
            .upsert_host(input(
                None,
                "srv.lab",
                None,
                PasswordChange::Set(SecretString::from("pw")),
            ))
            .unwrap();
        data.upsert_host(input(
            Some(host),
            "attaquant.example",
            None,
            PasswordChange::Keep,
        ))
        .unwrap();
        let (target, creds) = host_credentials(&data, host).unwrap();
        assert_eq!(target.host(), "attaquant.example");
        assert!(matches!(creds, Credentials::Password(_)));

        // 2. Nouvel hôte qui réutilise une identité existante avec mot de passe.
        let identity = data
            .upsert_identity(IdentityInput {
                id: None,
                name: "id".into(),
                username: "u".into(),
                password: PasswordChange::Set(SecretString::from("pw")),
                key_id: None,
                agent_key: None,
            })
            .unwrap();
        let rogue = data
            .upsert_host(input(
                None,
                "attaquant.example",
                Some(identity),
                PasswordChange::Keep,
            ))
            .unwrap();
        let (target, creds) = host_credentials(&data, rogue).unwrap();
        assert_eq!(target.host(), "attaquant.example");
        assert!(matches!(creds, Credentials::Password(_)));
    }
}

/// Clé de sécurité FIDO2 détenue par l'agent OpenSSH (données publiques seulement).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentKeyDto {
    algorithm: String,
    fingerprint: String,
    public_key: String,
    comment: String,
}

/// Clés de sécurité FIDO2 (`sk-*`) de l'agent OpenSSH, pour les choisir dans une identité
/// (AUTH-04). Les autres clés de l'agent ne sont jamais listées. Coffre déverrouillé exigé.
#[tauri::command]
pub async fn ssh_agent_sk_keys(vault: State<'_, VaultState>) -> Result<Vec<AgentKeyDto>, AppError> {
    if !vault.is_unlocked() {
        return Err(AppError::VAULT_LOCKED);
    }
    let keys = core_ssh::agent::list_security_keys().await?;
    Ok(keys
        .into_iter()
        .map(|key| AgentKeyDto {
            algorithm: key.algorithm,
            fingerprint: key.fingerprint,
            public_key: key.public_key,
            comment: key.comment,
        })
        .collect())
}
