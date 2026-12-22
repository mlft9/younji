//! Confirmation native de toute clé d'hôte SSH ou certificat RDP inconnu (menace M4,
//! ADR-061, SECURITE.md §4).
//!
//! Une interface compromise peut, sans lire aucun secret, choisir l'adresse d'un hôte du carnet
//! (ou créer un hôte qui réutilise une identité), lancer la connexion, puis accepter elle-même
//! la clé inconnue du serveur : le cœur enverrait alors le mot de passe enregistré à ce
//! serveur. Une clé acceptée par une autre session (connexion rapide, mot de passe saisi) est
//! enregistrée et vaut ensuite pour toutes les connexions : la garde porte donc sur **toute**
//! acceptation. L'accord de l'interface ne fait que déclencher une confirmation affichée par
//! le cœur, hors WebView, qui montre l'hôte et l'empreinte réellement présentée par le serveur.
//! Mêmes règles que pour les liens (ADR-051) : bouton par défaut qui refuse, accord trop rapide
//! refusé, une seule confirmation à la fois, pause croissante après un refus.

use std::time::Instant;

use core_ssh::known_hosts::KeyInfo;
use tauri::{AppHandle, WebviewWindow};

use crate::commands::url::{ConfirmText, DialogLanguage, LinkGate, ask, verdict};
use crate::error::AppError;
use crate::state::NativeTrust;

/// Garde des confirmations de clé d'hôte (distincte de celle des liens).
#[derive(Debug, Default)]
pub struct HostKeyGate(LinkGate);

/// Protocole du serveur : choisit la façon de décrire sa clé dans la confirmation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerKind {
    /// Clé d'hôte SSH (`KeyInfo` : algorithme et empreinte `SHA256:…`).
    Ssh,
    /// Certificat TLS d'un serveur RDP (empreinte SHA-256 en hexadécimal, ADR-045).
    Rdp,
}

/// Texte de la confirmation. N'y figurent que l'hôte normalisé par `core-ssh` (ASCII, validé)
/// et l'algorithme et l'empreinte calculés par le cœur à partir de la clé du serveur.
pub fn confirm_text(
    language: DialogLanguage,
    kind: ServerKind,
    host_pattern: &str,
    key: &KeyInfo,
) -> ConfirmText {
    match (language, kind) {
        (DialogLanguage::Fr, ServerKind::Rdp) => ConfirmText {
            title: "Faire confiance à ce serveur ?",
            message: format!(
                "Première connexion à ce serveur RDP. Une fois son certificat accepté, Younji \
                 lui fera confiance pour toutes les connexions suivantes, y compris avec le \
                 mot de passe enregistré dans le coffre.\n\nSi vous n'êtes pas à l'origine de \
                 cette connexion, ou si l'adresse ne vous dit rien, refusez.\n\nServeur : {}\n\n\
                 Empreinte SHA-256 du certificat :\n{}\n\nComparez-la avec celle du serveur \
                 avant d'accepter.",
                host_pattern, key.fingerprint
            ),
            decline: "Refuser",
            open: "Faire confiance et se connecter",
            close: "Fermer",
        },
        (DialogLanguage::En, ServerKind::Rdp) => ConfirmText {
            title: "Trust this server?",
            message: format!(
                "First connection to this RDP server. Once its certificate is accepted, \
                 Younji will trust it for every later connection, including with the password \
                 stored in the vault.\n\nIf you did not start this connection, or if \
                 you do not recognize the address, decline.\n\nServer: {}\n\nCertificate \
                 SHA-256 fingerprint:\n{}\n\nCompare it with the server's before you accept.",
                host_pattern, key.fingerprint
            ),
            decline: "Decline",
            open: "Trust and connect",
            close: "Close",
        },
        (DialogLanguage::Fr, ServerKind::Ssh) => ConfirmText {
            title: "Faire confiance à ce serveur ?",
            message: format!(
                "Première connexion à ce serveur. Une fois sa clé acceptée, Younji lui fera \
                 confiance pour toutes les connexions suivantes, y compris avec les mots de \
                 passe et les clés enregistrés dans le coffre.\n\nSi vous n'êtes pas à l'origine de cette \
                 connexion, ou si l'adresse ne vous dit rien, refusez.\n\nServeur : {}\n\n\
                 Empreinte de la clé ({}) :\n{}\n\nComparez-la avec celle du serveur \
                 (ssh-keygen -lf) avant d'accepter.",
                host_pattern, key.algorithm, key.fingerprint
            ),
            decline: "Refuser",
            open: "Faire confiance et se connecter",
            close: "Fermer",
        },
        (DialogLanguage::En, ServerKind::Ssh) => ConfirmText {
            title: "Trust this server?",
            message: format!(
                "First connection to this server. Once its key is accepted, Younji will trust \
                 it for every later connection, including with the passwords and keys stored \
                 in the vault.\n\nIf you did not start this connection, or if you do \
                 not recognize the address, decline.\n\nServer: {}\n\nKey fingerprint ({}):\n\
                 {}\n\nCompare it with the server's (ssh-keygen -lf) before you accept.",
                host_pattern, key.algorithm, key.fingerprint
            ),
            decline: "Decline",
            open: "Trust and connect",
            close: "Close",
        },
    }
}

