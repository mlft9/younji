//! Banc de test « coupure pendant une sauvegarde » pour le lab (plan de tests adversariaux,
//! lot 2). Jamais embarqué dans l'application : `cargo run -p core-vault --example power_cut`.
//!
//! - `power_cut write <dossier>` crée un coffre de test (s'il n'existe pas) puis le modifie en
//!   boucle. Après chaque sauvegarde **confirmée** (`update` a rendu `Ok`, donc `fsync` fait),
//!   le numéro atteint est ajouté au journal `acquittes.log` et synchronisé sur disque.
//! - `power_cut check <dossier>` est lancé après la coupure. Il ouvre le coffre (ou, à défaut,
//!   sa copie `.bak`) et compare son compteur au dernier numéro acquitté. Échec si le coffre
//!   et sa copie sont illisibles, ou si une sauvegarde acquittée a été perdue.
//!
//! Le mot de passe du coffre de test vient de `YOUNJI_TEST_VAULT_PASSWORD` : un mot de passe
//! dédié au lab, jamais celui d'un vrai coffre. Rien n'est journalisé hormis des compteurs.

use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use core_vault::{Vault, VaultData, VaultError, backup_path};
use secrecy::SecretString;

const VAULT_FILE: &str = "vault.younji";
const JOURNAL_FILE: &str = "acquittes.log";
const COUNTER_PREFIX: &str = "compteur-";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let Ok(password) = std::env::var("YOUNJI_TEST_VAULT_PASSWORD") else {
        eprintln!("YOUNJI_TEST_VAULT_PASSWORD absent (mot de passe dédié au lab)");
        return ExitCode::from(2);
    };
    let password = SecretString::from(password);
    let result = match (args.get(1).map(String::as_str), args.get(2)) {
        (Some("write"), Some(dir)) => write(Path::new(dir), &password),
        (Some("check"), Some(dir)) => check(Path::new(dir), &password),
        _ => {
            eprintln!("usage : power_cut write|check <dossier>");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("ÉCHEC : {message}");
            ExitCode::FAILURE
        }
    }
}

fn vault_error(error: VaultError) -> String {
    format!("coffre : {}", error.code())
}

/// Compteur stocké dans le nom de l'unique groupe du coffre de test.
fn counter(vault: &Vault) -> u64 {
    vault
        .data()
        .groups()
        .first()
        .and_then(|g| g.name.strip_prefix(COUNTER_PREFIX))
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

fn write(dir: &Path, password: &SecretString) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(VAULT_FILE);
    let mut vault = if path.exists() {
        // Garde-fou : un coffre n'est rouvert que s'il a été créé par ce banc (journal
        // présent). Un vrai coffre ne doit jamais être modifié par erreur.
        if !dir.join(JOURNAL_FILE).exists() {
            return Err(format!(
                "{VAULT_FILE} présent sans {JOURNAL_FILE} : pas un coffre du banc, refusé"
            ));
        }
        Vault::unlock(&path, password).map_err(vault_error)?
    } else {
        let vault = Vault::create(&path, password, VaultData::default()).map_err(vault_error)?;
        fs::File::create(dir.join(JOURNAL_FILE)).map_err(|e| e.to_string())?;
        vault
    };
    let mut journal = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(JOURNAL_FILE))
        .map_err(|e| e.to_string())?;
    let mut n = counter(&vault);
    loop {
        n += 1;
        vault
            .update(|data| {
                let id = data.groups().first().map(|g| g.id);
                data.upsert_group(id, &format!("{COUNTER_PREFIX}{n}"))
                    .map(|_| ())
            })
            .map_err(vault_error)?;
        // La sauvegarde est confirmée : on l'acquitte, durablement, avant la suivante.
        writeln!(journal, "{n}").map_err(|e| e.to_string())?;
        journal.sync_all().map_err(|e| e.to_string())?;
        if n.is_multiple_of(50) {
            println!("{n} sauvegardes acquittées");
        }
    }
}

/// Dernier numéro acquitté (une ligne incomplète, coupée par la panne, est ignorée).
fn last_acknowledged(dir: &Path) -> Result<u64, String> {
    let Ok(file) = fs::File::open(dir.join(JOURNAL_FILE)) else {
        return Ok(0);
    };
    let mut last = 0;
    for line in BufReader::new(file).lines() {
        let line = line.map_err(|e| e.to_string())?;
        if let Ok(n) = line.trim().parse::<u64>() {
            last = last.max(n);
        }
    }
    Ok(last)
}

fn check(dir: &Path, password: &SecretString) -> Result<(), String> {
    let path: PathBuf = dir.join(VAULT_FILE);
    let acknowledged = last_acknowledged(dir)?;
    let (vault, source) = match Vault::unlock(&path, password) {
        Ok(vault) => (vault, "coffre"),
        Err(main) => {
            let backup = Vault::unlock(backup_path(&path), password).map_err(|b| {
                format!(
                    "coffre ({}) et copie .bak ({}) illisibles",
                    main.code(),
                    b.code()
                )
            })?;
            (backup, "copie .bak (coffre principal illisible)")
        }
    };
    let found = counter(&vault);
    println!("lu depuis : {source} ; compteur {found} ; dernier acquitté {acknowledged}");
    // Ligne lue par le script du lab pour vérifier que des sauvegardes ont bien eu lieu.
    println!("ACQUITTES={acknowledged}");
    // Le coffre peut avoir une sauvegarde d'avance sur le journal (coupure entre les deux),
    // jamais de retard : une sauvegarde acquittée doit survivre à la coupure.
    if found < acknowledged {
        return Err(format!(
            "sauvegarde acquittée perdue : compteur {found} < {acknowledged}"
        ));
    }
    if source != "coffre" {
        return Err("coffre principal illisible après la coupure".into());
    }
    Ok(())
}
