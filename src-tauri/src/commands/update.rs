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

/// Étape au cours de laquelle une erreur du plugin survient : une même erreur réseau ne
/// signifie pas la même chose pendant la vérification et pendant le téléchargement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UpdatePhase {
    Check,
    Install,
}

/// Traduit une erreur du plugin en code d'erreur IPC. Le texte de l'erreur (URL, chemins
/// locaux, statut HTTP) n'est jamais transmis à l'interface : il ne va que dans le journal.
fn classify_update_error(error: &tauri_plugin_updater::Error, phase: UpdatePhase) -> AppError {
    use tauri_plugin_updater::Error;
    match (error, phase) {
        // Signature absente, invalide, ou version signée différente de la version annoncée :
        // possible altération du manifeste ou du paquet, installation refusée.
        (
            Error::Minisign(_)
            | Error::Base64(_)
            | Error::SignatureUtf8(_)
            | Error::SignedVersionMismatch { .. }
            | Error::MissingSignedVersion,
            _,
        ) => AppError::UPDATE_SIGNATURE,
        (Error::ReleaseNotFound, UpdatePhase::Check) => AppError::UPDATE_RELEASE_NOT_FOUND,
        (Error::TargetNotFound(_) | Error::TargetsNotFound(_), UpdatePhase::Check) => {
            AppError::UPDATE_PLATFORM_UNAVAILABLE
        }
        (Error::Reqwest(_) | Error::Network(_), UpdatePhase::Check) => AppError::UPDATE_NETWORK,
        (Error::Reqwest(_) | Error::Network(_), UpdatePhase::Install) => {
            AppError::UPDATE_DOWNLOAD_FAILED
        }
        (Error::AuthenticationFailed, UpdatePhase::Install) => AppError::UPDATE_INSTALL_CANCELLED,
        (
            Error::Io(_)
            | Error::InvalidUpdaterFormat
            | Error::BinaryNotFoundInArchive
            | Error::DebInstallFailed
            | Error::PackageInstallFailed
            | Error::TempDirNotFound
            | Error::TempDirNotOnSameMountPoint
            | Error::FailedToDetermineExtractPath
            | Error::PreviousAppNotRestored(_),
            UpdatePhase::Install,
        ) => AppError::UPDATE_INSTALL_FAILED,
        _ => AppError::UPDATE_FAILED,
    }
}

/// Journalise l'erreur localement et renvoie son code, sans détail venant du réseau.
fn update_error(error: &tauri_plugin_updater::Error, phase: UpdatePhase) -> AppError {
    tracing::warn!(%error, ?phase, "mise à jour impossible");
    classify_update_error(error, phase)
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
    let updater = app
        .updater()
        .map_err(|e| update_error(&e, UpdatePhase::Check))?;
    let update = updater
        .check()
        .await
        .map_err(|e| update_error(&e, UpdatePhase::Check))?;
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
        result = download => result.map_err(|e| update_error(&e, UpdatePhase::Install))?,
        () = too_large.notified() => {
            tracing::warn!("paquet de mise à jour trop volumineux : téléchargement abandonné");
            return Err(AppError::UPDATE_DOWNLOAD_FAILED);
        }
    };
    let _ = on_progress.send(UpdateProgressDto::Installing);
    // Plus rien ne doit tourner pendant le remplacement de l'application.
    lock_everything(&app, LockReason::Update);
    tracing::info!(version = %update.version, "installation d'une mise à jour");
    // `install` vérifie la signature avant d'écrire quoi que ce soit.
    update
        .install(bytes)
        .map_err(|e| update_error(&e, UpdatePhase::Install))?;
    app.restart();
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri_plugin_updater::Error;

    fn code(error: &Error, phase: UpdatePhase) -> &'static str {
        classify_update_error(error, phase).code()
    }

    #[test]
    fn manifeste_introuvable() {
        // Cas réel : `releases/latest/download/latest.json` renvoie 404 (aucune release
        // « latest », par exemple quand la seule publiée est une pré-version).
        assert_eq!(
            code(&Error::ReleaseNotFound, UpdatePhase::Check),
            "update.release_not_found"
        );
    }

    #[test]
    fn systeme_absent_du_manifeste() {
        assert_eq!(
            code(
                &Error::TargetNotFound("linux-x86_64".into()),
                UpdatePhase::Check
            ),
            "update.platform_unavailable"
        );
        assert_eq!(
            code(&Error::TargetsNotFound(vec![]), UpdatePhase::Check),
            "update.platform_unavailable"
        );
    }

    #[test]
    fn erreur_reseau_selon_l_etape() {
        let error = Error::Network("statut 503".into());
        assert_eq!(code(&error, UpdatePhase::Check), "update.network");
        assert_eq!(code(&error, UpdatePhase::Install), "update.download_failed");
    }

    #[test]
    fn signature_refusee_a_toute_etape() {
        let errors = [
            Error::SignatureUtf8("x".into()),
            Error::SignedVersionMismatch {
                signed: "0.1.0".into(),
                announced: "0.2.0".into(),
            },
            Error::MissingSignedVersion,
        ];
        for error in &errors {
            for phase in [UpdatePhase::Check, UpdatePhase::Install] {
                assert_eq!(code(error, phase), "update.signature_invalid", "{error}");
            }
        }
    }

    #[test]
    fn echec_ou_annulation_de_l_installation() {
        assert_eq!(
            code(&Error::AuthenticationFailed, UpdatePhase::Install),
            "update.install_cancelled"
        );
        for error in [
            Error::InvalidUpdaterFormat,
            Error::PackageInstallFailed,
            Error::Io(std::io::Error::other("disque plein")),
        ] {
            assert_eq!(
                code(&error, UpdatePhase::Install),
                "update.install_failed",
                "{error}"
            );
        }
    }

    #[test]
    fn autres_erreurs_generiques() {
        let invalid_json = serde_json::from_str::<serde_json::Value>("{").unwrap_err();
        assert_eq!(
            code(&Error::Serialization(invalid_json), UpdatePhase::Check),
            "update.failed"
        );
        assert_eq!(
            code(&Error::EmptyEndpoints, UpdatePhase::Check),
            "update.failed"
        );
        // Un manifeste introuvable n'a pas de sens pendant l'installation.
        assert_eq!(
            code(&Error::ReleaseNotFound, UpdatePhase::Install),
            "update.failed"
        );
    }
}