/// Décision finale sur une clé inconnue : seul un accord donné dans la confirmation native,
/// après le délai de lecture, accepte la clé. Un refus de l'interface n'affiche rien.
pub async fn decide(
    accept: bool,
    trust: &NativeTrust,
    kind: ServerKind,
    language: DialogLanguage,
    app: &AppHandle,
    window: &WebviewWindow,
    gate: &HostKeyGate,
) -> Result<bool, AppError> {
    if !accept {
        return Ok(false);
    }
    let mut ticket = gate
        .0
        .begin_or(Instant::now(), AppError::HOST_KEY_CONFIRM_BUSY)?;
    // Aucune clé inconnue en attente (décision en double, ou avant l'événement) : refus.
    let Some(key) = trust.take() else {
        return Ok(false);
    };
    let text = confirm_text(language, kind, trust.host_pattern(), &key);
    let shown_at = Instant::now();
    let pressed = ask(app, window, &text).await?;
    if !verdict(pressed, shown_at.elapsed()) {
        if pressed {
            tracing::info!("clé d'hôte confirmée trop vite : refusée");
        }
        return Ok(false);
    }
    ticket.accepted();
    Ok(true)
}

/// Texte de la confirmation avant de confier le mot de passe du coffre au client RDP du
/// système, qui ne connaît pas les empreintes vérifiées par Younji. `endpoint` vient de `RdpTarget`
/// (validé).
pub fn launch_text(language: DialogLanguage, endpoint: &str) -> ConfirmText {
    match language {
        DialogLanguage::Fr => ConfirmText {
            title: "Envoyer le mot de passe enregistré ?",
            message: format!(
                "Younji va transmettre le mot de passe enregistré dans le coffre au client RDP \
                 du système pour se connecter à ce serveur. Ce client ne connaît pas les \
                 certificats vérifiés par Younji : il acceptera seul celui du serveur s'il le \
                 voit pour la première fois.\n\n\
                 Si vous n'êtes pas à l'origine de cette connexion, ou si l'adresse ne vous dit \
                 rien, refusez.\n\nServeur : {endpoint}"
            ),
            decline: "Refuser",
            open: "Se connecter avec le mot de passe",
            close: "Fermer",
        },
        DialogLanguage::En => ConfirmText {
            title: "Send the stored password?",
            message: format!(
                "Younji is about to pass the password stored in the vault to the system RDP \
                 client to connect to this server. That client does not know the certificates \
                 verified by Younji: it accepts the server's certificate on its own the first \
                 time it sees it.\n\nIf you did not \
                 start this connection, or if you do not recognize the address, decline.\n\n\
                 Server: {endpoint}"
            ),
            decline: "Decline",
            open: "Connect with the password",
            close: "Close",
        },
    }
}

/// Confirmation native avant un lancement du client RDP du système avec le mot de passe du
/// coffre (ADR-061). Vrai seulement pour un accord donné après le délai de lecture.
pub async fn confirm_launch(
    endpoint: &str,
    language: DialogLanguage,
    app: &AppHandle,
    window: &WebviewWindow,
    gate: &HostKeyGate,
) -> Result<bool, AppError> {
    let mut ticket = gate
        .0
        .begin_or(Instant::now(), AppError::HOST_KEY_CONFIRM_BUSY)?;
    let text = launch_text(language, endpoint);
    let shown_at = Instant::now();
    let pressed = ask(app, window, &text).await?;
    if !verdict(pressed, shown_at.elapsed()) {
        if pressed {
            tracing::info!("lancement RDP confirmé trop vite : refusé");
        }
        return Ok(false);
    }
    ticket.accepted();
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> KeyInfo {
        KeyInfo {
            algorithm: "ssh-ed25519".into(),
            fingerprint: "SHA256:abc".into(),
        }
    }

    #[test]
    fn text_shows_the_host_and_the_real_fingerprint() {
        for language in [DialogLanguage::Fr, DialogLanguage::En] {
            let text = confirm_text(language, ServerKind::Ssh, "[srv.lab]:2222", &key());
            assert!(text.message.contains("[srv.lab]:2222"));
            assert!(text.message.contains("ssh-ed25519"));
            assert!(text.message.contains("SHA256:abc"));
            let text = confirm_text(language, ServerKind::Rdp, "rdp.lab:3389", &key());
            assert!(text.message.contains("rdp.lab:3389"));
            assert!(text.message.contains("SHA256:abc"));
            assert!(!text.message.contains("ssh-keygen"));
            // Le bouton par défaut refuse, et aucun libellé ne se confond avec l'accord.
            assert_ne!(text.decline, text.open);
            assert_ne!(text.close, text.open);
        }
    }

    #[test]
    fn launch_text_shows_the_server() {
        for language in [DialogLanguage::Fr, DialogLanguage::En] {
            let text = launch_text(language, "win.lab:3389");
            assert!(text.message.contains("win.lab:3389"));
            assert_ne!(text.decline, text.open);
            assert_ne!(text.close, text.open);
        }
    }

    #[test]
    fn the_pending_key_is_used_once() {
        let trust = NativeTrust::new("srv.lab".into());
        assert_eq!(trust.take(), None);
        trust.record(key());
        assert_eq!(trust.take(), Some(key()));
        assert_eq!(trust.take(), None);
    }

    #[test]
    fn the_gate_reports_its_own_busy_code() {
        let gate = HostKeyGate::default();
        let _ticket = gate
            .0
            .begin_or(Instant::now(), AppError::HOST_KEY_CONFIRM_BUSY)
            .unwrap();
        assert_eq!(
            gate.0
                .begin_or(Instant::now(), AppError::HOST_KEY_CONFIRM_BUSY)
                .unwrap_err(),
            AppError::HOST_KEY_CONFIRM_BUSY
        );
    }
}
