//! RDP intégré (étape 12, RDP-03 / RDP-04) : supervision du moteur `younji-rdp` (ADR-044).
//!
//! Le moteur est un **processus séparé** qui parle au serveur RDP (IronRDP). Younji lui envoie
//! les paramètres de connexion par son entrée standard, jamais en argument, puis traite chacun
//! de ses messages comme une donnée réseau non fiable. Il en vérifie l'ordre, les tailles et les
//! bornes du bureau.
//!
//! Vérification du certificat (TOFU, SECURITE.md §4.3) : le moteur transmet l'empreinte
//! SHA-256 du certificat **avant** d'envoyer le moindre identifiant. Trois cas :
//! - empreinte connue et identique : la connexion continue ;
//! - empreinte différente : connexion refusée, sans option pour passer outre ;
//! - empreinte inconnue : l'utilisateur décide (délai borné), puis elle est enregistrée.

use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rdp_protocol::{
    ClipboardText, DESKTOP_RANGE, EndReason, EngineMessage, HostMessage, MAX_CLIPBOARD_LEN,
    MAX_PASSWORD_LEN, StartParams, body_len,
};
use secrecy::{ExposeSecret, SecretString};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::process::Child;
use tokio::sync::{Notify, mpsc, oneshot};
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

use crate::{RdpError, RdpTarget};

pub use rdp_protocol::{
    InputEvent, MAX_CLIPBOARD_LEN as MAX_CLIPBOARD_TEXT, MAX_INPUT_EVENTS, MouseButton, Stage,
};

/// Délai laissé à l'utilisateur pour accepter un certificat inconnu.
pub const CERTIFICATE_DECISION_TIMEOUT: Duration = Duration::from_secs(120);
/// Délai laissé au moteur pour s'arrêter proprement avant d'être tué.
const CLOSE_GRACE: Duration = Duration::from_secs(3);
/// Messages en attente vers le moteur.
const HOST_QUEUE: usize = 256;
/// Octets d'image envoyés à l'interface et pas encore acquittés au-delà desquels on cesse de
/// lire le moteur (contrôle de flux, comme pour les terminaux) : le moteur bloque alors sur son
/// écriture, cesse de lire le serveur, et TCP ralentit le serveur. Environ huit images 1080p.
pub const FRAME_HIGH_WATERMARK: usize = 64 * 1024 * 1024;
/// En-tête d'une région d'image transmise à l'interface : `x, y, largeur, hauteur` (u16 LE).
pub const FRAME_HEADER_LEN: usize = 8;

/// Dispositions de clavier admises (identifiants Windows, envoyés au serveur à l'ouverture).
pub const KEYBOARD_LAYOUTS: &[u32] = &[
    0x0409, // anglais (États-Unis)
    0x0809, // anglais (Royaume-Uni)
    0x040C, // français (France)
    0x080C, // français (Belgique)
    0x100C, // français (Suisse)
    0x0C0C, // français (Canada)
    0x0407, // allemand (Allemagne)
    0x0807, // allemand (Suisse)
    0x0410, // italien
    0x0C0A, // espagnol
    0x0816, // portugais (Portugal)
    0x0416, // portugais (Brésil)
    0x0413, // néerlandais (Pays-Bas)
    0x0813, // néerlandais (Belgique)
];

/// Résultat de la comparaison d'un certificat avec celui déjà accepté.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CertificateStatus {
    /// Même empreinte que celle acceptée.
    Trusted,
    /// Aucun certificat accepté pour ce serveur.
    Unknown,
    /// Une autre empreinte a été acceptée : connexion refusée.
    Changed {
        /// Empreinte acceptée précédemment (hexadécimal).
        expected: String,
    },
}

/// Stockage des certificats acceptés (le coffre, côté application).
pub trait CertificateStore: Send + Sync + 'static {
    /// Compare l'empreinte présentée (SHA-256 hexadécimal) avec celle acceptée pour ce serveur.
    fn status(&self, address: &str, port: u16, sha256: &str)
    -> Result<CertificateStatus, RdpError>;
    /// Enregistre une empreinte acceptée par l'utilisateur. Appelée hors de l'exécuteur async.
    fn trust(&self, address: &str, port: u16, sha256: &str) -> Result<(), RdpError>;
}

/// Événement d'une session intégrée, à destination de l'interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeEvent {
    /// Avancement de la connexion.
    Stage(Stage),
    /// Certificat inconnu : décision de l'utilisateur attendue.
    CertificateUnknown {
        /// Empreinte SHA-256 présentée (hexadécimal).
        sha256: String,
    },
    /// Certificat différent de celui accepté : connexion refusée.
    CertificateChanged {
        /// Empreinte acceptée précédemment.
        expected: String,
        /// Empreinte présentée.
        presented: String,
    },
    /// Session active, ou bureau redimensionné.
    Connected {
        /// Largeur du bureau.
        width: u16,
        /// Hauteur du bureau.
        height: u16,
    },
    /// Fin de la session (dernier événement). `None` : fermée à la demande de l'utilisateur.
    Ended {
        /// Cause, si ce n'est pas une fermeture demandée.
        error: Option<RdpError>,
    },
}

