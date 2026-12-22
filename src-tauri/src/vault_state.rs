//! État du coffre dans l'application : verrouillé ou déverrouillé, tentatives de
//! déverrouillage, activité de l'utilisateur et verrouillage automatique (VLT-03).
//!
//! Le coffre déverrouillé (`core_vault::Vault`) vit derrière un mutex. Le verrouiller, c'est le
//! détruire : la DEK et tous les secrets déchiffrés sont effacés de la mémoire (`zeroize`).
//! Le minuteur de verrouillage automatique tourne **dans le cœur** : l'interface ne peut que
//! signaler une activité de l'utilisateur, elle ne décide pas du verrouillage.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

use core_ssh::{KnownHostsStorage, SshError};
use core_sysunlock::{Protector, SysUnlockError};
use core_vault::sysunlock::SystemMethod;
use core_vault::{Vault, VaultData, VaultError, VaultFileStatus, file_status};
use secrecy::SecretString;
use serde::Serialize;
use tauri::ipc::Channel;

use crate::error::AppError;

/// Nombre d'échecs tolérés avant d'imposer un délai.
const FREE_ATTEMPTS: u32 = 3;
/// Délai maximal entre deux tentatives.
const MAX_UNLOCK_DELAY: Duration = Duration::from_secs(30);

/// État exposé à l'interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum VaultStatus {
    /// Aucun coffre : il faut le créer.
    Missing,
    /// Coffre présent et verrouillé.
    Locked,
    /// Coffre déverrouillé.
    Unlocked,
}

/// Cause d'un verrouillage, transmise à l'interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LockReason {
    /// Demandé par l'utilisateur.
    Manual,
    /// Délai d'inactivité écoulé.
    Idle,
    /// Rechargement de l'interface.
    Reload,
    /// Installation d'une mise à jour (l'application va redémarrer).
    Update,
}

/// Événement envoyé à l'interface par le `Channel` de `vault_watch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum VaultEventDto {
    /// Le coffre vient d'être verrouillé.
    Locked {
        /// Cause du verrouillage.
        reason: LockReason,
    },
}

/// Délai imposé avant une tentative, selon le nombre d'échecs consécutifs :
/// rien pour les 3 premiers, puis 1 s, 2 s, 4 s… jusqu'à 30 s (SECURITE.md §3.4).
pub fn unlock_delay(failures: u32) -> Duration {
    if failures < FREE_ATTEMPTS {
        return Duration::ZERO;
    }
    let exponent = (failures - FREE_ATTEMPTS).min(5);
    Duration::from_secs(1 << exponent).min(MAX_UNLOCK_DELAY)
}

/// Instant de la dernière activité, selon deux horloges.
#[derive(Debug, Clone, Copy)]
pub struct Activity {
    /// Horloge monotone : insensible aux changements d'heure, mais arrêtée pendant la veille
    /// sous Linux.
    pub monotonic: Instant,
    /// Horloge murale : avance pendant la veille.
    pub wall: SystemTime,
}

impl Activity {
    /// Maintenant.
    pub fn now() -> Self {
        Self {
            monotonic: Instant::now(),
            wall: SystemTime::now(),
        }
    }
}

/// Vrai si le délai d'inactivité est écoulé selon **l'une ou l'autre** horloge. L'horloge
/// murale couvre la mise en veille (un portable rouvert après des heures se verrouille tout de
/// suite) ; une horloge murale qui recule n'empêche jamais le verrouillage, car l'horloge
/// monotone s'applique toujours.
pub fn idle_expired(last: Activity, now: Activity, minutes: u32) -> bool {
    let delay = Duration::from_secs(u64::from(minutes) * 60);
    let monotonic = now.monotonic.saturating_duration_since(last.monotonic) >= delay;
    let wall = now
        .wall
        .duration_since(last.wall)
        .is_ok_and(|elapsed| elapsed >= delay);
    monotonic || wall
}

/// Partie partagée avec le stockage des clés d'hôte.
struct Shared {
    vault: Mutex<Option<Vault>>,
}

impl Shared {
    fn lock(&self) -> Result<MutexGuard<'_, Option<Vault>>, AppError> {
        self.vault.lock().map_err(|_| AppError::INTERNAL)
    }
}

/// État du coffre géré par Tauri.
pub struct VaultState {
    path: PathBuf,
    /// Ancien fichier `known_hosts` en clair (étape 1), importé à la création du coffre.
    legacy_known_hosts: PathBuf,
    shared: Arc<Shared>,
    /// Sérialise les tentatives de déverrouillage et compte les échecs consécutifs.
    attempts: tokio::sync::Mutex<u32>,
    /// Instant (horloge monotone) de la dernière tentative comptée comme un échec : le délai
    /// progressif court à partir de là, ce qui permet à l'interface d'afficher l'attente.
    last_failure: Mutex<Option<Instant>>,
    last_activity: Mutex<Activity>,
    watcher: Mutex<Option<Channel<VaultEventDto>>>,
    /// Protection de la clé par le système (VLT-05) : Windows Hello ou Secret Service.
    protector: Option<Arc<dyn Protector>>,
    /// Sérialise les opérations du déverrouillage par le système (déverrouillage, activation,
    /// désactivation) sans bloquer le déverrouillage par mot de passe pendant un geste.
    system_op: tokio::sync::Mutex<()>,
}

