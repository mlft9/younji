//! Connexion et session RDP (IronRDP).
//!
//! Ordre imposé (SECURITE.md §4.3) :
//! 1. TCP, négociation X.224 : **NLA (CredSSP) seule** proposée ;
//! 2. TLS, puis empreinte SHA-256 du certificat envoyée à Younji, qui tranche (TOFU) ;
//! 3. seulement après acceptation : le mot de passe est placé dans la configuration et CredSSP
//!    authentifie (liée à la clé publique du certificat accepté) ;
//! 4. session active : rendu, entrées, presse-papiers texte, redimensionnement.

use std::net::SocketAddr;
use std::time::Duration;

use ironrdp_connector::{
    BitmapConfig, ClientConnector, ConnectorError, ConnectorErrorKind, Credentials, DesktopSize,
    ServerName,
};
use ironrdp_core::WriteBuf;
use ironrdp_displaycontrol::client::DisplayControlClient;
use ironrdp_displaycontrol::pdu::MonitorLayoutEntry;
use ironrdp_dvc::DrdynvcClient;
use ironrdp_graphics::image_processing::PixelFormat;
use ironrdp_input::Database;
use ironrdp_pdu::gcc::KeyboardType;
use ironrdp_pdu::rdp::capability_sets::MajorPlatformType;
use ironrdp_pdu::rdp::client_info::{PerformanceFlags, TimezoneInfo};
use ironrdp_session::image::DecodedImage;
use ironrdp_session::{ActiveStage, ActiveStageBuilder, ActiveStageOutput};
use ironrdp_svc::SvcProcessorMessages;
use ironrdp_tokio::{
    FramedWrite as _, NetworkClient, single_sequence_step_read, split_tokio_framed,
};
use rdp_protocol::{ClipboardText, EndReason, EngineMessage, HostMessage, Stage, StartParams};
use sha2::{Digest as _, Sha256};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use zeroize::Zeroizing;

use crate::clipboard::{self, Backend, ClipboardRequest};
use crate::frame::Damage;
use crate::input;

/// Délai de connexion TCP.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Délai de la négociation (X.224, TLS) et de l'authentification.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);
/// Délai laissé à l'utilisateur pour décider d'un certificat inconnu (Younji attend 2 min).
const CERTIFICATE_TIMEOUT: Duration = Duration::from_secs(150);
/// Intervalle de regroupement des régions modifiées (~60 images/s au plus).
const FRAME_INTERVAL: Duration = Duration::from_millis(16);

type Outbound = mpsc::Sender<EngineMessage>;
type Inbound = mpsc::Receiver<HostMessage>;