/// Destinataire d'une session intégrée (les `Channel` de l'interface, côté application).
pub trait NativeSink: Send + Sync + 'static {
    /// Événement de session.
    fn event(&self, event: NativeEvent);
    /// Région d'image : en-tête de [`FRAME_HEADER_LEN`] octets puis pixels RGBA.
    fn frame(&self, frame: Vec<u8>);
    /// Texte copié sur le serveur, à placer dans le presse-papiers local.
    fn clipboard(&self, text: Zeroizing<String>);
}

/// Paramètres d'ouverture d'une session intégrée.
pub struct NativeParams {
    /// Cible validée.
    pub target: RdpTarget,
    /// Mot de passe (NLA l'exige).
    pub password: Option<SecretString>,
    /// Largeur initiale du bureau.
    pub width: u16,
    /// Hauteur initiale du bureau.
    pub height: u16,
    /// Disposition du clavier ([`KEYBOARD_LAYOUTS`]).
    pub keyboard_layout: u32,
}

impl NativeParams {
    /// Vérifie les paramètres et prépare le message d'ouverture.
    fn into_start(self) -> Result<StartParams, RdpError> {
        if !DESKTOP_RANGE.contains(&self.width) || !DESKTOP_RANGE.contains(&self.height) {
            return Err(RdpError::InvalidResolution);
        }
        if !KEYBOARD_LAYOUTS.contains(&self.keyboard_layout) {
            return Err(RdpError::InvalidInput);
        }
        let password = self.password.ok_or(RdpError::PasswordRequired)?;
        let password = password.expose_secret();
        if password.is_empty() {
            return Err(RdpError::PasswordRequired);
        }
        if password.len() > MAX_PASSWORD_LEN || password.chars().any(char::is_control) {
            return Err(RdpError::InvalidPassword);
        }
        Ok(StartParams {
            address: self.target.address().to_owned(),
            port: self.target.port(),
            username: self.target.username().to_owned(),
            domain: self.target.domain().to_owned(),
            password: Zeroizing::new(password.to_owned()),
            width: self.width,
            height: self.height,
            keyboard_layout: self.keyboard_layout,
        })
    }
}

type PendingDecision = Arc<Mutex<Option<oneshot::Sender<bool>>>>;

/// Crédit d'images : octets transmis à l'interface et non encore acquittés.
#[derive(Default)]
struct FrameFlow {
    unacked: Mutex<usize>,
    acked: Notify,
}

impl FrameFlow {
    fn ack(&self, bytes: usize) {
        if let Ok(mut unacked) = self.unacked.lock() {
            *unacked = unacked.saturating_sub(bytes);
        }
        self.acked.notify_waiters();
    }

    /// Attend que l'interface ait rattrapé son retard.
    async fn wait_for_credit(&self) {
        loop {
            let notified = self.acked.notified();
            // Verrou empoisonné : on ne bloque pas indéfiniment, la session se fermera ailleurs.
            if self
                .unacked
                .lock()
                .map_or(true, |unacked| *unacked < FRAME_HIGH_WATERMARK)
            {
                return;
            }
            notified.await;
        }
    }

    fn sent(&self, bytes: usize) {
        if let Ok(mut unacked) = self.unacked.lock() {
            *unacked = unacked.saturating_add(bytes);
        }
    }
}

/// Session RDP intégrée : poignée vers le moteur et sa tâche de supervision.
pub struct NativeSession {
    tx: mpsc::Sender<HostMessage>,
    decision: PendingDecision,
    cancel: CancellationToken,
    flow: Arc<FrameFlow>,
}

impl NativeSession {
    /// Lance le moteur et ouvre la connexion. Doit être appelée dans un environnement tokio.
    pub fn spawn(
        engine: &Path,
        params: NativeParams,
        store: Arc<dyn CertificateStore>,
        sink: Arc<dyn NativeSink>,
    ) -> Result<Self, RdpError> {
        let start = params.into_start()?;
        let mut command = tokio::process::Command::new(engine);
        // Aucun argument : les paramètres (dont le mot de passe) passent par l'entrée standard.
        // Environnement vidé : aucune variable héritée ne peut modifier le comportement du
        // moteur (ex. `SSLKEYLOGFILE`, `RUST_LOG`, proxys). Sous Windows, on ne garde que ce
        // dont le système a besoin pour charger les DLL et résoudre les noms.
        command.env_clear();
        #[cfg(windows)]
        for name in ["SystemRoot", "SystemDrive", "windir"] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        {
            /// Pas de fenêtre de console pour le moteur.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn().map_err(|_| RdpError::EngineNotFound)?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(RdpError::EngineFailed);
        };
        Ok(Self::start(stdout, stdin, Some(child), start, store, sink))
    }

