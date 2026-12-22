//! Fuzzing du décodage des messages échangés avec le moteur RDP (ADR-044).
//!
//! Le moteur parle à un serveur RDP non fiable : s'il est compromis, ses messages deviennent
//! hostiles et `EngineMessage::decode` est la frontière de confiance de Younji. Propriétés
//! vérifiées : aucune panique ; un message accepté respecte ses bornes (bureau, région
//! d'image cohérente, presse-papiers, événements) ; le décodage est **canonique** (le message
//! réencodé redonne exactement les mêmes octets), donc deux lectures ne peuvent pas diverger.
#![no_main]

use libfuzzer_sys::fuzz_target;
use rdp_protocol::{
    DESKTOP_RANGE, EngineMessage, HostMessage, MAX_CLIPBOARD_LEN, MAX_FIELD_LEN, MAX_INPUT_EVENTS,
    MAX_MESSAGE_LEN, MAX_PASSWORD_LEN, body_len,
};

fn check_engine(message: &EngineMessage) {
    match message {
        EngineMessage::Connected { width, height } => {
            assert!(DESKTOP_RANGE.contains(width) && DESKTOP_RANGE.contains(height));
        }
        EngineMessage::Frame {
            width,
            height,
            rgba,
            ..
        } => {
            assert!(*width > 0 && *height > 0, "région vide");
            assert_eq!(
                rgba.len(),
                usize::from(*width) * usize::from(*height) * 4,
                "taille des pixels incohérente"
            );
        }
        EngineMessage::ClipboardText(text) => assert!(text.0.len() <= MAX_CLIPBOARD_LEN),
        EngineMessage::Stage(_) | EngineMessage::Certificate(_) | EngineMessage::Ended(_) => {}
    }
}

fn check_host(message: &HostMessage) {
    match message {
        HostMessage::Start(p) => {
            for field in [&p.address, &p.username, &p.domain] {
                assert!(field.len() <= MAX_FIELD_LEN);
                assert!(
                    !field.chars().any(char::is_control),
                    "caractère de contrôle"
                );
            }
            assert!(p.password.len() <= MAX_PASSWORD_LEN);
            assert!(!p.address.is_empty() && !p.username.is_empty() && p.port != 0);
            assert!(DESKTOP_RANGE.contains(&p.width) && DESKTOP_RANGE.contains(&p.height));
        }
        HostMessage::Input(events) => {
            assert!(!events.is_empty() && events.len() <= MAX_INPUT_EVENTS);
            assert!(
                events.iter().all(|e| e.check().is_ok()),
                "événement hors bornes"
            );
        }
        HostMessage::Resize { width, height } => {
            assert!(DESKTOP_RANGE.contains(width) && DESKTOP_RANGE.contains(height));
        }
        HostMessage::ClipboardText(text) => assert!(text.0.len() <= MAX_CLIPBOARD_LEN),
        HostMessage::CertificateAnswer(_) | HostMessage::Close => {}
    }
}

fn check_encoding(encoded: &[u8], body: &[u8]) {
    assert_eq!(&encoded[4..], body, "décodage non canonique");
    let prefix: [u8; 4] = encoded[..4].try_into().unwrap_or_default();
    assert_eq!(
        body_len(prefix).ok(),
        Some(body.len()),
        "préfixe incohérent"
    );
}

fuzz_target!(|data: &[u8]| {
    // Préfixe de longueur : jamais au-delà de la limite.
    if let Some(prefix) = data.get(..4).and_then(|p| <[u8; 4]>::try_from(p).ok())
        && let Ok(len) = body_len(prefix)
    {
        assert!(len <= MAX_MESSAGE_LEN);
    }
    let Some((&selector, body)) = data.split_first() else {
        return;
    };
    if selector & 1 == 0 {
        if let Ok(message) = EngineMessage::decode(body) {
            check_engine(&message);
            check_encoding(&message.encode(), body);
        }
    } else if let Ok(message) = HostMessage::decode(body) {
        check_host(&message);
        check_encoding(&message.encode(), body);
    }
});
