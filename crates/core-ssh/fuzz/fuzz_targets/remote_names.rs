//! Fuzzing des chemins et noms de fichiers venant d'un serveur SFTP (SECURITE.md §4.2).
//!
//! Propriétés de sécurité vérifiées : un chemin accepté est absolu, normalisé (ni `.`, ni
//! `..`, ni `//`), borné et sans NUL ni retour à la ligne ; un nom accepté pour une écriture
//! locale ne permet ni de sortir du dossier choisi, ni de viser un fichier spécial de Windows,
//! ni de déguiser son extension.
#![no_main]

use core_ssh::sftp::RemotePath;
use core_ssh::sftp::names::{MAX_NAME_LEN, MAX_REMOTE_PATH, check_local_name};
use libfuzzer_sys::fuzz_target;

const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "COM0", "COM1", "COM2", "COM3", "COM4",
    "COM5", "COM6", "COM7", "COM8", "COM9", "LPT0", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6",
    "LPT7", "LPT8", "LPT9", "COM¹", "COM²", "COM³", "LPT¹", "LPT²", "LPT³",
];

/// `parsed` : chemin venu de l'interface ou d'OSC 7, sans retour à la ligne. Un chemin
/// construit par `join` à partir d'un listage peut en contenir (nom de fichier Unix valide) ;
/// il n'est jamais écrit localement sans `check_local_name`.
fn check_path(path: &RemotePath, parsed: bool) {
    let s = path.as_str();
    assert!(s.starts_with('/'), "chemin relatif : {s:?}");
    assert!(s.len() <= MAX_REMOTE_PATH, "chemin trop long");
    assert!(!s.contains('\0'), "caractère NUL");
    assert!(!parsed || !s.contains(['\n', '\r']), "retour à la ligne");
    if !path.is_root() {
        assert!(!s.ends_with('/'), "« / » final");
        for part in s[1..].split('/') {
            assert!(
                !part.is_empty() && part != "." && part != "..",
                "composant non normalisé dans {s:?}"
            );
        }
    }
}

fuzz_target!(|data: &[u8]| {
    // Premier octet : longueur du chemin ; le reste est le nom. Le chemin peut ainsi contenir
    // des octets nuls, que `parse` doit refuser.
    let Some((&len, rest)) = data.split_first() else {
        return;
    };
    let (raw_path, name) = rest.split_at(usize::from(len).min(rest.len()));
    let (raw_path, name) = (
        String::from_utf8_lossy(raw_path),
        String::from_utf8_lossy(name),
    );
    let (raw_path, name) = (raw_path.as_ref(), name.as_ref());

    if let Ok(path) = RemotePath::parse(raw_path) {
        check_path(&path, true);
        // Normaliser deux fois ne change rien.
        assert_eq!(RemotePath::parse(path.as_str()).ok().as_ref(), Some(&path));
        if let Some(parent) = path.parent() {
            check_path(&parent, true);
            assert!(
                path.as_str().starts_with(parent.as_str()),
                "parent incohérent"
            );
        }
        if let Ok(child) = path.join(name) {
            check_path(&child, false);
            assert_eq!(
                child.parent().as_ref(),
                Some(&path),
                "élément hors du dossier"
            );
            assert_eq!(child.file_name(), Some(name));
        }
    }

    if check_local_name(name).is_ok() {
        assert!(!name.is_empty() && name.len() <= MAX_NAME_LEN);
        assert!(name != "." && name != "..");
        assert!(!name.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*']));
        assert!(!name.ends_with(['.', ' ']), "point ou espace final");
        assert!(!name.chars().any(char::is_control), "caractère de contrôle");
        let stem = name.split('.').next().unwrap_or_default().trim_end();
        assert!(
            !RESERVED.iter().any(|r| r.eq_ignore_ascii_case(stem)),
            "nom réservé de Windows : {name:?}"
        );
    }
});
