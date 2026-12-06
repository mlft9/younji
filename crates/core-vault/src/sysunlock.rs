//! Déverrouillage par le système (VLT-05, étape 10, ADR-042) : la DEK est chiffrée une seconde
//! fois avec une **clé système** que seul le système d'exploitation sait reconstituer
//! (signature Windows Hello, secret du trousseau Linux). Le mot de passe maître reste valable.
//!
//! ```text
//! "YNJS" (4) | version u16 = 1 | méthode u8 | défi (32) | nonce (24) | DEK chiffrée + tag (48)
//! ```
//!
//! - **Clé système** = HKDF-SHA256(matériau fourni par le système, sel = défi,
//!   info = `younji/sysunlock/v1/<méthode>`). Le matériau n'est jamais stocké par Younji.
//! - **AAD** = en-tête de ce fichier (magie → défi) **suivi de l'en-tête du coffre** (sel
//!   compris) : le fichier ne s'applique qu'à ce coffre, et un changement de mot de passe (nouveau
//!   sel, nouvelle DEK) le rend inutilisable.
//!
//! Aucune crypto « maison » : HKDF (RFC 5869) et XChaCha20-Poly1305 des crates RustCrypto.

use hkdf::Hkdf;
use secrecy::SecretBox;
use sha2::Sha256;

use crate::VaultError;
use crate::crypto::{self, SecretKey};
use crate::format::{HEADER_LEN, KEY_LEN, NONCE_LEN, WRAPPED_DEK_LEN};

/// Magie du fichier de déverrouillage par le système.
pub const SYS_MAGIC: [u8; 4] = *b"YNJS";
/// Version du format.
pub const SYS_VERSION: u16 = 1;
/// Longueur du défi aléatoire.
pub const CHALLENGE_LEN: usize = 32;
/// Longueur de l'en-tête authentifié (magie → défi).
pub const SYS_HEADER_LEN: usize = 4 + 2 + 1 + CHALLENGE_LEN;
/// Longueur totale du fichier (avant une éventuelle protection supplémentaire du système).
pub const SYS_FILE_LEN: usize = SYS_HEADER_LEN + NONCE_LEN + WRAPPED_DEK_LEN;
/// Longueur minimale du matériau fourni par le système (une signature RSA 2048 fait 256 octets,
/// le secret du trousseau 32).
pub const MIN_MATERIAL_LEN: usize = 32;
/// Longueur maximale du matériau fourni par le système.
pub const MAX_MATERIAL_LEN: usize = 1024;

/// Façon dont le système protège la clé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemMethod {
    /// Windows : signature par une clé Windows Hello (`KeyCredentialManager`), fichier protégé
    /// en plus par DPAPI.
    WindowsHello,
    /// Linux : secret aléatoire rangé dans le Secret Service (GNOME Keyring, KWallet…).
    SecretService,
}

impl SystemMethod {
    const fn id(self) -> u8 {
        match self {
            Self::WindowsHello => 1,
            Self::SecretService => 2,
        }
    }

    fn from_id(id: u8) -> Result<Self, VaultError> {
        match id {
            1 => Ok(Self::WindowsHello),
            2 => Ok(Self::SecretService),
            _ => Err(VaultError::UnsupportedVersion),
        }
    }

    const fn info(self) -> &'static [u8] {
        match self {
            Self::WindowsHello => b"younji/sysunlock/v1/windows-hello",
            Self::SecretService => b"younji/sysunlock/v1/secret-service",
        }
    }
}

/// Contenu du fichier de déverrouillage par le système.
#[derive(Clone, PartialEq, Eq)]
pub struct SystemUnlockFile {
    /// Méthode de protection.
    pub method: SystemMethod,
    /// Défi aléatoire (signé par Windows Hello ; sel de HKDF dans tous les cas).
    pub challenge: [u8; CHALLENGE_LEN],
    nonce: [u8; NONCE_LEN],
    wrapped_dek: [u8; WRAPPED_DEK_LEN],
}

impl std::fmt::Debug for SystemUnlockFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SystemUnlockFile")
            .field("method", &self.method)
            .finish_non_exhaustive()
    }
}

impl SystemUnlockFile {
    /// Nouveau défi aléatoire, à faire traiter par le système avant [`crate::Vault::seal_dek_for_system`].
    pub fn new_challenge() -> Result<[u8; CHALLENGE_LEN], VaultError> {
        crypto::random()
    }

    fn header(method: SystemMethod, challenge: &[u8; CHALLENGE_LEN]) -> [u8; SYS_HEADER_LEN] {
        let mut out = [0u8; SYS_HEADER_LEN];
        out[..4].copy_from_slice(&SYS_MAGIC);
        out[4..6].copy_from_slice(&SYS_VERSION.to_le_bytes());
        out[6] = method.id();
        out[7..].copy_from_slice(challenge);
        out
    }

    fn aad(&self, vault_header: &[u8; HEADER_LEN]) -> [u8; SYS_HEADER_LEN + HEADER_LEN] {
        let mut aad = [0u8; SYS_HEADER_LEN + HEADER_LEN];
        aad[..SYS_HEADER_LEN].copy_from_slice(&Self::header(self.method, &self.challenge));
        aad[SYS_HEADER_LEN..].copy_from_slice(vault_header);
        aad
    }

