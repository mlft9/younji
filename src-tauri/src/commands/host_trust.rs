//! Confirmation native d'une clé d'hôte inconnue avant d'y envoyer des secrets du coffre
//! (menace M4, ADR-061, SECURITE.md §4), en SSH comme pour le RDP intégré.
//!
//! Une interface compromise peut, sans lire aucun secret, choisir l'adresse d'un hôte du carnet
//! (ou créer un hôte qui réutilise une identité), lancer la connexion, puis accepter elle-même
//! la clé inconnue du serveur : le cœur enverrait alors le mot de passe enregistré à ce
//! serveur. Pour une session qui utilise des secrets du coffre, l'accord de l'interface ne
//! suffit donc plus : il déclenche une confirmation affichée par le cœur, hors WebView, qui
//! montre l'hôte et l'empreinte réellement présentée par le serveur. Mêmes règles que pour les
//! liens (ADR-051) : bouton par défaut qui refuse, accord trop rapide refusé, une seule
//! confirmation à la fois, pause croissante après un refus.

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
                "Première connexion à ce serveur RDP. Younji va s'y authentifier avec le mot \
                 de passe enregistré dans le coffre.\n\nSi vous n'êtes pas à l'origine de \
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
                "First connection to this RDP server. Younji is about to sign in with the \
                 password stored in the vault.\n\nIf you did not start this connection, or if \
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
                "Première connexion à ce serveur. Younji va lui envoyer un mot de passe ou une \
                 clé enregistrés dans le coffre.\n\nSi vous n'êtes pas à l'origine de cette \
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
                "First connection to this server. Younji is about to send it a password or a \
                 key stored in the vault.\n\nIf you did not start this connection, or if you do \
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

/// Décision finale sur une clé inconnue. Sans garde (aucun secret du coffre en jeu), la
/// décision de l'interface fait foi, comme avant. Avec une garde, seul un accord donné dans la
/// confirmation native, après le délai de lecture, accepte la clé. Un refus de l'interface
/// n'affiche rien.
pub async fn decide(
    accept: bool,
    trust: Option<&NativeTrust>,
    kind: ServerKind,
    language: DialogLanguage,
    app: &AppHandle,
    window: &WebviewWindow,
    gate: &HostKeyGate,
) -> Result<bool, AppError> {
    let Some(trust) = trust else {
        return Ok(accept);
    };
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