    /// Démarre la supervision sur un canal déjà ouvert (le moteur, ou un faux moteur en test).
    fn start<R, W>(
        reader: R,
        writer: W,
        child: Option<Child>,
        start: StartParams,
        store: Arc<dyn CertificateStore>,
        sink: Arc<dyn NativeSink>,
    ) -> Self
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let (tx, rx) = mpsc::channel(HOST_QUEUE);
        let cancel = CancellationToken::new();
        let decision = PendingDecision::default();
        let flow = Arc::new(FrameFlow::default());
        let supervisor = Supervisor {
            flow: flow.clone(),
            tx: tx.clone(),
            decision: decision.clone(),
            cancel: cancel.clone(),
            address: start.address.clone(),
            port: start.port,
            store,
            sink,
        };
        // File vide : le message d'ouverture passe toujours en premier.
        let _ = tx.try_send(HostMessage::Start(start));
        tokio::spawn(write_loop(writer, rx));
        tokio::spawn(supervisor.run(reader, child));
        Self {
            tx,
            decision,
            cancel,
            flow,
        }
    }

    async fn send(&self, message: HostMessage) -> Result<(), RdpError> {
        if self.cancel.is_cancelled() {
            return Err(RdpError::SessionClosed);
        }
        self.tx
            .send(message)
            .await
            .map_err(|_| RdpError::SessionClosed)
    }

    /// Transmet des événements clavier / souris (validés).
    pub async fn input(&self, events: Vec<InputEvent>) -> Result<(), RdpError> {
        if events.is_empty()
            || events.len() > MAX_INPUT_EVENTS
            || events.iter().any(|event| event.check().is_err())
        {
            return Err(RdpError::InvalidInput);
        }
        self.send(HostMessage::Input(events)).await
    }

    /// Demande une nouvelle taille de bureau.
    pub async fn resize(&self, width: u16, height: u16) -> Result<(), RdpError> {
        if !DESKTOP_RANGE.contains(&width) || !DESKTOP_RANGE.contains(&height) {
            return Err(RdpError::InvalidResolution);
        }
        self.send(HostMessage::Resize { width, height }).await
    }

    /// Propose un texte du presse-papiers local au serveur.
    pub async fn clipboard(&self, text: Zeroizing<String>) -> Result<(), RdpError> {
        if text.is_empty() || text.len() > MAX_CLIPBOARD_LEN {
            return Err(RdpError::InvalidInput);
        }
        self.send(HostMessage::ClipboardText(ClipboardText(text)))
            .await
    }

    /// Acquitte des octets d'image affichés par l'interface (contrôle de flux).
    pub fn ack_frames(&self, bytes: usize) {
        self.flow.ack(bytes);
    }

    /// Décision de l'utilisateur sur un certificat inconnu.
    pub fn answer_certificate(&self, accept: bool) -> Result<(), RdpError> {
        let sender = self
            .decision
            .lock()
            .map_err(|_| RdpError::EngineFailed)?
            .take()
            .ok_or(RdpError::NoPendingCertificate)?;
        sender
            .send(accept)
            .map_err(|_| RdpError::NoPendingCertificate)
    }

    /// Ferme la session (le moteur est arrêté, puis tué s'il ne répond plus).
    pub fn close(&self) {
        self.cancel.cancel();
    }

    /// Vrai tant que la session n'est pas terminée.
    pub fn is_open(&self) -> bool {
        !self.cancel.is_cancelled()
    }
}