    /// Sérialise le fichier.
    pub fn encode(&self) -> [u8; SYS_FILE_LEN] {
        let mut out = [0u8; SYS_FILE_LEN];
        out[..SYS_HEADER_LEN].copy_from_slice(&Self::header(self.method, &self.challenge));
        out[SYS_HEADER_LEN..SYS_HEADER_LEN + NONCE_LEN].copy_from_slice(&self.nonce);
        out[SYS_HEADER_LEN + NONCE_LEN..].copy_from_slice(&self.wrapped_dek);
        out
    }

    /// Lit et valide le fichier : taille exacte, magie, version, méthode connue.
    pub fn decode(bytes: &[u8]) -> Result<Self, VaultError> {
        if bytes.len() != SYS_FILE_LEN || bytes[..4] != SYS_MAGIC {
            return Err(VaultError::InvalidFile);
        }
        if bytes[4..6] != SYS_VERSION.to_le_bytes() {
            return Err(VaultError::UnsupportedVersion);
        }
        let method = SystemMethod::from_id(bytes[6])?;
        let mut challenge = [0u8; CHALLENGE_LEN];
        challenge.copy_from_slice(&bytes[7..SYS_HEADER_LEN]);
        let mut nonce = [0u8; NONCE_LEN];
        nonce.copy_from_slice(&bytes[SYS_HEADER_LEN..SYS_HEADER_LEN + NONCE_LEN]);
        let mut wrapped_dek = [0u8; WRAPPED_DEK_LEN];
        wrapped_dek.copy_from_slice(&bytes[SYS_HEADER_LEN + NONCE_LEN..]);
        Ok(Self {
            method,
            challenge,
            nonce,
            wrapped_dek,
        })
    }
}

/// Dérive la clé système du matériau fourni par le système (HKDF-SHA256).
fn system_key(
    method: SystemMethod,
    challenge: &[u8; CHALLENGE_LEN],
    material: &[u8],
) -> Result<SecretKey, VaultError> {
    if !(MIN_MATERIAL_LEN..=MAX_MATERIAL_LEN).contains(&material.len()) {
        return Err(VaultError::SystemUnlockInvalid);
    }
    let hkdf = Hkdf::<Sha256>::new(Some(challenge), material);
    let mut failed = false;
    let key = SecretBox::init_with_mut(|key: &mut [u8; KEY_LEN]| {
        failed = hkdf.expand(method.info(), key).is_err();
    });
    if failed {
        return Err(VaultError::SystemUnlockInvalid);
    }
    Ok(key)
}

/// Chiffre la DEK avec la clé système (appelé par [`crate::Vault::seal_dek_for_system`]).
pub(crate) fn seal_dek(
    dek: &SecretKey,
    vault_header: &[u8; HEADER_LEN],
    method: SystemMethod,
    challenge: [u8; CHALLENGE_LEN],
    material: &[u8],
) -> Result<SystemUnlockFile, VaultError> {
    let key = system_key(method, &challenge, material)?;
    let mut file = SystemUnlockFile {
        method,
        challenge,
        nonce: crypto::random()?,
        wrapped_dek: [0u8; WRAPPED_DEK_LEN],
    };
    file.wrapped_dek = crypto::wrap_key(&key, &file.nonce, &file.aad(vault_header), dek)?;
    Ok(file)
}

