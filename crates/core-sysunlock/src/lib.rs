//! Déverrouillage du coffre par le système (VLT-05, étape 10, ADR-042).
//!
//! - **Windows** : une clé Windows Hello (`KeyCredentialManager`, dans le TPM quand il existe,
//!   non exportable) signe un défi aléatoire ; la signature (RSA PKCS#1 v1.5, déterministe) sert
//!   de matériau à la clé système. Le fichier `.sys` est en plus protégé par DPAPI (portée de
//!   l'utilisateur). Sans geste Windows Hello (PIN, empreinte, visage), pas de signature, donc
//!   pas de clé : ce n'est pas une simple barrière d'interface.
//! - **Linux** : un secret aléatoire de 32 octets est rangé dans le Secret Service (GNOME
//!   Keyring, KWallet), transmis par une session D-Bus chiffrée.
//!
//! Le fichier `vault.younji.sys` contient la DEK chiffrée par la clé système (format `YNJS`,
//! `core_vault::sysunlock`). Le fichier seul ne donne rien, le secret du système seul non plus.
//! Le mot de passe maître reste toujours valable.

mod error;
mod file;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

use std::path::{Path, PathBuf};

use core_vault::sysunlock::{SystemMethod, SystemUnlockFile};
use core_vault::{Vault, VaultError};
use zeroize::Zeroizing;

pub use error::SysUnlockError;

/// Réponse du système à un défi (matériau de la clé système), effacée à sa destruction.
pub type Material = Zeroizing<Vec<u8>>;

/// Protection de la clé par le système d'exploitation.
pub trait Protector: Send + Sync {
    /// Méthode utilisée (enregistrée dans le fichier `.sys`).
    fn method(&self) -> SystemMethod;

    /// Crée (ou remplace) le secret du système, puis renvoie sa réponse à `challenge`.
    /// Opération bloquante, qui peut demander un geste de l'utilisateur.
    fn enroll(&self, challenge: &[u8; 32]) -> Result<Material, SysUnlockError>;

    /// Réponse du secret existant à `challenge`. Opération bloquante, qui peut demander un
    /// geste de l'utilisateur.
    fn respond(&self, challenge: &[u8; 32]) -> Result<Material, SysUnlockError>;

    /// Supprime le secret du système (sans erreur s'il n'existe pas).
    fn remove(&self) -> Result<(), SysUnlockError>;

    /// Protection supplémentaire du fichier sur disque (DPAPI sous Windows).
    fn seal_file(&self, bytes: &[u8]) -> Result<Vec<u8>, SysUnlockError> {
        Ok(bytes.to_vec())
    }

    /// Inverse de [`Protector::seal_file`].
    fn open_file(&self, bytes: &[u8]) -> Result<Vec<u8>, SysUnlockError> {
        Ok(bytes.to_vec())
    }
}

/// Protecteur de la plateforme courante, s'il en existe un.
pub fn platform() -> Option<Box<dyn Protector>> {
    #[cfg(windows)]
    {
        Some(Box::new(windows::WindowsHello))
    }
    #[cfg(target_os = "linux")]
    {
        Some(Box::new(linux::SecretService))
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        None
    }
}

/// Chemin du fichier de déverrouillage par le système (`vault.younji.sys`).
pub fn sys_path(vault_path: &Path) -> PathBuf {
    let mut name = vault_path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".sys");
    vault_path.with_file_name(name)
}

/// Vrai si le déverrouillage par le système est activé pour ce coffre.
pub fn is_enabled(vault_path: &Path) -> bool {
    sys_path(vault_path).is_file()
}

/// Secret du système créé, en attente d'être lié à la DEK (voir [`enable`]).
pub struct Enrollment {
    method: SystemMethod,
    challenge: [u8; 32],
    material: Material,
}

impl std::fmt::Debug for Enrollment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Enrollment")
            .field("method", &self.method)
            .finish_non_exhaustive()
    }
}

/// Première moitié de l'activation : crée (ou remplace) le secret du système et obtient sa
/// réponse à un défi neuf. Bloquant, peut demander un geste de l'utilisateur : à appeler
/// **sans** tenir le verrou du coffre.
pub fn enroll(protector: &dyn Protector) -> Result<Enrollment, SysUnlockError> {
    let challenge = SystemUnlockFile::new_challenge()?;
    let material = protector.enroll(&challenge)?;
    Ok(Enrollment {
        method: protector.method(),
        challenge,
        material,
    })
}

