//! Commandes IPC RDP : client du système (étape 8, RDP-02) et session intégrée (étape 12,
//! RDP-03 / RDP-04). L'interface ne désigne qu'un hôte du carnet : adresse, utilisateur, domaine
//! et mot de passe sont lus dans le coffre par le cœur. Le mot de passe ne revient jamais vers
//! l'interface et ne passe jamais en argument de processus.
//!
//! Le presse-papiers est lu et écrit ici, côté Rust (plugin officiel, sans permission accordée
//! à l'interface) : le texte copié ne transite jamais par la page web.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use core_rdp::native::{
    InputEvent, MouseButton, NativeEvent, NativeParams, NativeSession, NativeSink, Stage,
};
use core_rdp::{ActiveCredentials, RdpError, RdpProcess, RdpTarget, Resolution};
use core_ssh::known_hosts::KeyInfo;
use core_vault::{EntryId, HostProtocol, RdpResolution, VaultData};
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_plugin_clipboard_manager::ClipboardExt;
use zeroize::Zeroizing;

use crate::commands::host_trust::{self, HostKeyGate, ServerKind};
use crate::commands::url::DialogLanguage;
use crate::error::AppError;
use crate::settings::SettingsStore;
use crate::state::NativeTrust;
use crate::vault_state::VaultState;

/// Clients RDP lancés en même temps au plus.
pub const MAX_RDP_CLIENTS: usize = 16;

/// Clients RDP lancés par Younji, arrêtés au verrouillage (ADR-026).
#[derive(Default)]
pub struct RdpClients {
    clients: Mutex<Vec<Arc<RdpProcess>>>,
    /// Identifiants temporaires Windows en cours (un seul lancement par serveur à la fois).
    active: Arc<ActiveCredentials>,
    /// Serveurs pour lesquels l'utilisateur a confirmé, depuis le déverrouillage, l'envoi du
    /// mot de passe du coffre au client du système (ADR-061). Oublié au verrouillage.
    confirmed: Mutex<HashSet<String>>,
}

impl RdpClients {
    fn add(&self, process: RdpProcess) -> Result<Arc<RdpProcess>, AppError> {
        let mut clients = self.clients.lock().map_err(|_| AppError::INTERNAL)?;
        clients.retain(|c| c.is_running());
        if clients.len() >= MAX_RDP_CLIENTS {
            process.terminate();
            return Err(AppError::TOO_MANY_SESSIONS);
        }
        let process = Arc::new(process);
        clients.push(process.clone());
        Ok(process)
    }

    fn is_confirmed(&self, endpoint: &str) -> bool {
        self.confirmed
            .lock()
            .is_ok_and(|confirmed| confirmed.contains(endpoint))
    }

    fn confirm(&self, endpoint: String) {
        if let Ok(mut confirmed) = self.confirmed.lock() {
            confirmed.insert(endpoint);
        }
    }

    fn forget(&self, endpoint: &str) {
        if let Ok(mut confirmed) = self.confirmed.lock() {
            confirmed.remove(endpoint);
        }
    }

    /// Arrête tous les clients lancés et supprime leurs traces (identifiants, fichiers). Les
    /// confirmations d'envoi du mot de passe sont oubliées.
    pub fn terminate_all(&self) {
        if let Ok(mut confirmed) = self.confirmed.lock() {
            confirmed.clear();
        }
        let clients: Vec<_> = match self.clients.lock() {
            Ok(mut clients) => clients.drain(..).collect(),
            Err(_) => return,
        };
        for client in clients {
            client.terminate();
        }
    }
}

/// Résultat d'un lancement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RdpLaunchDto {
    /// Windows : un identifiant enregistré par l'utilisateur pour ce serveur a été utilisé
    /// (Younji ne l'a ni remplacé ni supprimé).
    existing_credential: bool,
}

/// Dossier privé des fichiers `.rdp` temporaires.
pub fn rdp_dir(app: &AppHandle) -> Result<PathBuf, AppError> {
    Ok(app
        .path()
        .app_local_data_dir()
        .map_err(|_| AppError::INTERNAL)?
        .join("rdp"))
}

