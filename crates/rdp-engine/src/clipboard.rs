//! Presse-papiers RDP (CLIPRDR), **texte seulement** (`CF_UNICODETEXT`), borné.
//!
//! Le backend d'IronRDP est appelé pendant le traitement des PDU ; il ne peut pas répondre
//! lui-même. Il dépose donc des demandes dans une file, que la boucle de session traite
//! (comme le client de référence d'IronRDP).

use ironrdp_cliprdr::backend::CliprdrBackend;
use ironrdp_cliprdr::pdu::{
    ClipboardFormat, ClipboardFormatId, ClipboardGeneralCapabilityFlags, FileContentsRequest,
    FileContentsResponse, FormatDataRequest, FormatDataResponse, LockDataId,
};
use rdp_protocol::MAX_CLIPBOARD_LEN;
use tokio::sync::mpsc;
use zeroize::Zeroizing;

/// Demande déposée par le backend.
#[derive(Debug)]
pub enum ClipboardRequest {
    /// Le serveur demande nos formats : annoncer le texte local s'il y en a.
    AnnounceLocal,
    /// Le serveur a copié du texte : le demander.
    FetchRemoteText,
    /// Le serveur demande notre texte.
    SendLocalText,
    /// Le serveur a envoyé son texte (déjà décodé et borné).
    RemoteText(Zeroizing<String>),
}

/// Backend CLIPRDR du moteur.
#[derive(Debug)]
pub struct Backend {
    tx: mpsc::UnboundedSender<ClipboardRequest>,
}

impl Backend {
    pub fn new(tx: mpsc::UnboundedSender<ClipboardRequest>) -> Self {
        Self { tx }
    }

    fn push(&self, request: ClipboardRequest) {
        let _ = self.tx.send(request);
    }
}

/// Formats annoncés au serveur quand un texte local est proposé.
pub fn text_formats() -> [ClipboardFormat; 1] {
    [ClipboardFormat::new(ClipboardFormatId::CF_UNICODETEXT)]
}

/// Décode un texte `CF_UNICODETEXT` (UTF-16LE terminé par un NUL), borné à
/// [`MAX_CLIPBOARD_LEN`] octets UTF-8. Renvoie `None` si le texte est vide ou trop long.
pub fn decode_unicode_text(data: &[u8]) -> Option<Zeroizing<String>> {
    if data.len() > MAX_CLIPBOARD_LEN * 2 + 2 {
        return None;
    }
    let units: Zeroizing<Vec<u16>> = Zeroizing::new(
        data.as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes(*b))
            .take_while(|&u| u != 0)
            .collect(),
    );
    let text = Zeroizing::new(String::from_utf16_lossy(&units));
    (!text.is_empty() && text.len() <= MAX_CLIPBOARD_LEN).then_some(text)
}

/// Encode un texte en `CF_UNICODETEXT` (UTF-16LE terminé par un NUL).
pub fn encode_unicode_text(text: &str) -> Zeroizing<Vec<u8>> {
    let mut out = Zeroizing::new(Vec::with_capacity(text.len() * 2 + 2));
    for unit in text.encode_utf16().chain(std::iter::once(0)) {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out
}

ironrdp_core::impl_as_any!(Backend);

impl CliprdrBackend for Backend {
    fn temporary_directory(&self) -> &str {
        // Aucun transfert de fichier : jamais utilisé.
        ""
    }

    fn client_capabilities(&self) -> ClipboardGeneralCapabilityFlags {
        // Ni fichiers, ni verrouillage de données : texte simple uniquement.
        ClipboardGeneralCapabilityFlags::USE_LONG_FORMAT_NAMES
    }

    fn on_ready(&mut self) {
        self.push(ClipboardRequest::AnnounceLocal);
    }

    fn on_request_format_list(&mut self) {
        self.push(ClipboardRequest::AnnounceLocal);
    }

    fn on_process_negotiated_capabilities(&mut self, _: ClipboardGeneralCapabilityFlags) {}

    fn on_remote_copy(&mut self, available_formats: &[ClipboardFormat]) {
        if available_formats
            .iter()
            .any(|f| f.id() == ClipboardFormatId::CF_UNICODETEXT)
        {
            self.push(ClipboardRequest::FetchRemoteText);
        }
    }

    fn on_format_data_request(&mut self, request: FormatDataRequest) {
        if request.format == ClipboardFormatId::CF_UNICODETEXT {
            self.push(ClipboardRequest::SendLocalText);
        }
    }

    fn on_format_data_response(&mut self, response: FormatDataResponse<'_>) {
        if response.is_error() {
            return;
        }
        if let Some(text) = decode_unicode_text(response.data()) {
            self.push(ClipboardRequest::RemoteText(text));
        }
    }

    fn on_file_contents_request(&mut self, _: FileContentsRequest) {}

    fn on_file_contents_response(&mut self, _: FileContentsResponse<'_>) {}

    fn on_lock(&mut self, _: LockDataId) {}

    fn on_unlock(&mut self, _: LockDataId) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_text_round_trips_and_is_bounded() {
        let encoded = encode_unicode_text("héllo ✓\r\nmonde");
        assert_eq!(encoded[encoded.len() - 2..], [0, 0]);
        assert_eq!(
            decode_unicode_text(&encoded).as_deref().map(String::as_str),
            Some("héllo ✓\r\nmonde")
        );
        // Données après le NUL ignorées, texte vide refusé, texte trop long refusé.
        let mut extra = encode_unicode_text("a").to_vec();
        extra.extend_from_slice(&[b'b', 0]);
        assert_eq!(
            decode_unicode_text(&extra).as_deref().map(String::as_str),
            Some("a")
        );
        assert_eq!(decode_unicode_text(&[0, 0]), None);
        let huge = encode_unicode_text(&"x".repeat(MAX_CLIPBOARD_LEN + 1));
        assert_eq!(decode_unicode_text(&huge), None);
    }

    #[test]
    fn only_unicode_text_is_fetched() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut backend = Backend::new(tx);
        backend.on_remote_copy(&[ClipboardFormat::new(ClipboardFormatId(49_000))]);
        assert!(rx.try_recv().is_err());
        backend.on_remote_copy(&text_formats());
        assert!(matches!(
            rx.try_recv(),
            Ok(ClipboardRequest::FetchRemoteText)
        ));
        backend.on_format_data_request(FormatDataRequest {
            format: ClipboardFormatId(2),
        });
        assert!(rx.try_recv().is_err());
    }
}