/// Seconde moitié de l'activation : DEK chiffrée par la clé système, fichier écrit de façon
/// atomique (0600 sous Linux). Remplace une activation précédente.
pub fn enable(
    vault: &Vault,
    protector: &dyn Protector,
    enrollment: Enrollment,
) -> Result<(), SysUnlockError> {
    if enrollment.method != protector.method() {
        return Err(SysUnlockError::Failed);
    }
    let sys = vault.seal_dek_for_system(
        enrollment.method,
        enrollment.challenge,
        &enrollment.material,
    )?;
    let bytes = protector.seal_file(&sys.encode())?;
    file::write_atomic(&sys_path(vault.path()), &bytes)?;
    tracing::info!("déverrouillage par le système activé");
    Ok(())
}

/// Déverrouille le coffre par le système. Un fichier `.sys` périmé ou altéré (mot de passe
/// changé, coffre restauré, secret du système remplacé) est supprimé avec le secret du
/// système : l'option est alors désactivée et le mot de passe maître doit servir.
pub fn unlock(vault_path: &Path, protector: &dyn Protector) -> Result<Vault, SysUnlockError> {
    let path = sys_path(vault_path);
    let Some(raw) = file::read_bounded(&path)? else {
        return Err(SysUnlockError::NotEnabled);
    };
    let sys = match protector
        .open_file(&raw)
        .and_then(|bytes| Ok(SystemUnlockFile::decode(&bytes)?))
    {
        Ok(sys) if sys.method == protector.method() => sys,
        Ok(_) | Err(SysUnlockError::Vault(_)) => return Err(discard(vault_path, protector)),
        Err(error) => return Err(error),
    };
    let material = match protector.respond(&sys.challenge) {
        // Le secret du système a disparu (supprimé du trousseau, PIN Hello retiré) : l'activation
        // ne servira plus jamais ; on la supprime pour ne pas reproposer le bouton.
        Err(SysUnlockError::NotEnabled) => return Err(discard(vault_path, protector)),
        other => other?,
    };
    match Vault::unlock_with_system_key(vault_path, &sys, &material) {
        Ok(vault) => Ok(vault),
        Err(VaultError::SystemUnlockInvalid) => Err(discard(vault_path, protector)),
        Err(error) => Err(error.into()),
    }
}

/// Supprime une activation inutilisable et renvoie l'erreur à afficher.
fn discard(vault_path: &Path, protector: &dyn Protector) -> SysUnlockError {
    tracing::warn!("déverrouillage par le système périmé ou altéré : désactivé");
    if let Err(error) = disable(vault_path, protector) {
        tracing::warn!(code = error.code(), "désactivation incomplète");
    }
    SysUnlockError::Vault(VaultError::SystemUnlockInvalid)
}