trait Stream: AsyncRead + AsyncWrite + Unpin + Send + Sync {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send + Sync> Stream for T {}
type Framed = ironrdp_tokio::TokioFramed<Box<dyn Stream>>;

/// Déroule toute la session et renvoie la raison de sa fin.
pub async fn run(params: StartParams, inbound: &mut Inbound, outbound: &Outbound) -> EndReason {
    let _ = outbound.send(EngineMessage::Stage(Stage::Connecting)).await;
    let (clip_tx, mut clip_rx) = mpsc::unbounded_channel();
    let (framed, result) = match connect(&params, clip_tx, inbound, outbound).await {
        Ok(connected) => connected,
        Err(reason) => return reason,
    };
    drop(params);
    active_session(framed, result, inbound, outbound, &mut clip_rx).await
}

/// Client réseau de CredSSP : refuse tout (pas de Kerberos ni de KDC, règle 9 d'AGENTS.md).
struct NoNetwork;

impl NetworkClient for NoNetwork {
    async fn send(
        &mut self,
        _: &ironrdp_connector::sspi::generator::NetworkRequest,
    ) -> ironrdp_connector::ConnectorResult<Vec<u8>> {
        Err(ironrdp_connector::general_err!("réseau désactivé"))
    }
}

fn config(params: &StartParams) -> ironrdp_connector::Config {
    ironrdp_connector::Config {
        desktop_size: DesktopSize {
            width: params.width,
            height: params.height,
        },
        monitor_layout: None,
        desktop_scale_factor: 0,
        desktop_physical_size: None,
        desktop_orientation: None,
        device_scale_factor: None,
        monitor_extended_layout: None,
        relative_mouse_input: false,
        // NLA seule : ni écran de connexion graphique (TLS seul), ni sécurité RDP historique.
        enable_tls: false,
        enable_credssp: true,
        enable_standard_rdp_security: false,
        // Le mot de passe n'est placé qu'après l'acceptation du certificat (voir `connect`).
        credentials: Credentials::UsernamePassword {
            username: params.username.clone(),
            password: String::new(),
        },
        domain: (!params.domain.is_empty()).then(|| params.domain.clone()),
        client_build: 0,
        client_name: "Younji".to_owned(),
        keyboard_type: KeyboardType::IBM_ENHANCED,
        keyboard_subtype: 0,
        keyboard_functional_keys_count: 12,
        keyboard_layout: params.keyboard_layout,
        connection_type: ironrdp_pdu::gcc::ConnectionType::Lan,
        ime_file_name: String::new(),
        bitmap: Some(BitmapConfig {
            lossy_compression: true,
            color_depth: 32,
            codecs: ironrdp_pdu::rdp::capability_sets::client_codecs_capabilities(&[])
                .unwrap_or_default(),
        }),
        dig_product_id: String::new(),
        client_dir: "C:\\Windows\\System32\\mstscax.dll".to_owned(),
        alternate_shell: String::new(),
        work_dir: String::new(),
        remote_application_mode: false,
        rail_support_level: ironrdp_pdu::rdp::capability_sets::RailSupportLevel::empty(),
        platform: if cfg!(windows) {
            MajorPlatformType::WINDOWS
        } else {
            MajorPlatformType::UNIX
        },
        hardware_id: None,
        request_data: None,
        autologon: false,
        enable_audio_playback: false,
        enable_audio_capture: false,
        performance_flags: PerformanceFlags::default(),
        license_cache: None,
        timezone_info: TimezoneInfo::default(),
        compression_type: None,
        enable_server_pointer: false,
        // Pointeur dessiné dans l'image par IronRDP.
        pointer_software_rendering: true,
        multitransport_flags: None,
        support_dyn_vc_gfx_protocol: false,
    }
}

fn map_connector_error(error: &ConnectorError) -> EndReason {
    match error.kind() {
        ConnectorErrorKind::Credssp(_) | ConnectorErrorKind::AccessDenied => EndReason::AuthFailed,
        ConnectorErrorKind::Negotiation(_) => EndReason::NlaRequired,
        _ => EndReason::ProtocolError,
    }
}

async fn with_timeout<T>(
    duration: Duration,
    future: impl Future<Output = ironrdp_connector::ConnectorResult<T>>,
) -> Result<T, EndReason> {
    match tokio::time::timeout(duration, future).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(map_connector_error(&error)),
        Err(_) => Err(EndReason::Timeout),
    }
}

async fn tcp_connect(address: &str, port: u16) -> Result<(TcpStream, SocketAddr), EndReason> {
    let connect = async {
        let stream = TcpStream::connect((address, port)).await?;
        // Sans keepalive, un serveur coupé laisserait la session ouverte indéfiniment : la
        // connexion est refusée si le système ne peut pas les activer.
        crate::keepalive::enable(&stream)?;
        let local = stream.local_addr()?;
        Ok::<_, std::io::Error>((stream, local))
    };
    match tokio::time::timeout(CONNECT_TIMEOUT, connect).await {
        Ok(Ok(connected)) => Ok(connected),
        Ok(Err(_)) => Err(EndReason::ConnectFailed),
        Err(_) => Err(EndReason::Timeout),
    }
}

/// Attend la décision de Younji sur le certificat. Les autres messages sont ignorés, sauf la
/// fermeture.
async fn certificate_answer(inbound: &mut Inbound) -> Result<(), EndReason> {
    let wait = async {
        loop {
            match inbound.recv().await {
                Some(HostMessage::CertificateAnswer(true)) => return Ok(()),
                Some(HostMessage::CertificateAnswer(false)) => {
                    return Err(EndReason::CertificateRejected);
                }
                Some(HostMessage::Close) | None => return Err(EndReason::Closed),
                Some(_) => {}
            }
        }
    };
    tokio::time::timeout(CERTIFICATE_TIMEOUT, wait)
        .await
        .unwrap_or(Err(EndReason::Timeout))
}

