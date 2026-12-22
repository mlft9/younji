//! Commandes IPC. Chaque commande est une fonction fine : elle valide l'entrée, appelle une
//! crate métier et convertit l'erreur. Toute nouvelle commande doit être déclarée dans
//! `build.rs`, accordée dans une capability et ajoutée à la liste blanche de l'isolation.

pub mod app;
pub mod book;
pub mod host_trust;
pub mod import;
pub mod rdp;
pub mod settings;
pub mod sftp;
pub mod snippets;
pub mod ssh;
pub mod term;
pub mod update;
pub mod url;
pub mod vault;

/// Inventaire des commandes IPC face au verrouillage (tests adversariaux, lot 3).
///
/// Chaque commande est rangée dans une catégorie. Une commande ajoutée sans être classée fait
/// échouer le test : il faut alors décider ce qu'elle peut faire coffre verrouillé.
#[cfg(test)]
mod lock_inventory {
    use std::collections::BTreeSet;

    /// Utilisables coffre verrouillé : cycle du coffre lui-même, ou rien de sensible
    /// (réglages en clair, mise à jour, liens, sélection d'un fichier de clé par l'utilisateur).
    const WITHOUT_VAULT: &[&str] = &[
        "app_info",
        "settings_get",
        "settings_set",
        "app_update_check",
        "app_update_install",
        "open_external_url",
        "ssh_pick_key_file",
        "vault_status",
        "vault_create",
        "vault_unlock",
        "vault_unlock_wait",
        "vault_lock",
        "vault_touch",
        "vault_system_unlock_status",
        "vault_unlock_system",
        // Abonnement aux événements du coffre (verrouillé, déverrouillé) : sans donnée.
        "vault_watch",
    ];

    /// N'agissent que sur une session, un terminal, un client SFTP ou un dossier local déjà
    /// ouverts, désignés par identifiant. Tous sont fermés ou oubliés par `lock_everything`
    /// (ADR-026) : coffre verrouillé, l'identifiant n'existe plus.
    const SESSION_SCOPED: &[&str] = &[
        "ssh_auth_answer",
        "ssh_write",
        "ssh_resize",
        "ssh_ack",
        "ssh_host_key_decision",
        "ssh_close",
        "term_write",
        "term_resize",
        "term_ack",
        "term_close",
        "rdp_native_certificate_decision",
        // Reçoit `VaultState` seulement pour signaler l'activité (`touch`).
        "rdp_native_input",
        "rdp_native_resize",
        "rdp_native_frame_ack",
        "rdp_native_clipboard_sync",
        "rdp_native_close",
        "sftp_close",
        "sftp_home",
        "sftp_list",
        "sftp_mkdir",
        "sftp_rename",
        "sftp_remove",
        "sftp_chmod",
        "sftp_download",
        "sftp_upload",
        "sftp_transfer_cancel",
        "sftp_conflict_decision",
        "sftp_edit_close",
        "sftp_edit_force",
        "local_list",
    ];

    const SOURCES: &[&str] = &[
        include_str!("app.rs"),
        include_str!("book.rs"),
        include_str!("host_trust.rs"),
        include_str!("import.rs"),
        include_str!("rdp.rs"),
        include_str!("settings.rs"),
        include_str!("sftp.rs"),
        include_str!("snippets.rs"),
        include_str!("ssh.rs"),
        include_str!("term.rs"),
        include_str!("update.rs"),
        include_str!("url.rs"),
        include_str!("vault.rs"),
    ];

    /// Appels qui ne rendent ou ne modifient le coffre que déverrouillé (sinon `vault.locked`),
    /// ou qui vérifient eux-mêmes l'état.
    const GUARDS: &[&str] = &[
        ".read(",
        ".update_blocking(",
        ".is_unlocked()",
        ".export_backup(",
        ".change_password(",
        ".enable_system_unlock(",
        ".disable_system_unlock(",
        ".set_auto_lock(",
    ];

    /// Nom, paramètres et corps de chaque fonction marquée `#[tauri::command]`.
    fn commands() -> Vec<(String, String, String)> {
        let mut found = Vec::new();
        for source in SOURCES {
            for chunk in source.split("#[tauri::command]").skip(1) {
                let Some(start) = chunk.find("pub ") else {
                    continue;
                };
                let rest = &chunk[start..];
                let name_start = rest.find("fn ").unwrap() + 3;
                let name_end = name_start + rest[name_start..].find(['(', '<']).unwrap();
                // La signature s'arrête à la première accolade (aucune n'apparaît dans les
                // paramètres des commandes) ; le corps, à l'accolade fermante en colonne 0.
                let body_start = rest.find('{').unwrap();
                let body_end = body_start + rest[body_start..].find("\n}\n").unwrap();
                found.push((
                    rest[name_start..name_end].to_owned(),
                    rest[name_end..body_start].to_owned(),
                    rest[body_start..body_end].to_owned(),
                ));
            }
        }
        found
    }

    #[test]
    fn every_command_is_classified_and_vault_commands_check_the_lock() {
        let commands = commands();
        assert!(commands.len() > 60, "analyse des sources à revoir");
        let without: BTreeSet<_> = WITHOUT_VAULT.iter().copied().collect();
        let scoped: BTreeSet<_> = SESSION_SCOPED.iter().copied().collect();
        for (name, params, body) in &commands {
            if without.contains(name.as_str()) || scoped.contains(name.as_str()) {
                continue;
            }
            // Toute autre commande lit ou modifie le coffre : elle reçoit `VaultState` et passe
            // par un accès qui répond `vault.locked` coffre verrouillé (test
            // `nothing_is_reachable_after_locking_even_through_objects_kept_from_before`).
            // Vérification par le texte du code : elle attrape un oubli, pas un contournement.
            assert!(
                params.contains("VaultState"),
                "commande « {name} » : ni classée, ni liée au coffre"
            );
            assert!(
                GUARDS.iter().any(|guard| body.contains(guard)),
                "commande « {name} » : aucun accès au coffre qui vérifie le verrouillage"
            );
        }
        // Les listes ne citent que des commandes qui existent.
        let names: BTreeSet<_> = commands.iter().map(|(n, _, _)| n.as_str()).collect();
        for listed in without.union(&scoped) {
            assert!(names.contains(listed), "« {listed} » n'existe plus");
        }
    }
}
