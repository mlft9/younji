//! Linux : secret aléatoire rangé dans le Secret Service (GNOME Keyring, KWallet…), via
//! l'écosystème `keyring` v4 et une session D-Bus chiffrée (`crypto-rust`).
//!
//! Limite (SECURITE.md §3.8) : le Secret Service ne distingue pas les applications. Une fois la
//! session ouverte (trousseau déverrouillé), tout programme de l'utilisateur peut lire ce
//! secret ; il ne sert cependant à rien sans le fichier `.sys`, et inversement.

use std::sync::Arc;

use dbus_secret_service_keyring_store::Store;
use keyring_core::{CredentialStore, Entry, Error};
use zeroize::Zeroizing;

use crate::{Material, Protector, SysUnlockError};
use core_vault::sysunlock::SystemMethod;

/// Service et compte de l'entrée du trousseau (non secrets, visibles dans Seahorse).
const SERVICE: &str = "Younji";
const ACCOUNT: &str = "deverrouillage-du-coffre";
/// Longueur du secret.
const SECRET_LEN: usize = 32;

/// Protecteur Secret Service.
pub struct SecretService;

fn map(error: &Error) -> SysUnlockError {
    match error {
        Error::NoEntry => SysUnlockError::NotEnabled,
        Error::NoStorageAccess(_) | Error::NoDefaultStore => SysUnlockError::Unavailable,
        _ => {
            // Le détail peut citer des attributs de l'entrée, jamais le secret.
            tracing::warn!("erreur du Secret Service");
            SysUnlockError::Failed
        }
    }
}

fn entry() -> Result<Entry, SysUnlockError> {
    let store: Arc<CredentialStore> = Store::new().map_err(|error| {
        tracing::info!(%error, "Secret Service indisponible");
        SysUnlockError::Unavailable
    })?;
    Entry::new_in_store(&store, SERVICE, ACCOUNT).map_err(|e| map(&e))
}

impl Protector for SecretService {
    fn method(&self) -> SystemMethod {
        SystemMethod::SecretService
    }

    fn enroll(&self, challenge: &[u8; 32]) -> Result<Material, SysUnlockError> {
        let _ = challenge;
        let secret = Zeroizing::new(
            core_vault::crypto::random::<SECRET_LEN>().map_err(SysUnlockError::Vault)?,
        );
        entry()?.set_secret(&*secret).map_err(|e| map(&e))?;
        Ok(Zeroizing::new(secret.to_vec()))
    }

    fn respond(&self, challenge: &[u8; 32]) -> Result<Material, SysUnlockError> {
        let _ = challenge;
        let secret = Zeroizing::new(entry()?.get_secret().map_err(|e| map(&e))?);
        Ok(secret)
    }

    fn remove(&self) -> Result<(), SysUnlockError> {
        match entry()?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(error) => Err(map(&error)),
        }
    }
}
