//! Erreurs du déverrouillage par le système. Chaque variante correspond à un code stable,
//! traduit côté interface par la clé `errors.<code>`. Aucune ne transporte de secret.

use core_vault::VaultError;

/// Erreur du déverrouillage par le système.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SysUnlockError {
    /// Aucun mécanisme disponible : Windows Hello non configuré, aucun Secret Service.
    #[error("déverrouillage par le système indisponible")]
    Unavailable,
    /// L'utilisateur a annulé le geste demandé par le système.
    #[error("déverrouillage par le système annulé")]
    Cancelled,
    /// Le système a refusé ou échoué (appareil verrouillé, erreur interne).
    #[error("échec du déverrouillage par le système")]
    Failed,
    /// L'option n'est pas activée (ou son secret a disparu).
    #[error("déverrouillage par le système non activé")]
    NotEnabled,
    /// Lecture ou écriture du fichier `.sys` impossible.
    #[error("accès au fichier de déverrouillage impossible")]
    Io,
    /// Erreur du coffre (fichier invalide, déverrouillage périmé…).
    #[error(transparent)]
    Vault(#[from] VaultError),
}

impl SysUnlockError {
    /// Code stable, clé de traduction `errors.<code>` côté interface.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Unavailable => "sysunlock.unavailable",
            Self::Cancelled => "sysunlock.cancelled",
            Self::Failed => "sysunlock.failed",
            Self::NotEnabled => "sysunlock.not_enabled",
            Self::Io => "sysunlock.io",
            Self::Vault(error) => error.code(),
        }
    }

    /// Variantes propres à cette crate, pour vérifier que chaque code est traduit.
    pub const ALL: &'static [Self] = &[
        Self::Unavailable,
        Self::Cancelled,
        Self::Failed,
        Self::NotEnabled,
        Self::Io,
    ];
}