/// Cible et mot de passe d'un hôte RDP du carnet.
fn rdp_target(
    data: &VaultData,
    host_id: EntryId,
) -> Result<(RdpTarget, Option<SecretString>), AppError> {
    let host = data.host(host_id)?;
    let HostProtocol::Rdp { domain, resolution } = &host.protocol else {
        return Err(AppError::HOST_NOT_RDP);
    };
    let identity = host.identity_id.map(|id| data.identity(id)).transpose()?;
    let username = if host.username.is_empty() {
        identity.map(|i| i.username.as_str()).unwrap_or_default()
    } else {
        host.username.as_str()
    };
    let resolution = match *resolution {
        RdpResolution::Fullscreen {} => Resolution::Fullscreen,
        RdpResolution::Fixed { width, height } => Resolution::Fixed { width, height },
    };
    let target = RdpTarget::new(&host.address, host.port, username, domain, resolution)?;
    // Mot de passe de l'identité, ou à défaut celui enregistré sur l'hôte (exclusifs).
    let password = match identity {
        Some(identity) => identity.password.clone(),
        None => host.password.clone(),
    };
    Ok((target, password))
}

/// Mot de passe de la session intégrée : celui du coffre, ou à défaut celui saisi dans l'onglet
/// pour cette seule connexion (jamais enregistré). Les deux à la fois sont refusés : le coffre
/// fait foi, un mot de passe en plus serait ignoré en silence.
fn native_password(
    stored: Option<SecretString>,
    entered: Option<SecretString>,
) -> Result<Option<SecretString>, AppError> {
    match (stored, entered) {
        (Some(_), Some(_)) => Err(RdpError::InvalidInput.into()),
        (stored, None) => Ok(stored),
        (None, entered) => Ok(entered),
    }
}

/// Ouvre un hôte RDP du carnet dans le client du système.
///
/// Le client du système accepte seul un certificat inconnu (`/cert:tofu` de FreeRDP) et ne
/// reçoit pas les empreintes connues de Younji. Avant de lui confier le mot de passe du coffre,
/// le cœur demande une confirmation native, une fois par serveur et par déverrouillage
/// (ADR-061) : sinon une interface compromise pourrait changer l'adresse de
/// l'hôte et faire authentifier le client chez un attaquant. Refus : `rdp.launch_declined`.
#[tauri::command]
#[allow(clippy::too_many_arguments)] // Une commande IPC reçoit ses paramètres un par un.
pub async fn rdp_launch(
    host_id: EntryId,
    language: String,
    app: AppHandle,
    window: WebviewWindow,
    vault: State<'_, VaultState>,
    clients: State<'_, RdpClients>,
    gate: State<'_, HostKeyGate>,
) -> Result<RdpLaunchDto, AppError> {
    // Avant la confirmation : seulement l'adresse et la présence d'un mot de passe. Le secret
    // n'est lu qu'après, pour ne pas le garder en mémoire pendant une attente sans limite.
    let (endpoint, has_password) = vault.read(|vault| {
        let (target, password) = rdp_target(vault.data(), host_id)?;
        let endpoint = core_vault::rdp_endpoint(target.address(), target.port());
        Ok((endpoint, password.is_some()))
    })?;
    vault.touch();
    // Le magasin de certificats de Younji n'est pas transmis au client du système, qui tient
    // le sien : seule une confirmation de ce déverrouillage dispense de redemander.
    if has_password && !clients.is_confirmed(&endpoint) {
        let language = DialogLanguage::from_hint(&language);
        if !host_trust::confirm_launch(&endpoint, language, &app, &window, &gate).await? {
            return Err(AppError::RDP_LAUNCH_DECLINED);
        }
        // Un verrouillage pendant la confirmation l'annule (ADR-026) : rien n'est retenu. On
        // inscrit avant de vérifier : le verrouillage prend le coffre puis vide l'ensemble,
        // donc, dans tout ordre d'exécution, l'accord ne survit pas au verrouillage.
        clients.confirm(endpoint.clone());
        if !vault.is_unlocked() {
            clients.forget(&endpoint);
            return Err(AppError::VAULT_LOCKED);
        }
    }
    // Recherche du client avant de lire le secret : elle peut attendre la réponse de
    // `xfreerdp --version` (ADR-062). Un verrouillage pendant ce temps fait échouer la lecture.
    let client = tauri::async_runtime::spawn_blocking(core_rdp::find_client)
        .await
        .map_err(|_| AppError::INTERNAL)??;
    let (target, password) = vault.read(|vault| rdp_target(vault.data(), host_id))?;
    // L'hôte a pu être modifié pendant la confirmation : l'accord ne vaut que pour l'adresse
    // montrée, et un mot de passe apparu entre-temps n'a pas été confirmé.
    if core_vault::rdp_endpoint(target.address(), target.port()) != endpoint
        || (password.is_some() && !has_password)
    {
        return Err(AppError::RDP_LAUNCH_DECLINED);
    }
    let dir = rdp_dir(&app)?;
    let active = clients.active.clone();
    // Écriture du fichier et de l'identifiant : hors de l'exécuteur async.
    let process = tauri::async_runtime::spawn_blocking(move || {
        core_rdp::launch(&client, &target, password.as_ref(), &dir, &active)
    })
    .await
    .map_err(|_| AppError::INTERNAL)??;
    let process = clients.add(process)?;
    // Un verrouillage pendant le lancement : le client est arrêté aussitôt (ADR-026).
    if !vault.is_unlocked() {
        process.terminate();
        return Err(AppError::VAULT_LOCKED);
    }
    tracing::debug!("client RDP lancé depuis le carnet");
    Ok(RdpLaunchDto {
        existing_credential: process.used_existing_credential(),
    })
}

