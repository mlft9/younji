//! Fuzzing de la lecture de `~/.ssh/config` (IMP-01).
//!
//! Un fichier de configuration importé est une donnée non fiable. On vérifie que la lecture ne
//! panique jamais, reste bornée, et que tout ce qui sera affiché ou enregistré respecte les
//! garanties annoncées : aucune valeur vide, trop longue ou porteuse de caractères de contrôle
//! ou invisibles (ils pourraient tromper l'utilisateur dans l'interface).
#![no_main]

use core_import::parse_ssh_config_text;
use core_import::ssh_config::MAX_HOSTS;
use libfuzzer_sys::fuzz_target;

/// Même définition que `text::is_unsafe` (module privé de la crate).
fn is_unsafe(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2069}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{FEFF}'
        )
}

/// Texte affichable : nettoyé et borné (`text::display`, 256 caractères + `…`).
fn assert_displayable(text: &str) {
    assert!(
        !text.chars().any(is_unsafe),
        "caractère dangereux : {text:?}"
    );
    assert!(text.chars().count() <= 257, "texte non borné");
}

/// Valeur retenue pour la connexion (`check_value`).
fn assert_value(value: &str) {
    assert!(
        !value.is_empty() && value.len() <= 255,
        "valeur hors bornes"
    );
    assert!(
        !value.chars().any(|c| is_unsafe(c) || c.is_whitespace()),
        "valeur invalide : {value:?}"
    );
}

fuzz_target!(|data: &[u8]| {
    // OpenSSH comme Younji refusent un fichier qui n'est pas de l'UTF-8.
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let report = parse_ssh_config_text(text);

    assert!(report.hosts.len() <= MAX_HOSTS);
    for host in &report.hosts {
        assert_displayable(&host.alias);
        assert_value(&host.hostname);
        if let Some(user) = &host.user {
            assert_value(user);
        }
        assert_ne!(host.port, 0, "port 0 accepté");
        for file in &host.identity_files {
            assert_displayable(file);
        }
    }
    for skipped in &report.skipped {
        // « Host » / « Include » / « Match » suivis d'un texte nettoyé.
        assert!(!skipped.entry.chars().any(is_unsafe));
    }
});
