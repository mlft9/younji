//! Mises à jour intégrées (APP-07, avancé à l'étape 12) : vérification **à la demande** depuis
//! les paramètres, téléchargement et installation d'une version **signée** (ADR-045).
//!
//! - Aucun appel réseau automatique : la vérification n'a lieu que sur clic (AGENTS.md, règle 9).
//! - Le plugin officiel vérifie la signature minisign de l'installeur avec la clé publique de
//!   `tauri.conf.json` avant toute installation ; une signature absente ou invalide est refusée.
//! - `requireSignedVersion` : la version signée doit être celle annoncée (pas de retour forcé
//!   vers une ancienne version signée). Les retours en arrière sont refusés.
//! - Sans clé publique configurée, les commandes répondent `update.not_configured`.
//! - Le plugin est piloté depuis Rust uniquement : aucune de ses permissions n'est accordée à
//!   l'interface.

use std::sync::Mutex;

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::commands::vault::lock_everything;
use crate::error::AppError;
use crate::vault_state::LockReason;

/// Longueur maximale des notes de version affichées.
const MAX_NOTES_LEN: usize = 4_000;
/// Taille maximale d'un paquet de mise à jour (les installeurs font quelques dizaines de Mo).
const MAX_UPDATE_SIZE: u64 = 512 * 1024 * 1024;

/// Mise à jour trouvée par la dernière vérification, en attente d'installation.
#[derive(Default)]
pub struct PendingUpdate(Mutex<Option<Update>>);

/// Mise à jour disponible.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfoDto {
    version: String,
    current_version: String,
    /// Notes de version (texte brut, tronqué), affichées sans interprétation HTML.
    notes: Option<String>,
}

/// Progression du téléchargement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum UpdateProgressDto {
    /// Octets reçus depuis le début, et taille totale si connue.
    Progress { downloaded: u64, total: Option<u64> },
    /// Téléchargement terminé et signature vérifiée : installation en cours.
    Installing,
}

/// Vrai si une clé publique de signature est configurée.
fn is_configured(app: &AppHandle) -> bool {
    app.config()
        .plugins
        .0
        .get("updater")
        .and_then(|config| config.get("pubkey"))
        .and_then(serde_json::Value::as_str)
        .is_some_and(|key| !key.trim().is_empty())
}

/// Code d'erreur sans détail venant du réseau.
fn update_error(error: &tauri_plugin_updater::Error) -> AppError {
    use tauri_plugin_updater::Error;
    tracing::warn!(%error, "mise à jour impossible");
    match error {
        Error::Reqwest(_) | Error::Network(_) => AppError::UPDATE_NETWORK,
        Error::Minisign(_) | Error::Base64(_) | Error::SignatureUtf8(_) => {
            AppError::UPDATE_SIGNATURE
        }
        _ => AppError::UPDATE_FAILED,
    }
}

fn truncate(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// Vérifie si une nouvelle version est publiée.
#[tauri::command]
pub async fn app_update_check(
    app: AppHandle,
    pending: State<'_, PendingUpdate>,
) -> Result<Option<UpdateInfoDto>, AppError> {
    if !is_configured(&app) {
        return Err(AppError::UPDATE_NOT_CONFIGURED);
    }
    let updater = app.updater().map_err(|e| update_error(&e))?;
    let update = updater.check().await.map_err(|e| update_error(&e))?;
    let info = update.as_ref().map(|update| UpdateInfoDto {
        version: truncate(&update.version, 64),
        current_version: update.current_version.clone(),
        notes: update
            .body
            .as_deref()
            .map(|notes| truncate(notes, MAX_NOTES_LEN)),
    });
    *pending.0.lock().map_err(|_| AppError::INTERNAL)? = update;
    Ok(info)
}

/// Télécharge, vérifie et installe la mise à jour trouvée par `app_update_check`, puis
/// redémarre. Les sessions sont fermées et le coffre verrouillé avant l'installation.
#[tauri::command]
pub async fn app_update_install(
    on_progress: Channel<UpdateProgressDto>,
    app: AppHandle,
    pending: State<'_, PendingUpdate>,
) -> Result<(), AppError> {
    let update = pending
        .0
        .lock()
        .map_err(|_| AppError::INTERNAL)?
        .take()
        .ok_or(AppError::UPDATE_NONE)?;
    let mut downloaded: u64 = 0;
    // Taille bornée : au-delà, le téléchargement est abandonné (le paquet est gardé en mémoire
    // jusqu'à la vérification de sa signature).
    let too_large = tokio::sync::Notify::new();
    let download = update.download(
        |chunk, total| {
            downloaded = downloaded.saturating_add(chunk as u64);
            if downloaded > MAX_UPDATE_SIZE || total.is_some_and(|t| t > MAX_UPDATE_SIZE) {
                too_large.notify_one();
                return;
            }
            let _ = on_progress.send(UpdateProgressDto::Progress { downloaded, total });
        },
        || {},
    );
    let bytes = tokio::select! {
        result = download => result.map_err(|e| update_error(&e))?,
        () = too_large.notified() => return Err(AppError::UPDATE_FAILED),
    };
    let _ = on_progress.send(UpdateProgressDto::Installing);
    // Plus rien ne doit tourner pendant le remplacement de l'application.
    lock_everything(&app, LockReason::Update);
    tracing::info!(version = %update.version, "installation d'une mise à jour");
    // `install` vérifie la signature avant d'écrire quoi que ce soit.
    update.install(bytes).map_err(|e| update_error(&e))?;
    app.restart();
}