// ---------------------------------------------------------------------------------------------
// Session RDP intégrée (moteur `younji-rdp`, ADR-044)
// ---------------------------------------------------------------------------------------------

/// Sessions RDP intégrées ouvertes en même temps au plus (chacune est un processus).
pub const MAX_NATIVE_SESSIONS: usize = 8;

/// Identifiant opaque d'une session intégrée.
pub type RdpSessionId = u64;

type NativeMap = Arc<Mutex<HashMap<RdpSessionId, NativeEntry>>>;

/// Session intégrée et sa garde de confiance : un certificat inconnu n'est accepté que par
/// une confirmation native (ADR-061).
struct NativeEntry {
    session: Arc<NativeSession>,
    trust: Arc<NativeTrust>,
}

/// Sessions intégrées, fermées au verrouillage et à la fermeture de l'application.
#[derive(Default)]
pub struct RdpSessions {
    sessions: NativeMap,
    next_id: AtomicU64,
}

impl RdpSessions {
    fn lock(&self) -> Result<MutexGuard<'_, HashMap<RdpSessionId, NativeEntry>>, AppError> {
        self.sessions.lock().map_err(|_| AppError::INTERNAL)
    }

    fn session(&self, id: RdpSessionId) -> Result<Arc<NativeSession>, AppError> {
        self.lock()?
            .get(&id)
            .map(|entry| entry.session.clone())
            .ok_or(AppError::SESSION_NOT_FOUND)
    }

    fn session_with_trust(
        &self,
        id: RdpSessionId,
    ) -> Result<(Arc<NativeSession>, Arc<NativeTrust>), AppError> {
        self.lock()?
            .get(&id)
            .map(|entry| (entry.session.clone(), entry.trust.clone()))
            .ok_or(AppError::SESSION_NOT_FOUND)
    }

    /// Ferme toutes les sessions intégrées (les moteurs sont arrêtés).
    pub fn close_all(&self) {
        let sessions: Vec<_> = match self.sessions.lock() {
            Ok(mut sessions) => sessions.drain().map(|(_, entry)| entry.session).collect(),
            Err(_) => return,
        };
        for session in sessions {
            session.close();
        }
    }
}

