//! Fichier `vault.younji.sys` : lecture bornée, écriture atomique (0600 sous Linux),
//! suppression.

use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;

use crate::SysUnlockError;

/// Taille maximale lue (le fichier fait 111 octets, quelques centaines avec DPAPI).
pub const MAX_FILE_LEN: u64 = 4096;

fn io_error(error: &io::Error) -> SysUnlockError {
    tracing::warn!(kind = ?error.kind(), "fichier de déverrouillage par le système inaccessible");
    SysUnlockError::Io
}

/// Lit le fichier s'il existe. Un fichier qui n'est pas ordinaire ou trop gros est refusé
/// avant toute allocation.
pub fn read_bounded(path: &Path) -> Result<Option<Vec<u8>>, SysUnlockError> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(io_error(&error)),
    };
    let meta = file.metadata().map_err(|e| io_error(&e))?;
    if !meta.is_file() || meta.len() > MAX_FILE_LEN {
        return Err(SysUnlockError::Vault(core_vault::VaultError::InvalidFile));
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_FILE_LEN + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| io_error(&e))?;
    if bytes.len() as u64 > MAX_FILE_LEN {
        return Err(SysUnlockError::Vault(core_vault::VaultError::InvalidFile));
    }
    Ok(Some(bytes))
}

/// Écriture atomique : fichier temporaire du même dossier (0600 sous Unix, droit par défaut de
/// `tempfile`), `fsync`, renommage par-dessus l'ancien fichier.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), SysUnlockError> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|e| io_error(&e))?;
    temp.write_all(bytes).map_err(|e| io_error(&e))?;
    temp.as_file().sync_all().map_err(|e| io_error(&e))?;
    temp.persist(path).map_err(|e| io_error(&e.error))?;
    #[cfg(unix)]
    if let Ok(handle) = fs::File::open(dir) {
        let _ = handle.sync_all();
    }
    Ok(())
}

/// Supprime le fichier (sans erreur s'il n'existe pas).
pub fn remove(path: &Path) -> Result<(), SysUnlockError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_error(&error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_or_special_files_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.younji.sys");
        assert_eq!(read_bounded(&path).unwrap(), None);
        fs::write(&path, vec![0u8; MAX_FILE_LEN as usize + 1]).unwrap();
        assert!(read_bounded(&path).is_err());
        assert!(read_bounded(dir.path()).is_err());
    }

    #[test]
    fn writes_replace_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.younji.sys");
        write_atomic(&path, b"un").unwrap();
        write_atomic(&path, b"deux").unwrap();
        assert_eq!(read_bounded(&path).unwrap().unwrap(), b"deux");
        remove(&path).unwrap();
        remove(&path).unwrap();
        assert_eq!(read_bounded(&path).unwrap(), None);
    }

    #[cfg(unix)]
    #[test]
    fn file_is_private_on_unix() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.younji.sys");
        write_atomic(&path, b"x").unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}