async fn connect(
    params: &StartParams,
    clip_tx: mpsc::UnboundedSender<ClipboardRequest>,
    inbound: &mut Inbound,
    outbound: &Outbound,
) -> Result<(Framed, ironrdp_connector::ConnectionResult), EndReason> {
    let (stream, client_addr) = tcp_connect(&params.address, params.port).await?;
    let mut framed = ironrdp_tokio::TokioFramed::new(stream);

    let drdynvc =
        DrdynvcClient::new().with_dynamic_channel(DisplayControlClient::new(|_| Ok(Vec::new())));
    let mut connector = ClientConnector::new(config(params), client_addr)
        .with_static_channel(drdynvc)
        .with_static_channel(ironrdp_cliprdr::CliprdrClient::new(Box::new(Backend::new(
            clip_tx,
        ))));

    let should_upgrade = with_timeout(
        HANDSHAKE_TIMEOUT,
        ironrdp_tokio::connect_begin(&mut framed, &mut connector),
    )
    .await?;
    let (initial, leftover) = framed.into_inner();
    let tls = match tokio::time::timeout(
        HANDSHAKE_TIMEOUT,
        crate::tls::upgrade(initial, &params.address),
    )
    .await
    {
        Ok(Ok(upgraded)) => upgraded,
        Ok(Err(_)) => return Err(EndReason::TlsFailed),
        Err(_) => return Err(EndReason::Timeout),
    };

    // Empreinte du certificat feuille, tel que présenté (DER), et clé publique pour CredSSP.
    let leaf = tls
        .get_ref()
        .1
        .peer_certificates()
        .and_then(|certs| certs.first())
        .ok_or(EndReason::TlsFailed)?;
    let fingerprint: [u8; 32] = Sha256::digest(leaf.as_ref()).into();
    let server_public_key = {
        use x509_cert::der::Decode as _;
        let cert =
            x509_cert::Certificate::from_der(leaf.as_ref()).map_err(|_| EndReason::TlsFailed)?;
        ironrdp_tls::extract_tls_server_public_key(&cert)
            .ok_or(EndReason::TlsFailed)?
            .to_owned()
    };

    let _ = outbound.send(EngineMessage::Certificate(fingerprint)).await;
    certificate_answer(inbound).await?;

    // Certificat accepté : seulement maintenant, le mot de passe rejoint la configuration.
    connector.config.credentials = Credentials::UsernamePassword {
        username: params.username.clone(),
        password: String::clone(&params.password),
    };
    let _ = outbound
        .send(EngineMessage::Stage(Stage::Authenticating))
        .await;

    let upgraded = ironrdp_tokio::mark_as_upgraded(should_upgrade, &mut connector);
    let erased: Box<dyn Stream> = Box::new(tls);
    let mut framed = ironrdp_tokio::TokioFramed::new_with_leftover(erased, leftover);
    let outcome = with_timeout(
        HANDSHAKE_TIMEOUT,
        ironrdp_tokio::connect_finalize(
            upgraded,
            connector,
            &mut framed,
            &mut NoNetwork,
            ServerName::new(params.address.clone()),
            server_public_key,
            None,
        ),
    )
    .await?;
    // Pas de redirection de serveur : elle mènerait vers une machine non vérifiée.
    let result = outcome
        .into_connected()
        .map_err(|_| EndReason::ProtocolError)?;
    Ok((framed, result))
}

struct Session {
    stage: ActiveStage,
    image: DecodedImage,
    input: Database,
    damage: Damage,
    /// Texte local proposé au serveur (effacé à la libération).
    local_text: Option<Zeroizing<String>>,
}

impl Session {
    fn desktop(&self) -> (u16, u16) {
        (self.image.width(), self.image.height())
    }

    fn clipboard_frame(
        &mut self,
        make: impl FnOnce(
            &mut ironrdp_cliprdr::CliprdrClient,
            Option<&str>,
        ) -> Option<
            ironrdp_pdu::PduResult<SvcProcessorMessages<ironrdp_cliprdr::CliprdrClient>>,
        >,
    ) -> Option<Vec<u8>> {
        let text = self.local_text.clone();
        let cliprdr = self
            .stage
            .get_svc_processor_mut::<ironrdp_cliprdr::CliprdrClient>()?;
        let messages = make(cliprdr, text.as_deref().map(String::as_str))?.ok()?;
        self.stage.process_svc_processor_messages(messages).ok()
    }
}