/// Événement d'une session intégrée, envoyé par `Channel`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum RdpEventDto {
    /// Connexion en cours (`connecting`) ou authentification (`authenticating`).
    Stage { stage: &'static str },
    /// Certificat inconnu : `rdp_native_certificate_decision` attendu.
    CertificateUnknown { sha256: String, endpoint: String },
    /// Certificat modifié : connexion refusée, sans contournement. Pour débloquer,
    /// l'utilisateur supprime l'ancien certificat dans la gestion des clés.
    CertificateChanged {
        expected: String,
        presented: String,
        endpoint: String,
    },
    /// Session active (ou bureau redimensionné).
    Connected { width: u16, height: u16 },
    /// Fin de la session (dernier événement). Sans code : fermée par l'utilisateur.
    Ended { code: Option<&'static str> },
}

/// Relie une session intégrée aux `Channel` de l'interface et au presse-papiers local.
struct NativeChannelSink {
    app: AppHandle,
    events: Channel<RdpEventDto>,
    frames: Channel<InvokeResponseBody>,
    endpoint: String,
    clipboard: bool,
    sessions: NativeMap,
    id: RdpSessionId,
    /// Garde de confiance : retient le certificat inconnu présenté (ADR-061).
    trust: Arc<NativeTrust>,
}

impl NativeSink for NativeChannelSink {
    fn event(&self, event: NativeEvent) {
        let dto = match event {
            NativeEvent::Stage(stage) => RdpEventDto::Stage {
                stage: match stage {
                    Stage::Connecting => "connecting",
                    Stage::Authenticating => "authenticating",
                },
            },
            NativeEvent::CertificateUnknown { sha256 } => {
                self.trust.record(KeyInfo {
                    algorithm: "SHA-256".into(),
                    fingerprint: sha256.clone(),
                });
                RdpEventDto::CertificateUnknown {
                    sha256,
                    endpoint: self.endpoint.clone(),
                }
            }
            NativeEvent::CertificateChanged {
                expected,
                presented,
            } => {
                tracing::warn!("certificat RDP modifié : connexion refusée");
                RdpEventDto::CertificateChanged {
                    expected,
                    presented,
                    endpoint: self.endpoint.clone(),
                }
            }
            NativeEvent::Connected { width, height } => RdpEventDto::Connected { width, height },
            NativeEvent::Ended { error } => {
                if let Ok(mut sessions) = self.sessions.lock() {
                    sessions.remove(&self.id);
                }
                if let Some(error) = error {
                    tracing::info!(code = error.code(), "session RDP intégrée terminée");
                }
                RdpEventDto::Ended {
                    code: error.map(RdpError::code),
                }
            }
        };
        if self.events.send(dto).is_err() {
            tracing::debug!("événement RDP non délivré (interface fermée)");
        }
    }

    fn frame(&self, frame: Vec<u8>) {
        if self.frames.send(InvokeResponseBody::Raw(frame)).is_err() {
            tracing::debug!("image RDP non délivrée (interface fermée)");
        }
    }

    fn clipboard(&self, text: Zeroizing<String>) {
        if !self.clipboard {
            return;
        }
        // Le plugin demande un `String` : la copie n'est pas effacée par Younji, mais le texte
        // finit de toute façon dans le presse-papiers du système.
        if self.app.clipboard().write_text(text.as_str()).is_err() {
            tracing::debug!("presse-papiers local non modifié");
        }
    }
}

/// Moteur RDP livré à côté de l'exécutable de Younji (`bundle.externalBin`).
fn engine_path() -> Result<PathBuf, AppError> {
    let name = if cfg!(windows) {
        "younji-rdp.exe"
    } else {
        "younji-rdp"
    };
    let exe = std::env::current_exe().map_err(|_| AppError::from(RdpError::EngineNotFound))?;
    let path = exe
        .parent()
        .ok_or(AppError::from(RdpError::EngineNotFound))?
        .join(name);
    if path.is_file() {
        Ok(path)
    } else {
        Err(RdpError::EngineNotFound.into())
    }
}

/// Ouvre un hôte RDP du carnet dans un onglet (moteur intégré). La session est utilisable
/// après l'événement `connected` ; les images arrivent par `on_frame` (octets bruts : en-tête
/// `x, y, largeur, hauteur` en u16 LE, puis pixels RGBA).
///
/// `password` n'est accepté que si le coffre n'en a aucun pour l'hôte : saisi dans l'onglet,
/// il sert à cette seule ouverture (NLA) puis est effacé, sans jamais être enregistré.
#[tauri::command]
#[allow(clippy::too_many_arguments)] // Une commande IPC reçoit ses paramètres un par un.
pub async fn rdp_native_open(
    host_id: EntryId,
    width: u16,
    height: u16,
    keyboard_layout: u32,
    password: Option<SecretString>,
    on_event: Channel<RdpEventDto>,
    on_frame: Channel<InvokeResponseBody>,
    app: AppHandle,
    vault: State<'_, VaultState>,
    settings: State<'_, SettingsStore>,
    sessions: State<'_, RdpSessions>,
) -> Result<RdpSessionId, AppError> {
    let (target, stored) = vault.read(|vault| rdp_target(vault.data(), host_id))?;
    let password = native_password(stored, password)?;
    vault.touch();
    let engine = engine_path()?;
    let endpoint = core_vault::rdp_endpoint(target.address(), target.port());
    let params = NativeParams {
        target,
        password,
        width,
        height,
        keyboard_layout,
    };
    let clipboard = settings.load().settings.rdp_clipboard;
    let store = Arc::new(vault.rdp_certificates_storage());
    let mut map = sessions.lock()?;
    if map.len() >= MAX_NATIVE_SESSIONS {
        return Err(AppError::TOO_MANY_SESSIONS);
    }
    let id = sessions.next_id.fetch_add(1, Ordering::Relaxed) + 1;
    let trust = Arc::new(NativeTrust::new(endpoint.clone()));
    let sink = NativeChannelSink {
        app: app.clone(),
        events: on_event,
        frames: on_frame,
        endpoint,
        clipboard,
        sessions: sessions.sessions.clone(),
        id,
        trust: trust.clone(),
    };
    // Le verrou est tenu pendant le lancement : une fin immédiate de la session (moteur
    // absent) ne peut pas retirer l'entrée avant son insertion.
    let session = NativeSession::spawn(&engine, params, store, Arc::new(sink))?;
    map.insert(
        id,
        NativeEntry {
            session: Arc::new(session),
            trust,
        },
    );
    drop(map);
    // Un verrouillage pendant le lancement : la session est refermée aussitôt (ADR-026).
    if !vault.is_unlocked() {
        if let Ok(session) = sessions.session(id) {
            session.close();
        }
        return Err(AppError::VAULT_LOCKED);
    }
    tracing::debug!(session = id, "session RDP intégrée ouverte");
    Ok(id)
}

/// Décision de l'utilisateur sur un certificat inconnu.
///
/// Un accord de l'interface ne fait qu'ouvrir une confirmation native, seule à pouvoir
/// accepter le certificat (ADR-061). `language` ne choisit que le texte de cette confirmation.
#[tauri::command]
pub async fn rdp_native_certificate_decision(
    session_id: RdpSessionId,
    accept: bool,
    language: String,
    app: AppHandle,
    window: WebviewWindow,
    sessions: State<'_, RdpSessions>,
    gate: State<'_, HostKeyGate>,
) -> Result<(), AppError> {
    let (session, trust) = sessions.session_with_trust(session_id)?;
    let accept = host_trust::decide(
        accept,
        &trust,
        ServerKind::Rdp,
        DialogLanguage::from_hint(&language),
        &app,
        &window,
        &gate,
    )
    .await?;
    Ok(session.answer_certificate(accept)?)
}

/// Bouton de souris tel qu'envoyé par l'interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MouseButtonDto {
    Left,
    Right,
    Middle,
    X1,
    X2,
}