impl Drop for NativeSession {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// Écrit les messages vers le moteur, dans l'ordre.
async fn write_loop<W: AsyncWrite + Unpin>(mut writer: W, mut rx: mpsc::Receiver<HostMessage>) {
    while let Some(message) = rx.recv().await {
        let bytes = message.encode();
        if writer.write_all(&bytes).await.is_err() || writer.flush().await.is_err() {
            break;
        }
        if message == HostMessage::Close {
            break;
        }
    }
}

/// Lit un message du moteur (longueur bornée, corps effacé de la mémoire après décodage).
async fn read_message<R: AsyncRead + Unpin>(reader: &mut R) -> Result<EngineMessage, RdpError> {
    let mut prefix = [0; 4];
    reader
        .read_exact(&mut prefix)
        .await
        .map_err(|_| RdpError::EngineFailed)?;
    let len = body_len(prefix).map_err(|_| RdpError::EngineFailed)?;
    let mut body = Zeroizing::new(vec![0; len]);
    reader
        .read_exact(&mut body)
        .await
        .map_err(|_| RdpError::EngineFailed)?;
    EngineMessage::decode(&body).map_err(|_| RdpError::EngineFailed)
}

/// Région d'image pour l'interface : en-tête puis pixels.
fn frame_bytes(x: u16, y: u16, width: u16, height: u16, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(FRAME_HEADER_LEN + rgba.len());
    for value in [x, y, width, height] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.extend_from_slice(rgba);
    out
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Fin annoncée par le moteur.
fn end_result(reason: EndReason) -> Result<(), RdpError> {
    Err(match reason {
        EndReason::Closed => return Ok(()),
        EndReason::ServerClosed => RdpError::ServerClosed,
        EndReason::ConnectFailed => RdpError::ConnectFailed,
        EndReason::NlaRequired => RdpError::NlaRequired,
        EndReason::TlsFailed => RdpError::TlsFailed,
        EndReason::AuthFailed => RdpError::AuthFailed,
        EndReason::CertificateRejected => RdpError::CertificateRejected,
        EndReason::Timeout => RdpError::Timeout,
        EndReason::ProtocolError => RdpError::ProtocolError,
    })
}

struct Supervisor {
    flow: Arc<FrameFlow>,
    tx: mpsc::Sender<HostMessage>,
    decision: PendingDecision,
    cancel: CancellationToken,
    address: String,
    port: u16,
    store: Arc<dyn CertificateStore>,
    sink: Arc<dyn NativeSink>,
}

impl Supervisor {
    async fn run<R: AsyncRead + Unpin>(self, mut reader: R, mut child: Option<Child>) {
        let result = tokio::select! {
            result = self.read_loop(&mut reader) => result,
            () = self.cancel.cancelled() => Ok(()),
        };
        self.cancel.cancel();
        // Arrêt propre demandé au moteur, puis arrêt forcé passé le délai.
        let _ = self.tx.try_send(HostMessage::Close);
        if let Some(child) = child.as_mut()
            && tokio::time::timeout(CLOSE_GRACE, child.wait())
                .await
                .is_err()
        {
            let _ = child.start_kill();
            let _ = child.wait().await;
        }
        self.sink.event(NativeEvent::Ended {
            error: result.err(),
        });
    }

    async fn read_loop<R: AsyncRead + Unpin>(&self, reader: &mut R) -> Result<(), RdpError> {
        let mut certificate_seen = false;
        let mut accepted = false;
        let mut desktop: Option<(u32, u32)> = None;
        loop {
            match read_message(reader).await? {
                EngineMessage::Stage(stage) => self.sink.event(NativeEvent::Stage(stage)),
                EngineMessage::Certificate(fingerprint) => {
                    // Un seul certificat, avant la session.
                    if certificate_seen {
                        return Err(RdpError::EngineFailed);
                    }
                    certificate_seen = true;
                    let decision = self.decide(to_hex(&fingerprint)).await;
                    let _ = self
                        .tx
                        .send(HostMessage::CertificateAnswer(decision.is_ok()))
                        .await;
                    decision?;
                    accepted = true;
                }
                EngineMessage::Connected { width, height } => {
                    if !accepted {
                        return Err(RdpError::EngineFailed);
                    }
                    desktop = Some((u32::from(width), u32::from(height)));
                    self.sink.event(NativeEvent::Connected { width, height });
                }
                EngineMessage::Frame {
                    x,
                    y,
                    width,
                    height,
                    rgba,
                } => {
                    let (desktop_width, desktop_height) = desktop.ok_or(RdpError::EngineFailed)?;
                    if u32::from(x) + u32::from(width) > desktop_width
                        || u32::from(y) + u32::from(height) > desktop_height
                    {
                        return Err(RdpError::EngineFailed);
                    }
                    self.flow.wait_for_credit().await;
                    let bytes = frame_bytes(x, y, width, height, &rgba);
                    self.flow.sent(bytes.len());
                    self.sink.frame(bytes);
                }
                EngineMessage::ClipboardText(ClipboardText(text)) => {
                    if desktop.is_none() {
                        return Err(RdpError::EngineFailed);
                    }
                    self.sink.clipboard(text);
                }
                EngineMessage::Ended(reason) => return end_result(reason),
            }
        }
    }

    /// Décision TOFU sur l'empreinte présentée.
    async fn decide(&self, sha256: String) -> Result<(), RdpError> {
        match self.store.status(&self.address, self.port, &sha256)? {
            CertificateStatus::Trusted => Ok(()),
            CertificateStatus::Changed { expected } => {
                self.sink.event(NativeEvent::CertificateChanged {
                    expected,
                    presented: sha256,
                });
                Err(RdpError::CertificateChanged)
            }
            CertificateStatus::Unknown => {
                let (tx, rx) = oneshot::channel();
                *self.decision.lock().map_err(|_| RdpError::EngineFailed)? = Some(tx);
                self.sink.event(NativeEvent::CertificateUnknown {
                    sha256: sha256.clone(),
                });
                let accepted = matches!(
                    tokio::time::timeout(CERTIFICATE_DECISION_TIMEOUT, rx).await,
                    Ok(Ok(true))
                );
                if let Ok(mut pending) = self.decision.lock() {
                    *pending = None;
                }
                if !accepted {
                    return Err(RdpError::CertificateRejected);
                }
                // Écriture du coffre (disque) : hors de l'exécuteur async.
                let store = self.store.clone();
                let address = self.address.clone();
                let port = self.port;
                tokio::task::spawn_blocking(move || store.trust(&address, port, &sha256))
                    .await
                    .map_err(|_| RdpError::CertificateStoreFailed)?
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{DuplexStream, ReadHalf, WriteHalf};

    use super::*;
    use crate::Resolution;

    #[derive(Default)]
    struct Store {
        known: Mutex<Option<String>>,
    }

    impl CertificateStore for Store {
        fn status(
            &self,
            address: &str,
            port: u16,
            sha256: &str,
        ) -> Result<CertificateStatus, RdpError> {
            assert_eq!((address, port), ("win.lab", 3389));
            Ok(match self.known.lock().unwrap().as_deref() {
                None => CertificateStatus::Unknown,
                Some(known) if known == sha256 => CertificateStatus::Trusted,
                Some(known) => CertificateStatus::Changed {
                    expected: known.to_owned(),
                },
            })
        }

        fn trust(&self, _: &str, _: u16, sha256: &str) -> Result<(), RdpError> {
            *self.known.lock().unwrap() = Some(sha256.to_owned());
            Ok(())
        }
    }

    enum Seen {
        Event(NativeEvent),
        Frame(Vec<u8>),
        Clipboard(String),
    }

    struct Sink(mpsc::UnboundedSender<Seen>);

    impl NativeSink for Sink {
        fn event(&self, event: NativeEvent) {
            let _ = self.0.send(Seen::Event(event));
        }
        fn frame(&self, frame: Vec<u8>) {
            let _ = self.0.send(Seen::Frame(frame));
        }
        fn clipboard(&self, text: Zeroizing<String>) {
            let _ = self.0.send(Seen::Clipboard(text.to_string()));
        }
    }

    /// Faux moteur : lit les messages de Younji et écrit les siens.
    struct Engine {
        read: ReadHalf<DuplexStream>,
        write: WriteHalf<DuplexStream>,
    }

    impl Engine {
        async fn recv(&mut self) -> HostMessage {
            let mut prefix = [0; 4];
            self.read.read_exact(&mut prefix).await.unwrap();
            let mut body = vec![0; body_len(prefix).unwrap()];
            self.read.read_exact(&mut body).await.unwrap();
            HostMessage::decode(&body).unwrap()
        }

        async fn send(&mut self, message: EngineMessage) {
            self.write.write_all(&message.encode()).await.unwrap();
        }
    }

    fn params() -> NativeParams {
        NativeParams {
            target: RdpTarget::new("win.lab", 3389, "admin", "", Resolution::Fullscreen).unwrap(),
            password: Some(SecretString::from("pw")),
            width: 1024,
            height: 768,
            keyboard_layout: 0x040C,
        }
    }

    fn open(store: Arc<Store>) -> (NativeSession, Engine, mpsc::UnboundedReceiver<Seen>) {
        let (host, engine) = tokio::io::duplex(64 * 1024);
        let (host_read, host_write) = tokio::io::split(host);
        let (read, write) = tokio::io::split(engine);
        let (tx, rx) = mpsc::unbounded_channel();
        let start = params().into_start().unwrap();
        let session = NativeSession::start(
            host_read,
            host_write,
            None,
            start,
            store,
            Arc::new(Sink(tx)),
        );
        (session, Engine { read, write }, rx)
    }

    async fn next_event(rx: &mut mpsc::UnboundedReceiver<Seen>) -> NativeEvent {
        loop {
            if let Seen::Event(event) = rx.recv().await.unwrap() {
                return event;
            }
        }
    }

    #[test]
    fn params_are_checked() {
        let mut p = params();
        p.password = None;
        assert_eq!(p.into_start().unwrap_err(), RdpError::PasswordRequired);
        let mut p = params();
        p.keyboard_layout = 0x1234;
        assert_eq!(p.into_start().unwrap_err(), RdpError::InvalidInput);
        let mut p = params();
        p.width = 100;
        assert_eq!(p.into_start().unwrap_err(), RdpError::InvalidResolution);
        let mut p = params();
        p.password = Some(SecretString::from("a\nb"));
        assert_eq!(p.into_start().unwrap_err(), RdpError::InvalidPassword);
        let start = params().into_start().unwrap();
        assert_eq!(start.password.as_str(), "pw");
    }

    #[tokio::test]
    async fn frames_stop_until_the_interface_acknowledges_them() {
        let flow = Arc::new(FrameFlow::default());
        flow.wait_for_credit().await;
        flow.sent(FRAME_HIGH_WATERMARK);
        let waiting = tokio::spawn({
            let flow = flow.clone();
            async move { flow.wait_for_credit().await }
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!waiting.is_finished());
        flow.ack(1024);
        tokio::time::timeout(Duration::from_secs(1), waiting)
            .await
            .unwrap()
            .unwrap();
        // Un acquittement excessif ne crée pas de crédit négatif.
        flow.ack(usize::MAX);
        assert_eq!(*flow.unacked.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn unknown_certificate_waits_for_the_user_then_is_trusted() {
        let store = Arc::new(Store::default());
        let (session, mut engine, mut rx) = open(store.clone());
        assert!(matches!(engine.recv().await, HostMessage::Start(p) if p.username == "admin"));
        // Aucune décision attendue avant le certificat.
        assert_eq!(
            session.answer_certificate(true).unwrap_err(),
            RdpError::NoPendingCertificate
        );
        engine.send(EngineMessage::Certificate([0xAB; 32])).await;
        let NativeEvent::CertificateUnknown { sha256 } = next_event(&mut rx).await else {
            panic!("certificat inconnu attendu");
        };
        assert_eq!(sha256, "ab".repeat(32));
        session.answer_certificate(true).unwrap();
        assert_eq!(engine.recv().await, HostMessage::CertificateAnswer(true));
        assert_eq!(
            store.known.lock().unwrap().as_deref(),
            Some(sha256.as_str())
        );

        engine
            .send(EngineMessage::Connected {
                width: 1024,
                height: 768,
            })
            .await;
        assert_eq!(
            next_event(&mut rx).await,
            NativeEvent::Connected {
                width: 1024,
                height: 768
            }
        );
        engine
            .send(EngineMessage::Frame {
                x: 1023,
                y: 767,
                width: 1,
                height: 1,
                rgba: vec![1, 2, 3, 255],
            })
            .await;
        let Some(Seen::Frame(frame)) = rx.recv().await else {
            panic!("image attendue");
        };
        assert_eq!(frame, [0xFF, 3, 0xFF, 2, 1, 0, 1, 0, 1, 2, 3, 255]);
        engine
            .send(EngineMessage::ClipboardText(ClipboardText(Zeroizing::new(
                "copié".into(),
            ))))
            .await;
        assert!(matches!(rx.recv().await, Some(Seen::Clipboard(t)) if t == "copié"));

        session
            .input(vec![InputEvent::Key {
                scancode: 0x10,
                extended: false,
                pressed: true,
            }])
            .await
            .unwrap();
        assert!(matches!(engine.recv().await, HostMessage::Input(e) if e.len() == 1));
        engine
            .send(EngineMessage::Ended(EndReason::ServerClosed))
            .await;
        assert_eq!(
            next_event(&mut rx).await,
            NativeEvent::Ended {
                error: Some(RdpError::ServerClosed)
            }
        );
    }

    #[tokio::test]
    async fn known_certificate_continues_and_changed_one_is_refused() {
        let store = Arc::new(Store::default());
        store.trust("win.lab", 3389, &"ab".repeat(32)).unwrap();
        let (_session, mut engine, _rx) = open(store.clone());
        engine.recv().await;
        engine.send(EngineMessage::Certificate([0xAB; 32])).await;
        assert_eq!(engine.recv().await, HostMessage::CertificateAnswer(true));

        let (_session, mut engine, mut rx2) = open(store);
        engine.recv().await;
        engine.send(EngineMessage::Certificate([0xCD; 32])).await;
        assert_eq!(engine.recv().await, HostMessage::CertificateAnswer(false));
        assert_eq!(
            next_event(&mut rx2).await,
            NativeEvent::CertificateChanged {
                expected: "ab".repeat(32),
                presented: "cd".repeat(32),
            }
        );
        assert_eq!(
            next_event(&mut rx2).await,
            NativeEvent::Ended {
                error: Some(RdpError::CertificateChanged)
            }
        );
    }

    #[tokio::test]
    async fn refused_certificate_ends_the_session() {
        let (session, mut engine, mut rx) = open(Arc::new(Store::default()));
        engine.recv().await;
        engine.send(EngineMessage::Certificate([1; 32])).await;
        next_event(&mut rx).await;
        session.answer_certificate(false).unwrap();
        assert_eq!(engine.recv().await, HostMessage::CertificateAnswer(false));
        assert_eq!(
            next_event(&mut rx).await,
            NativeEvent::Ended {
                error: Some(RdpError::CertificateRejected)
            }
        );
    }

    #[tokio::test]
    async fn out_of_order_or_out_of_bounds_engine_messages_end_the_session() {
        // Session annoncée sans certificat accepté.
        let (_s, mut engine, mut rx) = open(Arc::new(Store::default()));
        engine.recv().await;
        engine
            .send(EngineMessage::Connected {
                width: 800,
                height: 600,
            })
            .await;
        assert_eq!(
            next_event(&mut rx).await,
            NativeEvent::Ended {
                error: Some(RdpError::EngineFailed)
            }
        );

        // Région hors du bureau.
        let store = Arc::new(Store::default());
        store.trust("win.lab", 3389, &"01".repeat(32)).unwrap();
        let (_s, mut engine, mut rx) = open(store);
        engine.recv().await;
        engine.send(EngineMessage::Certificate([1; 32])).await;
        engine.recv().await;
        engine
            .send(EngineMessage::Connected {
                width: 800,
                height: 600,
            })
            .await;
        next_event(&mut rx).await;
        engine
            .send(EngineMessage::Frame {
                x: 800,
                y: 0,
                width: 1,
                height: 1,
                rgba: vec![0; 4],
            })
            .await;
        assert_eq!(
            next_event(&mut rx).await,
            NativeEvent::Ended {
                error: Some(RdpError::EngineFailed)
            }
        );

        // Données illisibles.
        let (_s, mut engine, mut rx) = open(Arc::new(Store::default()));
        engine.recv().await;
        engine
            .write
            .write_all(&[3, 0, 0, 0, 99, 0, 0])
            .await
            .unwrap();
        assert_eq!(
            next_event(&mut rx).await,
            NativeEvent::Ended {
                error: Some(RdpError::EngineFailed)
            }
        );
    }

    #[tokio::test]
    async fn host_requests_are_validated_and_close_stops_the_engine() {
        let (session, mut engine, mut rx) = open(Arc::new(Store::default()));
        engine.recv().await;
        assert_eq!(
            session.input(vec![]).await.unwrap_err(),
            RdpError::InvalidInput
        );
        let bad = InputEvent::Key {
            scancode: 0,
            extended: false,
            pressed: true,
        };
        assert_eq!(
            session.input(vec![bad]).await.unwrap_err(),
            RdpError::InvalidInput
        );
        assert_eq!(
            session.resize(100, 100).await.unwrap_err(),
            RdpError::InvalidResolution
        );
        assert_eq!(
            session
                .clipboard(Zeroizing::new(String::new()))
                .await
                .unwrap_err(),
            RdpError::InvalidInput
        );
        session.resize(1280, 720).await.unwrap();
        assert_eq!(
            engine.recv().await,
            HostMessage::Resize {
                width: 1280,
                height: 720
            }
        );
        session.close();
        assert_eq!(engine.recv().await, HostMessage::Close);
        assert_eq!(
            next_event(&mut rx).await,
            NativeEvent::Ended { error: None }
        );
        assert!(!session.is_open());
        assert_eq!(
            session.resize(1280, 720).await.unwrap_err(),
            RdpError::SessionClosed
        );
    }

    // ------------------------------------------------------------ moteur hostile ou en panne

    /// Attend la fin de la session (10 s au plus) et échoue si une image ou le presse-papiers
    /// a été transmis à l'interface entre-temps.
    async fn ended(rx: &mut mpsc::UnboundedReceiver<Seen>) -> Option<RdpError> {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                match rx.recv().await.expect("flux fermé") {
                    Seen::Event(NativeEvent::Ended { error }) => return error,
                    Seen::Event(_) => {}
                    Seen::Frame(_) => panic!("image transmise à l'interface"),
                    Seen::Clipboard(_) => panic!("presse-papiers transmis à l'interface"),
                }
            }
        })
        .await
        .expect("session pas terminée")
    }

    /// Ouvre une session dont le certificat est déjà connu, jusqu'à la réponse au certificat.
    async fn open_trusted() -> (NativeSession, Engine, mpsc::UnboundedReceiver<Seen>) {
        let store = Arc::new(Store::default());
        store.trust("win.lab", 3389, &"01".repeat(32)).unwrap();
        let (session, mut engine, rx) = open(store);
        engine.recv().await;
        engine.send(EngineMessage::Certificate([1; 32])).await;
        assert_eq!(engine.recv().await, HostMessage::CertificateAnswer(true));
        (session, engine, rx)
    }

    #[tokio::test]
    async fn messages_out_of_order_end_the_session() {
        // Second certificat (tentative de substitution après acceptation).
        let (_s, mut engine, mut rx) = open_trusted().await;
        engine.send(EngineMessage::Certificate([2; 32])).await;
        assert_eq!(ended(&mut rx).await, Some(RdpError::EngineFailed));

        // Image ou presse-papiers avant la session.
        let (_s, mut engine, mut rx) = open_trusted().await;
        engine
            .send(EngineMessage::Frame {
                x: 0,
                y: 0,
                width: 1,
                height: 1,
                rgba: vec![0; 4],
            })
            .await;
        assert_eq!(ended(&mut rx).await, Some(RdpError::EngineFailed));
        let (_s, mut engine, mut rx) = open_trusted().await;
        engine
            .send(EngineMessage::ClipboardText(ClipboardText(Zeroizing::new(
                "avant la session".into(),
            ))))
            .await;
        assert_eq!(ended(&mut rx).await, Some(RdpError::EngineFailed));

        // Image qui déborde après un redimensionnement vers un bureau plus petit.
        let (_s, mut engine, mut rx) = open_trusted().await;
        for (width, height) in [(1920, 1080), (800, 600)] {
            engine
                .send(EngineMessage::Connected { width, height })
                .await;
        }
        engine
            .send(EngineMessage::Frame {
                x: 0,
                y: 599,
                width: 1,
                height: 2,
                rgba: vec![0; 8],
            })
            .await;
        assert_eq!(ended(&mut rx).await, Some(RdpError::EngineFailed));
    }

    #[tokio::test]
    async fn a_crashed_or_truncated_engine_ends_the_session() {
        // Moteur qui disparaît (plantage) en pleine session.
        let (_s, engine, mut rx) = open_trusted().await;
        drop(engine);
        assert_eq!(ended(&mut rx).await, Some(RdpError::EngineFailed));

        // Message coupé au milieu, puis plus rien.
        let (_s, mut engine, mut rx) = open_trusted().await;
        engine.write.write_all(&[100, 0, 0, 0, 4, 0]).await.unwrap();
        drop(engine);
        assert_eq!(ended(&mut rx).await, Some(RdpError::EngineFailed));

        // Longueur annoncée énorme : refusée avant toute allocation.
        let (_s, mut engine, mut rx) = open_trusted().await;
        engine
            .write
            .write_all(&u32::MAX.to_le_bytes())
            .await
            .unwrap();
        assert_eq!(ended(&mut rx).await, Some(RdpError::EngineFailed));
    }

    /// Faux moteur : script shell lancé par le vrai `spawn` (environnement vidé).
    #[cfg(unix)]
    fn fake_engine(dir: &Path, body: &str) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("engine");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// `spawn`, réessayé brièvement si le script est encore ouvert en écriture par un
    /// processus lancé en parallèle par un autre test (ETXTBSY).
    #[cfg(unix)]
    async fn spawn_engine(engine: &Path) -> (NativeSession, mpsc::UnboundedReceiver<Seen>) {
        for _ in 0..20 {
            let (tx, rx) = mpsc::unbounded_channel();
            match NativeSession::spawn(
                engine,
                params(),
                Arc::new(Store::default()),
                Arc::new(Sink(tx)),
            ) {
                Ok(session) => return (session, rx),
                Err(RdpError::EngineNotFound) => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                Err(error) => panic!("lancement impossible : {error:?}"),
            }
        }
        panic!("moteur introuvable");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn an_engine_that_exits_or_writes_garbage_ends_the_session() {
        let dir = tempfile::tempdir().unwrap();
        for body in [
            "exit 3",
            "printf 'pas du tout un message'",
            "printf '\\001\\000\\000\\000\\077'",
        ] {
            let engine = fake_engine(dir.path(), body);
            let (_session, mut rx) = spawn_engine(&engine).await;
            assert_eq!(ended(&mut rx).await, Some(RdpError::EngineFailed), "{body}");
        }
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_hung_engine_is_killed_when_the_session_closes() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("pid");
        // Le moteur ignore « Close » et ne répond plus jamais.
        let engine = fake_engine(
            dir.path(),
            &format!(
                "echo $$ > '{0}.tmp'\n/bin/mv '{0}.tmp' '{0}'\ntrap '' TERM\nexec /bin/sleep 600",
                pid_file.display()
            ),
        );
        let (session, mut rx) = spawn_engine(&engine).await;
        let start = tokio::time::Instant::now();
        while !pid_file.exists() {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "moteur pas lancé"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let pid: u32 = std::fs::read_to_string(&pid_file)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert!(
            Path::new(&format!("/proc/{pid}")).exists(),
            "témoin : moteur vivant"
        );
        session.close();
        // Délai de grâce (3 s) puis arrêt forcé, dans les 10 s d'`ended`.
        assert_eq!(ended(&mut rx).await, None);
        // Le processus n'existe plus (tué puis attendu : pas de zombie).
        assert!(
            !Path::new(&format!("/proc/{pid}")).exists(),
            "moteur encore vivant"
        );
    }
}