/// État du déverrouillage par le système, exposé à l'interface (aucune donnée sensible).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemUnlockStatus {
    /// Mécanisme de la plateforme : `windowsHello`, `secretService`, ou absent.
    pub method: Option<SystemUnlockMethod>,
    /// Option activée pour ce coffre.
    pub enabled: bool,
}

/// Mécanisme de déverrouillage par le système.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SystemUnlockMethod {
    /// Windows Hello (PIN, empreinte, visage).
    WindowsHello,
    /// Trousseau du système (Secret Service).
    SecretService,
}

impl VaultState {
    /// État pour le coffre `path`.
    pub fn new(path: PathBuf, legacy_known_hosts: PathBuf) -> Self {
        Self {
            path,
            legacy_known_hosts,
            shared: Arc::new(Shared {
                vault: Mutex::new(None),
            }),
            attempts: tokio::sync::Mutex::new(0),
            last_failure: Mutex::new(None),
            last_activity: Mutex::new(Activity::now()),
            watcher: Mutex::new(None),
            protector: core_sysunlock::platform().map(Arc::from),
            system_op: tokio::sync::Mutex::new(()),
        }
    }

    /// Remplace le protecteur du système (tests).
    #[cfg(test)]
    pub fn with_protector(mut self, protector: Option<Arc<dyn Protector>>) -> Self {
        self.protector = protector;
        self
    }

    fn protector(&self) -> Result<Arc<dyn Protector>, AppError> {
        self.protector
            .clone()
            .ok_or_else(|| SysUnlockError::Unavailable.into())
    }

    /// Attente encore due avant la prochaine tentative, pour `failures` échecs consécutifs : le
    /// délai progressif moins le temps déjà écoulé depuis le dernier échec. Sans instant connu
    /// (ou mutex empoisonné), le délai entier s'applique : on ne raccourcit jamais par défaut.
    fn remaining_delay(&self, failures: u32) -> Duration {
        let delay = unlock_delay(failures);
        if delay.is_zero() {
            return delay;
        }
        let last = self.last_failure.lock().ok().and_then(|last| *last);
        last.map_or(delay, |instant| delay.saturating_sub(instant.elapsed()))
    }

    /// Attend la fin du délai progressif avant une tentative. Les tentatives restant traitées
    /// une à une (verrou `attempts`), deux essais sont toujours séparés d'au moins ce délai :
    /// le ralentissement est le même qu'en attendant le délai entier à chaque appel.
    async fn wait_before_attempt(&self, failures: u32) {
        let delay = self.remaining_delay(failures);
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
    }

    /// Note l'instant d'une tentative comptée comme un échec.
    fn note_failed_attempt(&self) {
        if let Ok(mut last) = self.last_failure.lock() {
            *last = Some(Instant::now());
        }
    }

    /// Attente restante avant la prochaine tentative de déverrouillage, affichée par l'écran de
    /// déverrouillage (compte à rebours). Aucune donnée sensible : l'interface voit déjà ses
    /// propres échecs. Attend la fin d'une tentative en cours.
    pub async fn unlock_wait(&self) -> Duration {
        let failures = *self.attempts.lock().await;
        self.remaining_delay(failures)
    }

    /// État du déverrouillage par le système (disponible coffre verrouillé : l'écran de
    /// déverrouillage doit savoir s'il propose le bouton).
    pub fn system_unlock_status(&self) -> SystemUnlockStatus {
        let method = self.protector.as_ref().map(|p| match p.method() {
            SystemMethod::WindowsHello => SystemUnlockMethod::WindowsHello,
            SystemMethod::SecretService => SystemUnlockMethod::SecretService,
        });
        SystemUnlockStatus {
            method,
            enabled: method.is_some() && core_sysunlock::is_enabled(&self.path),
        }
    }

    /// Déverrouille par le système (geste Windows Hello ou trousseau ouvert). Jamais appelé
    /// automatiquement : seulement sur action de l'utilisateur. Le délai en cours du mot de
    /// passe s'applique, mais un succès **ne remet pas** le compteur d'échecs à zéro : il ne
    /// prouve pas la connaissance du mot de passe maître, et ce compteur ralentit aussi les
    /// vérifications du mot de passe (export, activation). Le verrou des tentatives n'est pas
    /// tenu pendant le geste : le mot de passe reste utilisable si la fenêtre du système reste
    /// ouverte.
    pub async fn unlock_system(&self) -> Result<(), AppError> {
        let _op = self.system_op.lock().await;
        let failures = *self.attempts.lock().await;
        self.wait_before_attempt(failures).await;
        if self.is_unlocked() {
            return Ok(());
        }
        let protector = self.protector()?;
        let path = self.path.clone();
        let vault = tauri::async_runtime::spawn_blocking(move || {
            core_sysunlock::unlock(&path, protector.as_ref())
        })
        .await
        .map_err(|_| AppError::INTERNAL)??;
        let mut guard = self.shared.lock()?;
        // Déverrouillé par mot de passe pendant le geste : on garde ce coffre-là.
        if guard.is_none() {
            *guard = Some(vault);
        }
        drop(guard);
        self.touch();
        Ok(())
    }