/// Événement d'entrée envoyé par l'interface (codes physiques, positions en pixels du bureau).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum InputEventDto {
    Key {
        scancode: u8,
        extended: bool,
        pressed: bool,
    },
    MouseMove {
        x: u16,
        y: u16,
    },
    MouseButton {
        button: MouseButtonDto,
        pressed: bool,
    },
    Wheel {
        delta: i16,
        horizontal: bool,
    },
    ReleaseAll,
}

impl From<InputEventDto> for InputEvent {
    fn from(dto: InputEventDto) -> Self {
        match dto {
            InputEventDto::Key {
                scancode,
                extended,
                pressed,
            } => Self::Key {
                scancode,
                extended,
                pressed,
            },
            InputEventDto::MouseMove { x, y } => Self::MouseMove { x, y },
            InputEventDto::MouseButton { button, pressed } => Self::MouseButton {
                button: match button {
                    MouseButtonDto::Left => MouseButton::Left,
                    MouseButtonDto::Right => MouseButton::Right,
                    MouseButtonDto::Middle => MouseButton::Middle,
                    MouseButtonDto::X1 => MouseButton::X1,
                    MouseButtonDto::X2 => MouseButton::X2,
                },
                pressed,
            },
            InputEventDto::Wheel { delta, horizontal } => Self::Wheel { delta, horizontal },
            InputEventDto::ReleaseAll => Self::ReleaseAll,
        }
    }
}