async fn active_session(
    framed: Framed,
    result: ironrdp_connector::ConnectionResult,
    inbound: &mut Inbound,
    outbound: &Outbound,
    clip_rx: &mut mpsc::UnboundedReceiver<ClipboardRequest>,
) -> EndReason {
    let (mut reader, mut writer) = split_tokio_framed(framed);
    let desktop = result.desktop_size;
    let activation_factory = result.activation_factory;
    let mut session = Session {
        stage: ActiveStageBuilder {
            static_channels: result.static_channels,
            user_channel_id: result.user_channel_id,
            io_channel_id: result.io_channel_id,
            message_channel_id: result.message_channel_id,
            share_id: result.share_id,
            compression_type: result.compression_type,
            enable_server_pointer: result.enable_server_pointer,
            pointer_software_rendering: result.pointer_software_rendering,
        }
        .build(),
        image: DecodedImage::new(PixelFormat::RgbA32, desktop.width, desktop.height),
        input: Database::new(),
        damage: Damage::default(),
        local_text: None,
    };
    if !rdp_protocol::DESKTOP_RANGE.contains(&desktop.width)
        || !rdp_protocol::DESKTOP_RANGE.contains(&desktop.height)
    {
        return EndReason::ProtocolError;
    }
    let _ = outbound
        .send(EngineMessage::Connected {
            width: desktop.width,
            height: desktop.height,
        })
        .await;
    session.damage.add_all(desktop.width, desktop.height);

    let mut frame_tick = tokio::time::interval(FRAME_INTERVAL);
    frame_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut clipboard_tick = tokio::time::interval(Duration::from_secs(5));

    loop {
        let outputs: Vec<ActiveStageOutput> = tokio::select! {
            frame = reader.read_pdu() => {
                let (action, payload) = match frame {
                    Ok(frame) => frame,
                    // Keepalives sans réponse : serveur injoignable.
                    Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {
                        return EndReason::Timeout;
                    }
                    Err(_) => return EndReason::ServerClosed,
                };
                match session.stage.process(&mut session.image, action, &payload, None) {
                    Ok(outputs) => outputs,
                    Err(_) => return EndReason::ProtocolError,
                }
            }
            message = inbound.recv() => match message {
                None | Some(HostMessage::Close) => {
                    if let Ok(outputs) = session.stage.graceful_shutdown() {
                        for output in outputs {
                            if let ActiveStageOutput::ResponseFrame(frame) = output {
                                let _ = writer.write_all(&frame).await;
                            }
                        }
                    }
                    return EndReason::Closed;
                }
                Some(HostMessage::Input(events)) => {
                    let desktop = session.desktop();
                    let events = input::translate(&mut session.input, &events, desktop);
                    match session.stage.process_fastpath_input(&mut session.image, &events) {
                        Ok(outputs) => outputs,
                        Err(_) => return EndReason::ProtocolError,
                    }
                }
                Some(HostMessage::Resize { width, height }) => {
                    let (width, height) =
                        MonitorLayoutEntry::adjust_display_size(u32::from(width), u32::from(height));
                    // Sans canal d'affichage (serveur ancien), la taille reste celle d'origine :
                    // l'interface met l'image à l'échelle.
                    match session.stage.encode_resize(width, height, None, None) {
                        Some(Ok(frame)) => vec![ActiveStageOutput::ResponseFrame(frame)],
                        _ => Vec::new(),
                    }
                }
                Some(HostMessage::ClipboardText(ClipboardText(text))) => {
                    session.local_text = Some(text);
                    session
                        .clipboard_frame(|c, _| Some(c.initiate_copy(&clipboard::text_formats())))
                        .map(|f| vec![ActiveStageOutput::ResponseFrame(f)])
                        .unwrap_or_default()
                }
                // Hors connexion, ces messages n'ont pas de sens : ignorés.
                Some(HostMessage::Start(_) | HostMessage::CertificateAnswer(_)) => Vec::new(),
            },
            Some(request) = clip_rx.recv() => {
                let frame = match request {
                    ClipboardRequest::AnnounceLocal => session.clipboard_frame(|c, text| {
                        let formats = if text.is_some() { &clipboard::text_formats()[..] } else { &[] };
                        Some(c.initiate_copy(formats))
                    }),
                    ClipboardRequest::FetchRemoteText => session.clipboard_frame(|c, _| {
                        Some(c.initiate_paste(ironrdp_cliprdr::pdu::ClipboardFormatId::CF_UNICODETEXT))
                    }),
                    ClipboardRequest::SendLocalText => session.clipboard_frame(|c, text| {
                        let response = match text {
                            Some(text) => ironrdp_cliprdr::pdu::OwnedFormatDataResponse::new_data(
                                clipboard::encode_unicode_text(text).to_vec(),
                            ),
                            None => ironrdp_cliprdr::pdu::OwnedFormatDataResponse::new_error(),
                        };
                        Some(c.submit_format_data(response))
                    }),
                    ClipboardRequest::RemoteText(text) => {
                        let _ = outbound
                            .send(EngineMessage::ClipboardText(ClipboardText(text)))
                            .await;
                        None
                    }
                };
                frame.map(|f| vec![ActiveStageOutput::ResponseFrame(f)]).unwrap_or_default()
            }
            _ = clipboard_tick.tick() => {
                session
                    .clipboard_frame(|c, _| Some(c.drive_timeouts()))
                    .filter(|f| !f.is_empty())
                    .map(|f| vec![ActiveStageOutput::ResponseFrame(f)])
                    .unwrap_or_default()
            }
            _ = frame_tick.tick() => {
                if !session.damage.is_empty() {
                    let (width, height) = session.desktop();
                    let frames = session.damage.take_frames(
                        session.image.data(),
                        session.image.stride(),
                        width,
                        height,
                    );
                    for frame in frames {
                        if outbound.send(frame).await.is_err() {
                            return EndReason::Closed;
                        }
                    }
                }
                Vec::new()
            }
        };

        for output in outputs {
            match output {
                ActiveStageOutput::ResponseFrame(frame) => {
                    if writer.write_all(&frame).await.is_err() {
                        return EndReason::ServerClosed;
                    }
                }
                ActiveStageOutput::GraphicsUpdate(region) => {
                    session.damage.add_inclusive(
                        region.left,
                        region.top,
                        region.right,
                        region.bottom,
                    );
                }
                ActiveStageOutput::Terminate(_) => return EndReason::ServerClosed,
                ActiveStageOutput::DeactivateAll => {
                    // Séquence de désactivation-réactivation (changement de taille du bureau).
                    let mut activation = activation_factory.create();
                    let mut buf = WriteBuf::new();
                    loop {
                        let written =
                            match single_sequence_step_read(&mut reader, &mut activation, &mut buf)
                                .await
                            {
                                Ok(written) => written,
                                Err(_) => return EndReason::ProtocolError,
                            };
                        if written.size().is_some() && writer.write_all(buf.filled()).await.is_err()
                        {
                            return EndReason::ServerClosed;
                        }
                        if let ironrdp_connector::connection_activation::ConnectionActivationState::Finalized {
                            desktop_size,
                            share_id,
                            enable_server_pointer,
                            pointer_software_rendering,
                            static_channel_chunk_size,
                            ..
                        } = activation.connection_activation_state()
                        {
                            if !rdp_protocol::DESKTOP_RANGE.contains(&desktop_size.width)
                                || !rdp_protocol::DESKTOP_RANGE.contains(&desktop_size.height)
                            {
                                return EndReason::ProtocolError;
                            }
                            session.image = DecodedImage::new(
                                PixelFormat::RgbA32,
                                desktop_size.width,
                                desktop_size.height,
                            );
                            if !session.stage.reactivate(
                                activation.io_channel_id(),
                                activation.user_channel_id(),
                                share_id,
                                enable_server_pointer,
                                pointer_software_rendering,
                                static_channel_chunk_size,
                            ) {
                                return EndReason::ProtocolError;
                            }
                            let _ = outbound
                                .send(EngineMessage::Connected {
                                    width: desktop_size.width,
                                    height: desktop_size.height,
                                })
                                .await;
                            session.damage.add_all(desktop_size.width, desktop_size.height);
                            break;
                        }
                    }
                }
                // Pointeur rendu dans l'image ; fenêtres distantes, transports multiples et
                // redirections non pris en charge (refus implicite).
                _ => {}
            }
        }
    }
}