/// Désactive le déverrouillage par le système : supprime le fichier `.sys` (DEK chiffrée) et le
/// secret du système. Sans erreur si l'option n'était pas active.
pub fn disable(vault_path: &Path, protector: &dyn Protector) -> Result<(), SysUnlockError> {
    let removed_file = file::remove(&sys_path(vault_path));
    let removed_secret = protector.remove();
    removed_file?;
    removed_secret?;
    tracing::info!("déverrouillage par le système désactivé");
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use core_vault::VaultData;
    use secrecy::SecretString;

    use super::*;

    const PASSWORD: &str = "cheval agrafe batterie correct 42";

    /// Protecteur factice : un secret en mémoire, qui « signe » en concaténant secret et défi.
    #[derive(Default)]
    struct Fake {
        secret: Mutex<Option<[u8; 32]>>,
        cancel: bool,
    }

    impl Fake {
        fn answer(secret: [u8; 32], challenge: &[u8; 32]) -> Material {
            let mut out = Zeroizing::new(secret.to_vec());
            out.extend_from_slice(challenge);
            out
        }
    }

    impl Protector for Fake {
        fn method(&self) -> SystemMethod {
            SystemMethod::SecretService
        }
        fn enroll(&self, challenge: &[u8; 32]) -> Result<Material, SysUnlockError> {
            let secret = [rand_byte(); 32];
            *self.secret.lock().unwrap() = Some(secret);
            Ok(Self::answer(secret, challenge))
        }
        fn respond(&self, challenge: &[u8; 32]) -> Result<Material, SysUnlockError> {
            if self.cancel {
                return Err(SysUnlockError::Cancelled);
            }
            let secret = self
                .secret
                .lock()
                .unwrap()
                .ok_or(SysUnlockError::NotEnabled)?;
            Ok(Self::answer(secret, challenge))
        }
        fn remove(&self) -> Result<(), SysUnlockError> {
            *self.secret.lock().unwrap() = None;
            Ok(())
        }
        // Protection du fichier simulée par une inversion des octets (comme DPAPI, elle doit
        // être retirée avant la lecture).
        fn seal_file(&self, bytes: &[u8]) -> Result<Vec<u8>, SysUnlockError> {
            Ok(bytes.iter().map(|b| !b).collect())
        }
        fn open_file(&self, bytes: &[u8]) -> Result<Vec<u8>, SysUnlockError> {
            Ok(bytes.iter().map(|b| !b).collect())
        }
    }

    fn rand_byte() -> u8 {
        SystemUnlockFile::new_challenge().unwrap()[0] | 1
    }

    fn vault(dir: &Path) -> Vault {
        Vault::create(
            dir.join("vault.younji"),
            &SecretString::from(PASSWORD),
            VaultData::default(),
        )
        .unwrap()
    }

    #[test]
    fn enable_unlock_disable() {
        let dir = tempfile::tempdir().unwrap();
        let vault = vault(dir.path());
        let path = vault.path().to_owned();
        let fake = Fake::default();
        assert!(!is_enabled(&path));
        assert_eq!(
            unlock(&path, &fake).err().map(|e| e.code()),
            Some("sysunlock.not_enabled")
        );

        enable(&vault, &fake, enroll(&fake).unwrap()).unwrap();
        assert!(is_enabled(&path));
        assert_eq!(sys_path(&path), dir.path().join("vault.younji.sys"));
        unlock(&path, &fake).unwrap();

        disable(&path, &fake).unwrap();
        assert!(!is_enabled(&path));
        assert!(fake.secret.lock().unwrap().is_none());
        // Désactiver deux fois ne fait pas d'erreur.
        disable(&path, &fake).unwrap();
    }

    #[test]
    fn cancelled_gesture_keeps_the_option() {
        let dir = tempfile::tempdir().unwrap();
        let vault = vault(dir.path());
        let mut fake = Fake::default();
        enable(&vault, &fake, enroll(&fake).unwrap()).unwrap();
        fake.cancel = true;
        assert_eq!(
            unlock(vault.path(), &fake).err(),
            Some(SysUnlockError::Cancelled)
        );
        assert!(is_enabled(vault.path()));
    }

    #[test]
    fn stale_activation_is_discarded_after_a_password_change() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = vault(dir.path());
        let fake = Fake::default();
        enable(&vault, &fake, enroll(&fake).unwrap()).unwrap();
        vault
            .change_password(
                &SecretString::from(PASSWORD),
                &SecretString::from("Tq9#mZ2!vLp8@xR-nouveau"),
            )
            .unwrap();
        assert_eq!(
            unlock(vault.path(), &fake).err(),
            Some(SysUnlockError::Vault(VaultError::SystemUnlockInvalid))
        );
        assert!(!is_enabled(vault.path()));
        assert!(fake.secret.lock().unwrap().is_none());
    }

    #[test]
    fn missing_system_secret_disables_the_option() {
        let dir = tempfile::tempdir().unwrap();
        let vault = vault(dir.path());
        let fake = Fake::default();
        enable(&vault, &fake, enroll(&fake).unwrap()).unwrap();
        *fake.secret.lock().unwrap() = None;
        assert_eq!(
            unlock(vault.path(), &fake).err(),
            Some(SysUnlockError::Vault(VaultError::SystemUnlockInvalid))
        );
        assert!(!is_enabled(vault.path()));
    }

    #[test]
    fn replaced_system_secret_or_tampered_file_disables_the_option() {
        let dir = tempfile::tempdir().unwrap();
        let vault = vault(dir.path());
        let fake = Fake::default();
        enable(&vault, &fake, enroll(&fake).unwrap()).unwrap();
        *fake.secret.lock().unwrap() = Some([0xAA; 32]);
        assert_eq!(
            unlock(vault.path(), &fake).err(),
            Some(SysUnlockError::Vault(VaultError::SystemUnlockInvalid))
        );
        assert!(!is_enabled(vault.path()));

        enable(&vault, &fake, enroll(&fake).unwrap()).unwrap();
        let path = sys_path(vault.path());
        let mut bytes = std::fs::read(&path).unwrap();
        bytes[0] ^= 0xFF;
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(
            unlock(vault.path(), &fake).err(),
            Some(SysUnlockError::Vault(VaultError::SystemUnlockInvalid))
        );
        assert!(!is_enabled(vault.path()));
    }

    #[test]
    fn file_on_disk_contains_no_raw_material() {
        let dir = tempfile::tempdir().unwrap();
        let vault = vault(dir.path());
        let fake = Fake::default();
        enable(&vault, &fake, enroll(&fake).unwrap()).unwrap();
        let bytes = std::fs::read(sys_path(vault.path())).unwrap();
        let secret = fake.secret.lock().unwrap().unwrap();
        assert!(!bytes.windows(32).any(|w| w == secret));
        assert_eq!(bytes.len(), core_vault::sysunlock::SYS_FILE_LEN);
    }
}