/// Transmet des événements clavier / souris (validés par le cœur).
#[tauri::command]
pub async fn rdp_native_input(
    session_id: RdpSessionId,
    events: Vec<InputEventDto>,
    sessions: State<'_, RdpSessions>,
    vault: State<'_, VaultState>,
) -> Result<(), AppError> {
    if events.len() > core_rdp::native::MAX_INPUT_EVENTS {
        return Err(RdpError::InvalidInput.into());
    }
    let session = sessions.session(session_id)?;
    vault.touch();
    session
        .input(events.into_iter().map(Into::into).collect())
        .await
        .map_err(Into::into)
}

/// Demande une nouvelle taille de bureau (onglet redimensionné).
#[tauri::command]
pub async fn rdp_native_resize(
    session_id: RdpSessionId,
    width: u16,
    height: u16,
    sessions: State<'_, RdpSessions>,
) -> Result<(), AppError> {
    let session = sessions.session(session_id)?;
    session.resize(width, height).await.map_err(Into::into)
}

/// Acquitte des octets d'image dessinés par l'interface (contrôle de flux : sans acquittement,
/// le cœur cesse de lire le moteur, qui cesse de lire le serveur).
#[tauri::command]
pub fn rdp_native_frame_ack(
    session_id: RdpSessionId,
    bytes: u32,
    sessions: State<'_, RdpSessions>,
) -> Result<(), AppError> {
    sessions.session(session_id)?.ack_frames(bytes as usize);
    Ok(())
}

/// Propose au serveur le texte du presse-papiers local (onglet RDP activé). Le texte est lu ici
/// et ne passe pas par l'interface ; sans effet si le partage est désactivé.
#[tauri::command]
pub async fn rdp_native_clipboard_sync(
    session_id: RdpSessionId,
    app: AppHandle,
    settings: State<'_, SettingsStore>,
    sessions: State<'_, RdpSessions>,
) -> Result<(), AppError> {
    let session = sessions.session(session_id)?;
    if !settings.load().settings.rdp_clipboard {
        return Ok(());
    }
    let Ok(text) = app.clipboard().read_text() else {
        // Presse-papiers vide ou non textuel : rien à proposer.
        return Ok(());
    };
    let text = Zeroizing::new(text);
    if text.is_empty() || text.len() > core_rdp::native::MAX_CLIPBOARD_TEXT {
        return Ok(());
    }
    session.clipboard(text).await.map_err(Into::into)
}

/// Ferme une session intégrée.
#[tauri::command]
pub fn rdp_native_close(
    session_id: RdpSessionId,
    sessions: State<'_, RdpSessions>,
) -> Result<(), AppError> {
    let entry = sessions
        .lock()?
        .remove(&session_id)
        .ok_or(AppError::SESSION_NOT_FOUND)?;
    entry.session.close();
    Ok(())
}

/// Certificat RDP accepté, tel qu'affiché dans la gestion des clés.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RdpCertificateDto {
    endpoint: String,
    sha256: String,
}

/// Certificats RDP acceptés.
#[tauri::command]
pub fn rdp_certificate_list(
    vault: State<'_, VaultState>,
) -> Result<Vec<RdpCertificateDto>, AppError> {
    vault.read(|vault| {
        Ok(vault
            .data()
            .rdp_certificates()
            .iter()
            .map(|c| RdpCertificateDto {
                endpoint: c.endpoint.clone(),
                sha256: c.sha256.clone(),
            })
            .collect())
    })
}

