//! Moteur RDP isolé de Younji (`younji-rdp`, ADR-044).
//!
//! Lancé par Younji sans argument, il lit des messages [`HostMessage`] sur l'entrée standard et
//! écrit des messages [`EngineMessage`] sur la sortie standard. Le premier message est
//! [`HostMessage::Start`] ; le dernier envoyé est toujours [`EngineMessage::Ended`].
//!
//! Le moteur ne lit aucun fichier, n'écrit rien sur le disque, ne journalise rien et ne contacte
//! que le serveur demandé (pas de Kerberos, de passerelle ni de transport UDP).

mod clipboard;
mod frame;
mod input;
mod keepalive;
mod session;
mod tls;

use std::time::Duration;

use rdp_protocol::{EndReason, EngineMessage, HostMessage, body_len};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::sync::mpsc;

/// Délai d'arrivée du message `Start`.
const START_TIMEOUT: Duration = Duration::from_secs(10);
/// Capacité de la file vers Younji (contre-pression sur la lecture du serveur).
const OUTBOUND_CAPACITY: usize = 64;
/// Capacité de la file depuis Younji.
const INBOUND_CAPACITY: usize = 256;

fn main() {
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        std::process::exit(2);
    };
    runtime.block_on(run());
}

async fn run() {
    let (out_tx, out_rx) = mpsc::channel::<EngineMessage>(OUTBOUND_CAPACITY);
    let writer = tokio::spawn(write_messages(tokio::io::stdout(), out_rx));
    let (in_tx, mut in_rx) = mpsc::channel::<HostMessage>(INBOUND_CAPACITY);
    let reader = tokio::spawn(read_messages(tokio::io::stdin(), in_tx));

    let reason = match tokio::time::timeout(START_TIMEOUT, in_rx.recv()).await {
        Ok(Some(HostMessage::Start(params))) => session::run(params, &mut in_rx, &out_tx).await,
        Ok(Some(_) | None) => EndReason::ProtocolError,
        Err(_) => EndReason::Timeout,
    };
    let _ = out_tx.send(EngineMessage::Ended(reason)).await;
    drop(out_tx);
    reader.abort();
    let _ = tokio::time::timeout(Duration::from_secs(2), writer).await;
}

/// Lit les messages de Younji. Un message invalide ou la fermeture de l'entrée standard mettent
/// fin à la lecture : la session se termine alors (Younji est parti ou se comporte mal).
async fn read_messages<R: AsyncRead + Unpin>(mut input: R, tx: mpsc::Sender<HostMessage>) {
    loop {
        let message = match read_one(&mut input).await {
            Some(message) => message,
            None => HostMessage::Close,
        };
        let close = message == HostMessage::Close;
        if tx.send(message).await.is_err() || close {
            return;
        }
    }
}

async fn read_one<R: AsyncRead + Unpin>(input: &mut R) -> Option<HostMessage> {
    let mut prefix = [0; 4];
    input.read_exact(&mut prefix).await.ok()?;
    let len = body_len(prefix).ok()?;
    let mut body = zeroize::Zeroizing::new(vec![0; len]);
    input.read_exact(&mut body).await.ok()?;
    HostMessage::decode(&body).ok()
}

async fn write_messages<W: AsyncWrite + Unpin>(
    mut output: W,
    mut rx: mpsc::Receiver<EngineMessage>,
) {
    while let Some(message) = rx.recv().await {
        let encoded = message.encode();
        if output.write_all(&encoded).await.is_err() || output.flush().await.is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rdp_protocol::ClipboardText;
    use zeroize::Zeroizing;

    #[tokio::test]
    async fn messages_are_read_until_close_or_garbage() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&HostMessage::CertificateAnswer(true).encode());
        bytes.extend_from_slice(
            &HostMessage::ClipboardText(ClipboardText(Zeroizing::new("x".into()))).encode(),
        );
        bytes.extend_from_slice(&[9, 0, 0, 0, 99]);
        let (tx, mut rx) = mpsc::channel(8);
        read_messages(bytes.as_slice(), tx).await;
        assert_eq!(rx.recv().await, Some(HostMessage::CertificateAnswer(true)));
        assert!(matches!(
            rx.recv().await,
            Some(HostMessage::ClipboardText(_))
        ));
        // Message invalide : traité comme une fermeture.
        assert_eq!(rx.recv().await, Some(HostMessage::Close));
        assert_eq!(rx.recv().await, None);
    }

    #[tokio::test]
    async fn messages_are_written_with_their_length() {
        let (tx, rx) = mpsc::channel(8);
        tx.send(EngineMessage::Ended(EndReason::Closed))
            .await
            .unwrap();
        drop(tx);
        let mut out = Vec::new();
        write_messages(&mut out, rx).await;
        let len = body_len(out[..4].try_into().unwrap()).unwrap();
        assert_eq!(
            EngineMessage::decode(&out[4..4 + len]).unwrap(),
            EngineMessage::Ended(EndReason::Closed)
        );
    }
}