/// Déchiffre la DEK avec la clé système. Toute erreur (matériau faux, fichier altéré, autre
/// coffre, mot de passe changé depuis) donne [`VaultError::SystemUnlockInvalid`].
pub(crate) fn open_dek(
    file: &SystemUnlockFile,
    vault_header: &[u8; HEADER_LEN],
    material: &[u8],
) -> Result<SecretKey, VaultError> {
    let key = system_key(file.method, &file.challenge, material)?;
    crypto::unwrap_key(
        &key,
        &file.nonce,
        &file.aad(vault_header),
        &file.wrapped_dek,
    )
    .map_err(|_| VaultError::SystemUnlockInvalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use secrecy::ExposeSecret;

    fn same(a: &SecretKey, b: &SecretKey) -> bool {
        a.expose_secret() == b.expose_secret()
    }
    use crate::format::{Header, KdfParams, SALT_LEN};

    fn vault_header(salt: u8) -> [u8; HEADER_LEN] {
        Header {
            params: KdfParams::DEFAULT,
            salt: [salt; SALT_LEN],
        }
        .encode()
    }

    const MATERIAL: [u8; 64] = [7u8; 64];

    #[test]
    fn round_trip() {
        let dek = crypto::random_key().unwrap();
        let challenge = SystemUnlockFile::new_challenge().unwrap();
        let file = seal_dek(
            &dek,
            &vault_header(1),
            SystemMethod::SecretService,
            challenge,
            &MATERIAL,
        )
        .unwrap();
        let decoded = SystemUnlockFile::decode(&file.encode()).unwrap();
        assert_eq!(decoded, file);
        let opened = open_dek(&decoded, &vault_header(1), &MATERIAL).unwrap();
        assert!(same(&opened, &dek));
    }

    #[test]
    fn wrong_material_other_vault_or_method_are_rejected() {
        let dek = crypto::random_key().unwrap();
        let challenge = [3u8; CHALLENGE_LEN];
        let file = seal_dek(
            &dek,
            &vault_header(1),
            SystemMethod::WindowsHello,
            challenge,
            &MATERIAL,
        )
        .unwrap();
        let invalid = Err(VaultError::SystemUnlockInvalid);
        assert_eq!(
            open_dek(&file, &vault_header(1), &[8u8; 64]).map(|_| ()),
            invalid
        );
        // Autre coffre, ou même coffre après changement de mot de passe (nouveau sel).
        assert_eq!(
            open_dek(&file, &vault_header(2), &MATERIAL).map(|_| ()),
            invalid
        );
        // Méthode modifiée dans le fichier : autre info HKDF et autre AAD.
        let mut bytes = file.encode();
        bytes[6] = SystemMethod::SecretService.id();
        let tampered = SystemUnlockFile::decode(&bytes).unwrap();
        assert_eq!(
            open_dek(&tampered, &vault_header(1), &MATERIAL).map(|_| ()),
            invalid
        );
    }

    #[test]
    fn any_modified_byte_is_rejected() {
        let dek = crypto::random_key().unwrap();
        let file = seal_dek(
            &dek,
            &vault_header(1),
            SystemMethod::SecretService,
            [5u8; CHALLENGE_LEN],
            &MATERIAL,
        )
        .unwrap();
        let bytes = file.encode();
        for i in 0..bytes.len() {
            let mut copy = bytes;
            copy[i] ^= 0x01;
            let ok = SystemUnlockFile::decode(&copy)
                .and_then(|f| open_dek(&f, &vault_header(1), &MATERIAL))
                .is_ok();
            assert!(!ok, "octet {i} modifié accepté");
        }
    }

    #[test]
    fn decode_checks_structure() {
        assert_eq!(
            SystemUnlockFile::decode(&[0u8; 10]).err(),
            Some(VaultError::InvalidFile)
        );
        let dek = crypto::random_key().unwrap();
        let file = seal_dek(
            &dek,
            &vault_header(1),
            SystemMethod::SecretService,
            [5u8; CHALLENGE_LEN],
            &MATERIAL,
        )
        .unwrap();
        let mut bytes = file.encode().to_vec();
        bytes.push(0);
        assert_eq!(
            SystemUnlockFile::decode(&bytes).err(),
            Some(VaultError::InvalidFile)
        );
        let mut bytes = file.encode();
        bytes[4] = 2;
        assert_eq!(
            SystemUnlockFile::decode(&bytes).err(),
            Some(VaultError::UnsupportedVersion)
        );
        let mut bytes = file.encode();
        bytes[6] = 9;
        assert_eq!(
            SystemUnlockFile::decode(&bytes).err(),
            Some(VaultError::UnsupportedVersion)
        );
    }

    #[test]
    fn material_length_is_bounded() {
        let dek = crypto::random_key().unwrap();
        for len in [0, MIN_MATERIAL_LEN - 1, MAX_MATERIAL_LEN + 1] {
            let material = vec![1u8; len];
            assert_eq!(
                seal_dek(
                    &dek,
                    &vault_header(1),
                    SystemMethod::SecretService,
                    [0u8; CHALLENGE_LEN],
                    &material
                )
                .err(),
                Some(VaultError::SystemUnlockInvalid)
            );
        }
    }

    #[test]
    fn key_derivation_is_deterministic_and_separated() {
        let c = [9u8; CHALLENGE_LEN];
        let a = system_key(SystemMethod::SecretService, &c, &MATERIAL).unwrap();
        let b = system_key(SystemMethod::SecretService, &c, &MATERIAL).unwrap();
        let other_method = system_key(SystemMethod::WindowsHello, &c, &MATERIAL).unwrap();
        let other_challenge = system_key(
            SystemMethod::SecretService,
            &[1u8; CHALLENGE_LEN],
            &MATERIAL,
        )
        .unwrap();
        assert!(same(&a, &b));
        assert!(!same(&a, &other_method));
        assert!(!same(&a, &other_challenge));
        // Vecteur de référence : HKDF-SHA256 recalculé directement.
        let mut expected = [0u8; KEY_LEN];
        Hkdf::<Sha256>::new(Some(&c), &MATERIAL)
            .expand(b"younji/sysunlock/v1/secret-service", &mut expected)
            .unwrap();
        assert_eq!(a.expose_secret(), &expected);
    }

    #[test]
    fn debug_shows_no_key_material() {
        let dek = crypto::random_key().unwrap();
        let file = seal_dek(
            &dek,
            &vault_header(1),
            SystemMethod::SecretService,
            [5u8; CHALLENGE_LEN],
            &MATERIAL,
        )
        .unwrap();
        let text = format!("{file:?}");
        assert!(!text.contains("challenge") && !text.contains("wrapped"));
    }
}