/// Supprime un certificat accepté (après avertissement dans l'interface) : la prochaine
/// connexion redemandera une décision.
#[tauri::command]
pub async fn rdp_certificate_delete(
    certificate: RdpCertificateDto,
    vault: State<'_, VaultState>,
) -> Result<(), AppError> {
    vault
        .update_blocking(move |data| {
            data.remove_rdp_certificate(&certificate.endpoint, &certificate.sha256)
        })
        .await
}

#[cfg(test)]
mod tests {
    use core_vault::{HostInput, IdentityInput, PasswordChange};
    use secrecy::ExposeSecret;

    use super::*;

    /// Lot 3 (accès après verrouillage) : un accord d'envoi du mot de passe au client du
    /// système ne survit pas au verrouillage (ADR-061).
    #[test]
    fn locking_forgets_password_confirmations() {
        let clients = RdpClients::default();
        clients.confirm("win.lab:3389".into());
        assert!(clients.is_confirmed("win.lab:3389"));
        clients.terminate_all();
        assert!(!clients.is_confirmed("win.lab:3389"));
    }

    fn host(data: &mut VaultData, protocol: HostProtocol, identity: Option<EntryId>) -> EntryId {
        data.upsert_host(HostInput {
            id: None,
            name: "w".into(),
            address: "win.lab".into(),
            port: 3389,
            username: String::new(),
            identity_id: identity,
            group_id: None,
            tags: vec![],
            notes: String::new(),
            protocol,
            key_id: None,
            password: PasswordChange::Keep,
        })
        .unwrap()
    }

    #[test]
    fn target_and_password_come_from_the_vault() {
        let mut data = VaultData::default();
        let identity = data
            .upsert_identity(IdentityInput {
                id: None,
                name: "admin".into(),
                username: "Administrateur".into(),
                password: PasswordChange::Set(SecretString::from("pw-rdp")),
                key_id: None,
                agent_key: None,
            })
            .unwrap();
        let rdp = HostProtocol::Rdp {
            domain: "LAB".into(),
            resolution: RdpResolution::Fixed {
                width: 1920,
                height: 1080,
            },
        };
        let id = host(&mut data, rdp, Some(identity));
        let (target, password) = rdp_target(&data, id).unwrap();
        assert_eq!(target.username(), "Administrateur");
        assert_eq!(target.domain(), "LAB");
        assert_eq!(target.host_port(), "win.lab:3389");
        assert_eq!(password.unwrap().expose_secret(), "pw-rdp");

        let ssh = host(&mut data, HostProtocol::default(), Some(identity));
        assert_eq!(rdp_target(&data, ssh).unwrap_err(), AppError::HOST_NOT_RDP);
    }

    #[test]
    fn password_may_be_stored_on_the_host() {
        let mut data = VaultData::default();
        let id = data
            .upsert_host(HostInput {
                id: None,
                name: "w".into(),
                address: "win.lab".into(),
                port: 3389,
                username: "admin".into(),
                identity_id: None,
                group_id: None,
                tags: vec![],
                notes: String::new(),
                protocol: HostProtocol::Rdp {
                    domain: String::new(),
                    resolution: RdpResolution::Fullscreen {},
                },
                key_id: None,
                password: PasswordChange::Set(SecretString::from("pw-direct")),
            })
            .unwrap();
        let (target, password) = rdp_target(&data, id).unwrap();
        assert_eq!(target.username(), "admin");
        assert_eq!(password.unwrap().expose_secret(), "pw-direct");
    }

    #[test]
    fn entered_password_only_without_a_stored_one() {
        let pw = |s: &str| Some(SecretString::from(s));
        let only_stored = native_password(pw("coffre"), None).unwrap();
        assert_eq!(only_stored.unwrap().expose_secret(), "coffre");
        let only_entered = native_password(None, pw("saisi")).unwrap();
        assert_eq!(only_entered.unwrap().expose_secret(), "saisi");
        assert!(native_password(None, None).unwrap().is_none());
        assert_eq!(
            native_password(pw("coffre"), pw("saisi")).unwrap_err(),
            AppError::from(RdpError::InvalidInput)
        );
    }
}