    /// Active le déverrouillage par le système. Le mot de passe maître est exigé (un poste
    /// laissé ouvert ne doit pas permettre d'installer un accès sans mot de passe) et sa
    /// vérification partage le compteur et le délai du déverrouillage. Le geste demandé par le
    /// système a lieu **sans** tenir le verrou du coffre.
    pub async fn enable_system_unlock(&self, password: SecretString) -> Result<(), AppError> {
        let protector = self.protector()?;
        let _op = self.system_op.lock().await;
        {
            let mut failures = self.attempts.lock().await;
            self.wait_before_attempt(*failures).await;
            let shared = self.shared.clone();
            let result = tauri::async_runtime::spawn_blocking(move || {
                let guard = shared.lock()?;
                let vault = guard.as_ref().ok_or(AppError::VAULT_LOCKED)?;
                vault.verify_password(&password).map_err(AppError::from)
            })
            .await
            .map_err(|_| AppError::INTERNAL)?;
            match result {
                Ok(()) => *failures = 0,
                Err(error) if error == AppError::from(VaultError::WrongPasswordOrCorrupted) => {
                    *failures = failures.saturating_add(1);
                    self.note_failed_attempt();
                    tracing::info!(failures = *failures, "mot de passe refusé (activation)");
                    return Err(error);
                }
                Err(error) => return Err(error),
            }
        }
        let shared = self.shared.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let enrollment = core_sysunlock::enroll(protector.as_ref())?;
            let guard = shared.lock()?;
            // Le coffre a pu être verrouillé pendant le geste : on n'active rien, et le secret
            // tout juste créé est supprimé.
            let Some(vault) = guard.as_ref() else {
                drop(guard);
                let _ = protector.remove();
                return Err(AppError::VAULT_LOCKED);
            };
            core_sysunlock::enable(vault, protector.as_ref(), enrollment).map_err(AppError::from)
        })
        .await
        .map_err(|_| AppError::INTERNAL)?
    }

    /// Désactive le déverrouillage par le système : DEK chiffrée et secret du système effacés.
    pub async fn disable_system_unlock(&self) -> Result<(), AppError> {
        if !self.is_unlocked() {
            return Err(AppError::VAULT_LOCKED);
        }
        let protector = self.protector()?;
        let _op = self.system_op.lock().await;
        let path = self.path.clone();
        tauri::async_runtime::spawn_blocking(move || {
            core_sysunlock::disable(&path, protector.as_ref())
        })
        .await
        .map_err(|_| AppError::INTERNAL)?
        .map_err(AppError::from)
    }

    /// Stockage des clés d'hôte dans le coffre, pour `core-ssh`.
    pub fn known_hosts_storage(&self) -> VaultKnownHosts {
        VaultKnownHosts {
            shared: self.shared.clone(),
        }
    }

    /// Certificats RDP acceptés, stockés dans le coffre, pour `core-rdp`.
    pub fn rdp_certificates_storage(&self) -> VaultRdpCertificates {
        VaultRdpCertificates {
            shared: self.shared.clone(),
        }
    }

    /// État actuel.
    pub fn status(&self) -> Result<VaultStatus, AppError> {
        if self.shared.lock()?.is_some() {
            return Ok(VaultStatus::Unlocked);
        }
        Ok(match file_status(&self.path) {
            VaultFileStatus::Missing => VaultStatus::Missing,
            VaultFileStatus::Present => VaultStatus::Locked,
        })
    }

    /// Vrai si le coffre est déverrouillé.
    pub fn is_unlocked(&self) -> bool {
        self.shared.lock().is_ok_and(|vault| vault.is_some())
    }

    /// Crée le coffre et le laisse déverrouillé. L'ancien `known_hosts` en clair, s'il existe,
    /// est repris dans le coffre puis supprimé.
    pub async fn create(&self, password: SecretString) -> Result<(), AppError> {
        if self.is_unlocked() {
            return Err(VaultError::AlreadyExists.into());
        }
        let path = self.path.clone();
        let legacy = self.legacy_known_hosts.clone();
        let vault = tauri::async_runtime::spawn_blocking(move || {
            let mut data = VaultData::default();
            let imported = match core_ssh::known_hosts::FileStorage::new(&legacy).load() {
                Ok(content) if !content.is_empty() => data.set_known_hosts(content).is_ok(),
                Ok(_) => false,
                Err(_) => {
                    tracing::warn!("ancien known_hosts illisible : non repris");
                    false
                }
            };
            let vault = Vault::create(path, &password, data)?;
            if imported {
                match std::fs::remove_file(&legacy) {
                    Ok(()) => tracing::info!("clés d'hôte reprises dans le coffre"),
                    Err(error) => tracing::warn!(%error, "ancien known_hosts non supprimé"),
                }
            }
            Ok::<_, VaultError>(vault)
        })
        .await
        .map_err(|_| AppError::INTERNAL)??;
        *self.shared.lock()? = Some(vault);
        self.touch();
        Ok(())
    }

    /// Déverrouille le coffre. Les tentatives sont traitées une à une, avec un délai croissant
    /// après plusieurs échecs, pour qu'une interface compromise ne puisse pas enchaîner les essais.
    pub async fn unlock(&self, password: SecretString) -> Result<(), AppError> {
        let mut failures = self.attempts.lock().await;
        if self.is_unlocked() {
            return Ok(());
        }
        self.wait_before_attempt(*failures).await;
        let path = self.path.clone();
        let result = tauri::async_runtime::spawn_blocking(move || Vault::unlock(path, &password))
            .await
            .map_err(|_| AppError::INTERNAL)?;
        match result {
            Ok(vault) => {
                *failures = 0;
                *self.shared.lock()? = Some(vault);
                self.touch();
                Ok(())
            }
            Err(error) => {
                *failures = failures.saturating_add(1);
                self.note_failed_attempt();
                tracing::info!(failures = *failures, "échec du déverrouillage");
                Err(error.into())
            }
        }
    }

    /// Exporte une sauvegarde chiffrée (VLT-06). Le refus d'une phrase de passe qui ouvre le
    /// coffre révèle si elle **est** le mot de passe maître : chaque export compte donc comme une
    /// tentative et partage le compteur et le délai progressif du déverrouillage (SECURITE.md
    /// §3.4), remis à zéro par le prochain déverrouillage réussi.
    pub async fn export_backup(&self, passphrase: SecretString) -> Result<Vec<u8>, AppError> {
        let mut failures = self.attempts.lock().await;
        self.wait_before_attempt(*failures).await;
        *failures = failures.saturating_add(1);
        let shared = self.shared.clone();
        let result = tauri::async_runtime::spawn_blocking(move || {
            let guard = shared.lock()?;
            let vault = guard.as_ref().ok_or(AppError::VAULT_LOCKED)?;
            vault.export_backup(&passphrase).map_err(AppError::from)
        })
        .await;
        // Daté après la dérivation, comme les autres chemins : deux essais restent séparés du
        // délai **plus** la durée d'Argon2.
        self.note_failed_attempt();
        result.map_err(|_| AppError::INTERNAL)?
    }

    /// Verrouille : le coffre déchiffré est détruit (DEK et secrets effacés). Renvoie `true`
    /// s'il était déverrouillé.
    pub fn lock(&self, reason: LockReason) -> bool {
        let taken = match self.shared.vault.lock() {
            Ok(mut vault) => vault.take(),
            // Un mutex empoisonné ne doit pas empêcher le verrouillage : on récupère la valeur.
            Err(poisoned) => poisoned.into_inner().take(),
        };
        let was_unlocked = taken.is_some();
        drop(taken);
        if was_unlocked {
            tracing::info!(?reason, "coffre verrouillé");
            if let Ok(watcher) = self.watcher.lock()
                && let Some(channel) = watcher.as_ref()
                && channel.send(VaultEventDto::Locked { reason }).is_err()
            {
                tracing::debug!("événement de verrouillage non délivré");
            }
        }
        was_unlocked
    }

    /// Lit le coffre déverrouillé.
    pub fn read<T>(&self, f: impl FnOnce(&Vault) -> Result<T, AppError>) -> Result<T, AppError> {
        let guard = self.shared.lock()?;
        let vault = guard.as_ref().ok_or(AppError::VAULT_LOCKED)?;
        f(vault)
    }

    /// Modifie les données et sauvegarde (rien ne change en cas d'échec), hors du fil appelant :
    /// le chiffrement et l'écriture atomique (`fsync`, copie `.bak`) ne bloquent ni l'interface
    /// ni l'exécuteur async.
    pub async fn update_blocking<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut VaultData) -> Result<T, VaultError> + Send + 'static,
    ) -> Result<T, AppError> {
        let shared = self.shared.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let mut guard = shared.lock()?;
            let vault = guard.as_mut().ok_or(AppError::VAULT_LOCKED)?;
            vault.update(f).map_err(AppError::from)
        })
        .await
        .map_err(|_| AppError::INTERNAL)?
    }

    /// Change le mot de passe maître (deux dérivations Argon2id, hors de l'exécuteur async).
    /// La vérification du mot de passe actuel partage le compteur d'échecs et le délai du
    /// déverrouillage : sinon, une interface compromise pourrait s'en servir pour deviner le
    /// mot de passe maître sans ralentissement.
    pub async fn change_password(
        &self,
        current: SecretString,
        new: SecretString,
    ) -> Result<(), AppError> {
        // Ordre des verrous : `system_op` puis `attempts`, comme partout. Tenir `system_op`
        // tout du long empêche un déverrouillage par le système d'installer, pendant le
        // changement, un coffre lu avec l'ancien mot de passe.
        let _op = self.system_op.lock().await;
        let mut failures = self.attempts.lock().await;
        self.wait_before_attempt(*failures).await;
        let shared = self.shared.clone();
        let result = tauri::async_runtime::spawn_blocking(move || {
            let mut guard = shared.lock()?;
            let vault = guard.as_mut().ok_or(AppError::VAULT_LOCKED)?;
            vault
                .change_password(&current, &new)
                .map_err(AppError::from)
        })
        .await
        .map_err(|_| AppError::INTERNAL)?;
        match result {
            Err(error) if error == AppError::from(VaultError::WrongPasswordOrCorrupted) => {
                *failures = failures.saturating_add(1);
                self.note_failed_attempt();
                tracing::info!(failures = *failures, "mot de passe actuel refusé");
                Err(error)
            }
            Ok(()) => {
                *failures = 0;
                drop(failures);
                // Nouvelle DEK : l'ancienne activation est inutilisable ; on l'efface (fichier
                // et secret du système) plutôt que de la laisser traîner.
                if let Ok(protector) = self.protector() {
                    let path = self.path.clone();
                    let removed = tauri::async_runtime::spawn_blocking(move || {
                        core_sysunlock::disable(&path, protector.as_ref())
                    })
                    .await;
                    if !matches!(removed, Ok(Ok(()))) {
                        tracing::warn!("déverrouillage par le système non effacé");
                    }
                }
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    /// Note une activité de l'utilisateur (remet le minuteur à zéro).
    pub fn touch(&self) {
        if let Ok(mut last) = self.last_activity.lock() {
            *last = Activity::now();
        }
    }

    /// Vrai si le coffre est déverrouillé et inactif depuis plus que le délai configuré.
    pub fn idle_lock_due(&self, now: Activity) -> bool {
        let Ok(guard) = self.shared.vault.lock() else {
            return false;
        };
        let Some(vault) = guard.as_ref() else {
            return false;
        };
        let minutes = vault.data().settings().auto_lock_minutes;
        self.last_activity
            .lock()
            .is_ok_and(|last| idle_expired(*last, now, minutes))
    }

    /// Enregistre le destinataire des événements (remplace le précédent).
    pub fn watch(&self, channel: Channel<VaultEventDto>) -> Result<(), AppError> {
        *self.watcher.lock().map_err(|_| AppError::INTERNAL)? = Some(channel);
        Ok(())
    }
}

/// Clés d'hôte connues stockées dans le coffre (ADR à l'étape 2) : chiffrées et authentifiées,
/// donc ni lisibles ni modifiables hors de l'application.
pub struct VaultKnownHosts {
    shared: Arc<Shared>,
}

impl KnownHostsStorage for VaultKnownHosts {
    fn load(&self) -> Result<String, SshError> {
        let guard = self
            .shared
            .vault
            .lock()
            .map_err(|_| SshError::KnownHostsIo)?;
        match guard.as_ref() {
            Some(vault) => Ok(vault.data().known_hosts().to_owned()),
            None => Err(SshError::KnownHostsIo),
        }
    }

    fn store(&self, content: String) -> Result<(), SshError> {
        let mut guard = self
            .shared
            .vault
            .lock()
            .map_err(|_| SshError::KnownHostsIo)?;
        let vault = guard.as_mut().ok_or(SshError::KnownHostsIo)?;
        vault
            .update(|data| data.set_known_hosts(content))
            .map_err(|error| {
                tracing::warn!(code = error.code(), "clés d'hôte non enregistrées");
                SshError::KnownHostsIo
            })
    }
}

/// Certificats RDP acceptés (TOFU, SECURITE.md §4.3), stockés dans le coffre comme les clés
/// d'hôte SSH.
pub struct VaultRdpCertificates {
    shared: Arc<Shared>,
}

impl core_rdp::native::CertificateStore for VaultRdpCertificates {
    fn status(
        &self,
        address: &str,
        port: u16,
        sha256: &str,
    ) -> Result<core_rdp::native::CertificateStatus, core_rdp::RdpError> {
        use core_rdp::native::CertificateStatus;
        let guard = self
            .shared
            .vault
            .lock()
            .map_err(|_| core_rdp::RdpError::CertificateStoreFailed)?;
        let vault = guard
            .as_ref()
            .ok_or(core_rdp::RdpError::CertificateStoreFailed)?;
        let endpoint = core_vault::rdp_endpoint(address, port);
        Ok(match vault.data().rdp_certificate(&endpoint) {
            None => CertificateStatus::Unknown,
            Some(known) if known == sha256 => CertificateStatus::Trusted,
            Some(known) => CertificateStatus::Changed {
                expected: known.to_owned(),
            },
        })
    }

    fn trust(&self, address: &str, port: u16, sha256: &str) -> Result<(), core_rdp::RdpError> {
        let mut guard = self
            .shared
            .vault
            .lock()
            .map_err(|_| core_rdp::RdpError::CertificateStoreFailed)?;
        let vault = guard
            .as_mut()
            .ok_or(core_rdp::RdpError::CertificateStoreFailed)?;
        let endpoint = core_vault::rdp_endpoint(address, port);
        vault
            .update(|data| data.trust_rdp_certificate(&endpoint, sha256))
            .map_err(|error| {
                tracing::warn!(code = error.code(), "certificat RDP non enregistré");
                core_rdp::RdpError::CertificateStoreFailed
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remaining_delay_counts_from_the_last_failure() {
        let dir = tempfile::tempdir().unwrap();
        let state = VaultState::new(dir.path().join("vault.younji"), dir.path().join("kh"));
        // Sous le seuil : aucune attente.
        assert_eq!(state.remaining_delay(2), Duration::ZERO);
        // Aucun échec daté : le délai entier, jamais moins.
        assert_eq!(state.remaining_delay(5), Duration::from_secs(4));
        // Échec à l'instant : presque tout le délai reste.
        state.note_failed_attempt();
        let fresh = state.remaining_delay(5);
        assert!(fresh <= Duration::from_secs(4) && fresh > Duration::from_secs(3));
        // Échec daté d'il y a 10 s : le délai de 4 s est écoulé, celui de 30 s ne l'est pas.
        *state.last_failure.lock().unwrap() =
            Some(Instant::now().checked_sub(Duration::from_secs(10)).unwrap());
        assert_eq!(state.remaining_delay(5), Duration::ZERO);
        let long = state.remaining_delay(8);
        assert!(long <= Duration::from_secs(20) && long > Duration::from_secs(19));
    }

    #[tokio::test]
    async fn unlock_wait_reflects_failed_attempts() {
        let dir = tempfile::tempdir().unwrap();
        let state = VaultState::new(dir.path().join("vault.younji"), dir.path().join("kh"));
        assert_eq!(state.unlock_wait().await, Duration::ZERO);
        *state.attempts.lock().await = 3;
        state.note_failed_attempt();
        let wait = state.unlock_wait().await;
        assert!(wait > Duration::ZERO && wait <= Duration::from_secs(1));
    }

    #[test]
    fn delay_grows_after_three_failures_and_is_capped() {
        assert_eq!(unlock_delay(0), Duration::ZERO);
        assert_eq!(unlock_delay(2), Duration::ZERO);
        assert_eq!(unlock_delay(3), Duration::from_secs(1));
        assert_eq!(unlock_delay(4), Duration::from_secs(2));
        assert_eq!(unlock_delay(6), Duration::from_secs(8));
        assert_eq!(unlock_delay(8), Duration::from_secs(30));
        assert_eq!(unlock_delay(u32::MAX), Duration::from_secs(30));
    }

    fn after(start: Activity, monotonic: u64, wall: i64) -> Activity {
        let wall = if wall >= 0 {
            start.wall + Duration::from_secs(wall.unsigned_abs())
        } else {
            start.wall - Duration::from_secs(wall.unsigned_abs())
        };
        Activity {
            monotonic: start.monotonic + Duration::from_secs(monotonic),
            wall,
        }
    }

    #[test]
    fn idle_expiry_follows_the_configured_minutes() {
        let start = Activity::now();
        assert!(!idle_expired(start, after(start, 59, 59), 1));
        assert!(idle_expired(start, after(start, 60, 60), 1));
        assert!(!idle_expired(start, after(start, 14 * 60, 14 * 60), 15));
    }

    #[test]
    fn sleep_is_counted_by_the_wall_clock() {
        // Mise en veille : l'horloge monotone (Linux) n'a presque pas avancé, l'horloge murale
        // de plusieurs heures. Le coffre doit se verrouiller.
        let start = Activity::now();
        assert!(idle_expired(start, after(start, 60, 4 * 3600), 15));
    }

    #[test]
    fn a_wall_clock_going_back_never_prevents_locking() {
        let start = Activity::now();
        assert!(!idle_expired(start, after(start, 10, -3600), 1));
        assert!(idle_expired(start, after(start, 60, -3600), 1));
    }

    #[tokio::test]
    async fn locked_state_refuses_access_and_known_hosts() {
        let dir = tempfile::tempdir().unwrap();
        let state = VaultState::new(dir.path().join("vault.younji"), dir.path().join("kh"));
        assert_eq!(state.status().unwrap(), VaultStatus::Missing);
        assert!(!state.is_unlocked());
        assert_eq!(state.read(|_| Ok(())).unwrap_err(), AppError::VAULT_LOCKED);
        assert_eq!(
            state.update_blocking(|_| Ok(())).await.unwrap_err(),
            AppError::VAULT_LOCKED
        );
        let storage = state.known_hosts_storage();
        assert_eq!(storage.load(), Err(SshError::KnownHostsIo));
        assert!(!state.lock(LockReason::Manual));
        assert!(!state.idle_lock_due(Activity::now()));
    }

    #[tokio::test]
    async fn create_imports_legacy_known_hosts_then_lock_and_unlock() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("known_hosts");
        std::fs::write(&legacy, "srv.lab ssh-ed25519 AAAA\n").unwrap();
        let state = VaultState::new(dir.path().join("vault.younji"), legacy.clone());
        let password = "cheval agrafe batterie correct 42";

        assert_eq!(
            state
                .create(SecretString::from("faible"))
                .await
                .unwrap_err(),
            AppError::from(VaultError::PasswordTooShort)
        );
        state.create(SecretString::from(password)).await.unwrap();
        assert_eq!(state.status().unwrap(), VaultStatus::Unlocked);
        assert!(
            !legacy.exists(),
            "l'ancien fichier en clair doit disparaître"
        );
        let storage = state.known_hosts_storage();
        assert_eq!(storage.load().unwrap(), "srv.lab ssh-ed25519 AAAA\n");
        storage.store(String::new()).unwrap();

        assert!(state.lock(LockReason::Manual));
        assert_eq!(state.status().unwrap(), VaultStatus::Locked);
        assert_eq!(
            state
                .unlock(SecretString::from("mauvais"))
                .await
                .unwrap_err(),
            AppError::from(VaultError::WrongPasswordOrCorrupted)
        );
        state.unlock(SecretString::from(password)).await.unwrap();
        assert_eq!(storage.load().unwrap(), "");
        // Juste après une activité, pas de verrouillage automatique.
        assert!(!state.idle_lock_due(Activity::now()));
        assert!(state.idle_lock_due(after(Activity::now(), 15 * 60, 15 * 60)));

        // Un mauvais mot de passe actuel compte comme un échec de déverrouillage.
        let wrong = AppError::from(VaultError::WrongPasswordOrCorrupted);
        let new = || SecretString::from("Tq9#mZ2!vLp8@xR-nouveau");
        assert_eq!(
            state
                .change_password(SecretString::from("mauvais"), new())
                .await
                .unwrap_err(),
            wrong
        );
        assert_eq!(*state.attempts.lock().await, 1);
        state
            .change_password(SecretString::from(password), new())
            .await
            .unwrap();
        assert_eq!(*state.attempts.lock().await, 0);
    }
}

#[cfg(test)]
mod system_unlock_tests {
    use std::sync::Mutex as StdMutex;

    use core_sysunlock::Material;
    use zeroize::Zeroizing;

    use super::*;

    const PASSWORD: &str = "cheval agrafe batterie correct 42";

    /// Protecteur factice : secret en mémoire, réponse = secret ‖ défi.
    #[derive(Default)]
    struct Fake(StdMutex<Option<[u8; 32]>>);

    impl Protector for Fake {
        fn method(&self) -> SystemMethod {
            SystemMethod::SecretService
        }
        fn enroll(&self, challenge: &[u8; 32]) -> Result<Material, SysUnlockError> {
            *self.0.lock().unwrap() = Some([0x5A; 32]);
            self.respond(challenge)
        }
        fn respond(&self, challenge: &[u8; 32]) -> Result<Material, SysUnlockError> {
            let secret = self.0.lock().unwrap().ok_or(SysUnlockError::NotEnabled)?;
            let mut out = Zeroizing::new(secret.to_vec());
            out.extend_from_slice(challenge);
            Ok(out)
        }
        fn remove(&self) -> Result<(), SysUnlockError> {
            *self.0.lock().unwrap() = None;
            Ok(())
        }
    }

    async fn state(dir: &std::path::Path) -> (VaultState, Arc<Fake>) {
        let fake = Arc::new(Fake::default());
        let state = VaultState::new(dir.join("vault.younji"), dir.join("kh"))
            .with_protector(Some(fake.clone()));
        state.create(SecretString::from(PASSWORD)).await.unwrap();
        (state, fake)
    }

    #[tokio::test]
    async fn enable_requires_the_master_password_then_unlocks() {
        let dir = tempfile::tempdir().unwrap();
        let (state, fake) = state(dir.path()).await;
        assert_eq!(
            state.system_unlock_status(),
            SystemUnlockStatus {
                method: Some(SystemUnlockMethod::SecretService),
                enabled: false
            }
        );
        assert_eq!(
            state
                .enable_system_unlock(SecretString::from("mauvais mot de passe !"))
                .await
                .unwrap_err(),
            AppError::from(VaultError::WrongPasswordOrCorrupted)
        );
        assert!(fake.0.lock().unwrap().is_none());
        state
            .enable_system_unlock(SecretString::from(PASSWORD))
            .await
            .unwrap();
        assert!(state.system_unlock_status().enabled);

        state.lock(LockReason::Manual);
        state.unlock_system().await.unwrap();
        assert!(state.is_unlocked());

        state.disable_system_unlock().await.unwrap();
        assert!(!state.system_unlock_status().enabled);
        assert!(fake.0.lock().unwrap().is_none());
        state.lock(LockReason::Manual);
        assert_eq!(
            state.unlock_system().await.unwrap_err(),
            AppError::from(SysUnlockError::NotEnabled)
        );
        // Le mot de passe maître reste utilisable.
        state.unlock(SecretString::from(PASSWORD)).await.unwrap();
    }

    #[tokio::test]
    async fn system_unlock_does_not_reset_password_failures() {
        let dir = tempfile::tempdir().unwrap();
        let (state, _) = state(dir.path()).await;
        state
            .enable_system_unlock(SecretString::from(PASSWORD))
            .await
            .unwrap();
        state.lock(LockReason::Manual);
        for _ in 0..2 {
            assert!(
                state
                    .unlock(SecretString::from("mauvais mot de passe !"))
                    .await
                    .is_err()
            );
        }
        state.unlock_system().await.unwrap();
        assert_eq!(*state.attempts.lock().await, 2);
    }

    #[tokio::test]
    async fn changing_the_password_erases_the_activation() {
        let dir = tempfile::tempdir().unwrap();
        let (state, fake) = state(dir.path()).await;
        state
            .enable_system_unlock(SecretString::from(PASSWORD))
            .await
            .unwrap();
        state
            .change_password(
                SecretString::from(PASSWORD),
                SecretString::from("Tq9#mZ2!vLp8@xR-nouveau"),
            )
            .await
            .unwrap();
        assert!(!state.system_unlock_status().enabled);
        assert!(fake.0.lock().unwrap().is_none());
    }

    #[tokio::test]
    async fn locked_vault_cannot_enable_or_disable() {
        let dir = tempfile::tempdir().unwrap();
        let (state, _) = state(dir.path()).await;
        state.lock(LockReason::Manual);
        assert_eq!(
            state
                .enable_system_unlock(SecretString::from(PASSWORD))
                .await
                .unwrap_err(),
            AppError::VAULT_LOCKED
        );
        assert_eq!(
            state.disable_system_unlock().await.unwrap_err(),
            AppError::VAULT_LOCKED
        );
    }

    /// Test adversarial « accès à un secret après verrouillage » (lot 3) : un coffre
    /// déverrouillé puis verrouillé ne rend plus rien, y compris par des objets obtenus
    /// **avant** le verrouillage et gardés par d'autres composants (stockage des clés d'hôte
    /// tenu par le gestionnaire de sessions, magasin de certificats d'une session RDP).
    #[tokio::test]
    async fn nothing_is_reachable_after_locking_even_through_objects_kept_from_before() {
        use core_rdp::native::CertificateStore;

        let dir = tempfile::tempdir().unwrap();
        let (state, _) = state(dir.path()).await;
        state
            .update_blocking(|data| {
                data.set_known_hosts("srv.lab ssh-ed25519 AAAA\n".into())?;
                data.trust_rdp_certificate("win.lab:3389", &"ab".repeat(32))?;
                Ok(())
            })
            .await
            .unwrap();
        let known_hosts = state.known_hosts_storage();
        let certificates = state.rdp_certificates_storage();
        assert!(known_hosts.load().unwrap().contains("srv.lab"));

        assert!(state.lock(LockReason::Idle));
        assert_eq!(state.status().unwrap(), VaultStatus::Locked);
        assert_eq!(state.read(|_| Ok(())).unwrap_err(), AppError::VAULT_LOCKED);
        assert_eq!(
            state.update_blocking(|_| Ok(())).await.unwrap_err(),
            AppError::VAULT_LOCKED
        );
        assert_eq!(
            state
                .export_backup(SecretString::from("Une phrase de passe 2 export !"))
                .await
                .unwrap_err(),
            AppError::VAULT_LOCKED
        );
        assert_eq!(
            state
                .change_password(
                    SecretString::from(PASSWORD),
                    SecretString::from("Tq9#mZ2!vLp8@xR-nouveau")
                )
                .await
                .unwrap_err(),
            AppError::VAULT_LOCKED
        );
        // Objets obtenus avant le verrouillage : ni lecture ni écriture.
        assert_eq!(known_hosts.load(), Err(SshError::KnownHostsIo));
        assert_eq!(
            known_hosts.store("attaquant.example ssh-ed25519 AAAA\n".into()),
            Err(SshError::KnownHostsIo)
        );
        assert!(
            certificates
                .status("win.lab", 3389, &"ab".repeat(32))
                .is_err()
        );
        assert!(
            certificates
                .trust("evil.lab", 3389, &"cd".repeat(32))
                .is_err()
        );

        // Le prochain déverrouillage ne voit aucune écriture faite pendant le verrouillage.
        state.unlock(SecretString::from(PASSWORD)).await.unwrap();
        let content = known_hosts.load().unwrap();
        assert!(content.contains("srv.lab") && !content.contains("attaquant"));
        assert_eq!(
            certificates
                .status("evil.lab", 3389, &"cd".repeat(32))
                .unwrap(),
            core_rdp::native::CertificateStatus::Unknown
        );
    }
}
