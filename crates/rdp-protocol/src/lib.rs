//! Protocole entre Younji et son moteur RDP (`younji-rdp`), processus séparé (ADR-044).
//!
//! Le moteur traite des données envoyées par un serveur RDP **non fiable** : Younji considère
//! donc chacun de ses messages comme une entrée à valider (tailles, bornes, codes connus), au même
//! titre qu'une donnée réseau. Le moteur valide de même ce que Younji lui envoie.
//!
//! Format : `longueur (u32 LE) | étiquette (u8) | champs`. Entiers en petit-boutiste, chaînes en
//! `u32 LE + UTF-8`. Un message dépasse au plus [`MAX_MESSAGE_LEN`] octets.

use std::fmt;

use zeroize::Zeroizing;

/// Taille maximale du corps d'un message.
pub const MAX_MESSAGE_LEN: usize = 16 * 1024 * 1024;
/// Taille maximale d'un texte de presse-papiers (octets UTF-8).
pub const MAX_CLIPBOARD_LEN: usize = 1024 * 1024;
/// Nombre maximal d'événements d'entrée par message.
pub const MAX_INPUT_EVENTS: usize = 128;
/// Longueur maximale d'une adresse, d'un utilisateur ou d'un domaine.
pub const MAX_FIELD_LEN: usize = 256;
/// Longueur maximale d'un mot de passe (octets).
pub const MAX_PASSWORD_LEN: usize = 1024;
/// Dimensions admises pour le bureau distant (MS-RDPEDISP : 200 à 8192).
pub const DESKTOP_RANGE: std::ops::RangeInclusive<u16> = 200..=8192;

/// Erreur de décodage : message mal formé, hors bornes ou inconnu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("message du protocole RDP invalide")]
pub struct ProtocolError;

type Result<T> = std::result::Result<T, ProtocolError>;

/// Lit la longueur annoncée d'un message et vérifie qu'elle est admise.
pub fn body_len(prefix: [u8; 4]) -> Result<usize> {
    let len = usize::try_from(u32::from_le_bytes(prefix)).map_err(|_| ProtocolError)?;
    if len == 0 || len > MAX_MESSAGE_LEN {
        return Err(ProtocolError);
    }
    Ok(len)
}

// ---------------------------------------------------------------------------------------------
// Messages de Younji vers le moteur
// ---------------------------------------------------------------------------------------------

/// Paramètres de connexion. Le mot de passe n'apparaît jamais dans `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct StartParams {
    /// Adresse du serveur (nom d'hôte ou IP, déjà validée par Younji).
    pub address: String,
    /// Port TCP.
    pub port: u16,
    /// Utilisateur.
    pub username: String,
    /// Domaine (vide si aucun).
    pub domain: String,
    /// Mot de passe (effacé de la mémoire à la libération).
    pub password: Zeroizing<String>,
    /// Largeur initiale du bureau.
    pub width: u16,
    /// Hauteur initiale du bureau.
    pub height: u16,
    /// Disposition du clavier (identifiant Windows, ex. 0x040C pour le français).
    pub keyboard_layout: u32,
}

impl fmt::Debug for StartParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StartParams")
            .field("port", &self.port)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("keyboard_layout", &self.keyboard_layout)
            .finish_non_exhaustive()
    }
}

/// Texte du presse-papiers (peut contenir un secret copié) : effacé de la mémoire à la
/// libération, jamais affiché par `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct ClipboardText(pub Zeroizing<String>);

impl fmt::Debug for ClipboardText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ClipboardText({} octets)", self.0.len())
    }
}

/// Bouton de souris.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    /// Gauche.
    Left,
    /// Droit.
    Right,
    /// Milieu.
    Middle,
    /// Bouton supplémentaire 1 (précédent).
    X1,
    /// Bouton supplémentaire 2 (suivant).
    X2,
}

/// Événement d'entrée (codes physiques : la disposition est appliquée par le serveur).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEvent {
    /// Touche enfoncée ou relâchée (scancode PC/AT, jeu 1).
    Key {
        /// Scancode (1 à 0x7F).
        scancode: u8,
        /// Préfixe 0xE0 (touches étendues : flèches, Ctrl droit…).
        extended: bool,
        /// Vrai si enfoncée.
        pressed: bool,
    },
    /// Position absolue du pointeur, en pixels du bureau distant.
    MouseMove {
        /// Abscisse.
        x: u16,
        /// Ordonnée.
        y: u16,
    },
    /// Bouton enfoncé ou relâché.
    MouseButton {
        /// Bouton.
        button: MouseButton,
        /// Vrai si enfoncé.
        pressed: bool,
    },
    /// Molette (unités de 120 par cran, bornées).
    Wheel {
        /// Rotation signée.
        delta: i16,
        /// Molette horizontale.
        horizontal: bool,
    },
    /// Relâche toutes les touches et tous les boutons (perte du focus).
    ReleaseAll,
}

/// Message de Younji vers le moteur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostMessage {
    /// Ouvre la connexion (premier message, une seule fois).
    Start(StartParams),
    /// Décision sur le certificat présenté (TOFU, tranché par Younji).
    CertificateAnswer(bool),
    /// Événements d'entrée.
    Input(Vec<InputEvent>),
    /// Nouvelle taille souhaitée pour le bureau.
    Resize {
        /// Largeur.
        width: u16,
        /// Hauteur.
        height: u16,
    },
    /// Texte du presse-papiers local proposé au serveur.
    ClipboardText(ClipboardText),
    /// Fermeture demandée.
    Close,
}

// ---------------------------------------------------------------------------------------------
// Messages du moteur vers Younji
// ---------------------------------------------------------------------------------------------

/// Étape de la connexion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Connexion TCP et négociation.
    Connecting,
    /// Authentification NLA (CredSSP) en cours.
    Authenticating,
}

/// Raison de la fin d'une session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    /// Fermée à la demande de Younji.
    Closed,
    /// Fermée par le serveur (déconnexion, fermeture de session).
    ServerClosed,
    /// Serveur injoignable ou connexion refusée.
    ConnectFailed,
    /// Le serveur n'accepte pas NLA (CredSSP), seule méthode autorisée.
    NlaRequired,
    /// Négociation TLS impossible.
    TlsFailed,
    /// Authentification refusée.
    AuthFailed,
    /// Certificat refusé par Younji ou par l'utilisateur.
    CertificateRejected,
    /// Délai dépassé.
    Timeout,
    /// Erreur de protocole (serveur ou moteur).
    ProtocolError,
}

impl EndReason {
    const ALL: [Self; 9] = [
        Self::Closed,
        Self::ServerClosed,
        Self::ConnectFailed,
        Self::NlaRequired,
        Self::TlsFailed,
        Self::AuthFailed,
        Self::CertificateRejected,
        Self::Timeout,
        Self::ProtocolError,
    ];

    fn to_u8(self) -> u8 {
        Self::ALL.iter().position(|r| *r == self).unwrap_or(0) as u8
    }

    fn from_u8(value: u8) -> Result<Self> {
        Self::ALL
            .get(usize::from(value))
            .copied()
            .ok_or(ProtocolError)
    }
}

/// Message du moteur vers Younji.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineMessage {
    /// Avancement de la connexion.
    Stage(Stage),
    /// Empreinte SHA-256 du certificat feuille présenté par le serveur. Le moteur attend
    /// [`HostMessage::CertificateAnswer`] avant d'envoyer le moindre identifiant.
    Certificate([u8; 32]),
    /// Session active (ou bureau redimensionné) : taille du bureau.
    Connected {
        /// Largeur.
        width: u16,
        /// Hauteur.
        height: u16,
    },
    /// Région modifiée de l'image, en RGBA (4 octets par pixel, lignes contiguës).
    Frame {
        /// Abscisse du coin supérieur gauche.
        x: u16,
        /// Ordonnée du coin supérieur gauche.
        y: u16,
        /// Largeur.
        width: u16,
        /// Hauteur.
        height: u16,
        /// Pixels.
        rgba: Vec<u8>,
    },
    /// Texte copié sur le serveur.
    ClipboardText(ClipboardText),
    /// Fin de la session (dernier message).
    Ended(EndReason),
}

// ---------------------------------------------------------------------------------------------
// Encodage
// ---------------------------------------------------------------------------------------------

struct Writer(Vec<u8>);

impl Writer {
    fn new(tag: u8) -> Self {
        let mut buf = Vec::with_capacity(64);
        buf.extend_from_slice(&[0; 4]);
        buf.push(tag);
        Self(buf)
    }
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn bool(&mut self, v: bool) {
        self.0.push(u8::from(v));
    }
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn i16(&mut self, v: i16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn bytes(&mut self, v: &[u8]) {
        // Les appelants n'encodent que des données bornées bien en deçà de u32::MAX.
        self.u32(u32::try_from(v.len()).unwrap_or(u32::MAX));
        self.0.extend_from_slice(v);
    }
    fn finish(mut self) -> Zeroizing<Vec<u8>> {
        let len = u32::try_from(self.0.len() - 4).unwrap_or(u32::MAX);
        self.0[..4].copy_from_slice(&len.to_le_bytes());
        // Le tampon peut contenir un mot de passe ou du texte du presse-papiers.
        Zeroizing::new(self.0)
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if self.0.len() < n {
            return Err(ProtocolError);
        }
        let (head, tail) = self.0.split_at(n);
        self.0 = tail;
        Ok(head)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn bool(&mut self) -> Result<bool> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(ProtocolError),
        }
    }
    fn u16(&mut self) -> Result<u16> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn i16(&mut self) -> Result<i16> {
        let b = self.take(2)?;
        Ok(i16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Result<u32> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn bytes(&mut self, max: usize) -> Result<&'a [u8]> {
        let len = usize::try_from(self.u32()?).map_err(|_| ProtocolError)?;
        if len > max {
            return Err(ProtocolError);
        }
        self.take(len)
    }
    fn string(&mut self, max: usize) -> Result<String> {
        let raw = self.bytes(max)?;
        std::str::from_utf8(raw)
            .map(str::to_owned)
            .map_err(|_| ProtocolError)
    }
    fn secret(&mut self, max: usize) -> Result<Zeroizing<String>> {
        let raw = self.bytes(max)?;
        std::str::from_utf8(raw)
            .map(|s| Zeroizing::new(s.to_owned()))
            .map_err(|_| ProtocolError)
    }
    fn end(self) -> Result<()> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(ProtocolError)
        }
    }
}

fn check_desktop(width: u16, height: u16) -> Result<()> {
    if DESKTOP_RANGE.contains(&width) && DESKTOP_RANGE.contains(&height) {
        Ok(())
    } else {
        Err(ProtocolError)
    }
}

fn check_field(text: &str) -> Result<()> {
    if text.len() <= MAX_FIELD_LEN && !text.chars().any(char::is_control) {
        Ok(())
    } else {
        Err(ProtocolError)
    }
}

impl MouseButton {
    const ALL: [Self; 5] = [Self::Left, Self::Right, Self::Middle, Self::X1, Self::X2];
    fn to_u8(self) -> u8 {
        Self::ALL.iter().position(|b| *b == self).unwrap_or(0) as u8
    }
    fn from_u8(value: u8) -> Result<Self> {
        Self::ALL
            .get(usize::from(value))
            .copied()
            .ok_or(ProtocolError)
    }
}

impl InputEvent {
    /// Vérifie les bornes d'un événement.
    pub fn check(&self) -> Result<()> {
        match *self {
            Self::Key { scancode, .. } if scancode == 0 || scancode > 0x7F => Err(ProtocolError),
            Self::MouseMove { x, y } if x >= 8192 || y >= 8192 => Err(ProtocolError),
            Self::Wheel { delta, .. } if !(-1200..=1200).contains(&delta) => Err(ProtocolError),
            _ => Ok(()),
        }
    }

    fn write(&self, w: &mut Writer) {
        match *self {
            Self::Key {
                scancode,
                extended,
                pressed,
            } => {
                w.u8(1);
                w.u8(scancode);
                w.bool(extended);
                w.bool(pressed);
            }
            Self::MouseMove { x, y } => {
                w.u8(2);
                w.u16(x);
                w.u16(y);
            }
            Self::MouseButton { button, pressed } => {
                w.u8(3);
                w.u8(button.to_u8());
                w.bool(pressed);
            }
            Self::Wheel { delta, horizontal } => {
                w.u8(4);
                w.i16(delta);
                w.bool(horizontal);
            }
            Self::ReleaseAll => w.u8(5),
        }
    }

    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let event = match r.u8()? {
            1 => Self::Key {
                scancode: r.u8()?,
                extended: r.bool()?,
                pressed: r.bool()?,
            },
            2 => Self::MouseMove {
                x: r.u16()?,
                y: r.u16()?,
            },
            3 => Self::MouseButton {
                button: MouseButton::from_u8(r.u8()?)?,
                pressed: r.bool()?,
            },
            4 => Self::Wheel {
                delta: r.i16()?,
                horizontal: r.bool()?,
            },
            5 => Self::ReleaseAll,
            _ => return Err(ProtocolError),
        };
        event.check()?;
        Ok(event)
    }
}

impl HostMessage {
    /// Encode le message (préfixe de longueur compris).
    pub fn encode(&self) -> Zeroizing<Vec<u8>> {
        match self {
            Self::Start(p) => {
                let mut w = Writer::new(1);
                w.bytes(p.address.as_bytes());
                w.u16(p.port);
                w.bytes(p.username.as_bytes());
                w.bytes(p.domain.as_bytes());
                w.bytes(p.password.as_bytes());
                w.u16(p.width);
                w.u16(p.height);
                w.u32(p.keyboard_layout);
                w.finish()
            }
            Self::CertificateAnswer(accept) => {
                let mut w = Writer::new(2);
                w.bool(*accept);
                w.finish()
            }
            Self::Input(events) => {
                let mut w = Writer::new(3);
                w.u16(u16::try_from(events.len()).unwrap_or(u16::MAX));
                for event in events {
                    event.write(&mut w);
                }
                w.finish()
            }
            Self::Resize { width, height } => {
                let mut w = Writer::new(4);
                w.u16(*width);
                w.u16(*height);
                w.finish()
            }
            Self::ClipboardText(ClipboardText(text)) => {
                let mut w = Writer::new(5);
                w.bytes(text.as_bytes());
                w.finish()
            }
            Self::Close => Writer::new(6).finish(),
        }
    }

    /// Décode et valide un corps de message (sans le préfixe de longueur).
    pub fn decode(body: &[u8]) -> Result<Self> {
        let mut r = Reader(body);
        let message = match r.u8()? {
            1 => {
                let params = StartParams {
                    address: r.string(MAX_FIELD_LEN)?,
                    port: r.u16()?,
                    username: r.string(MAX_FIELD_LEN)?,
                    domain: r.string(MAX_FIELD_LEN)?,
                    password: r.secret(MAX_PASSWORD_LEN)?,
                    width: r.u16()?,
                    height: r.u16()?,
                    keyboard_layout: r.u32()?,
                };
                check_field(&params.address)?;
                check_field(&params.username)?;
                check_field(&params.domain)?;
                check_desktop(params.width, params.height)?;
                if params.address.is_empty() || params.port == 0 || params.username.is_empty() {
                    return Err(ProtocolError);
                }
                Self::Start(params)
            }
            2 => Self::CertificateAnswer(r.bool()?),
            3 => {
                let count = usize::from(r.u16()?);
                if count == 0 || count > MAX_INPUT_EVENTS {
                    return Err(ProtocolError);
                }
                let mut events = Vec::with_capacity(count);
                for _ in 0..count {
                    events.push(InputEvent::read(&mut r)?);
                }
                Self::Input(events)
            }
            4 => {
                let (width, height) = (r.u16()?, r.u16()?);
                check_desktop(width, height)?;
                Self::Resize { width, height }
            }
            5 => Self::ClipboardText(ClipboardText(r.secret(MAX_CLIPBOARD_LEN)?)),
            6 => Self::Close,
            _ => return Err(ProtocolError),
        };
        r.end()?;
        Ok(message)
    }
}

impl EngineMessage {
    /// Encode le message (préfixe de longueur compris).
    pub fn encode(&self) -> Zeroizing<Vec<u8>> {
        match self {
            Self::Stage(stage) => {
                let mut w = Writer::new(1);
                w.u8(match stage {
                    Stage::Connecting => 0,
                    Stage::Authenticating => 1,
                });
                w.finish()
            }
            Self::Certificate(sha256) => {
                let mut w = Writer::new(2);
                w.0.extend_from_slice(sha256);
                w.finish()
            }
            Self::Connected { width, height } => {
                let mut w = Writer::new(3);
                w.u16(*width);
                w.u16(*height);
                w.finish()
            }
            Self::Frame {
                x,
                y,
                width,
                height,
                rgba,
            } => {
                let mut w = Writer::new(4);
                w.u16(*x);
                w.u16(*y);
                w.u16(*width);
                w.u16(*height);
                w.bytes(rgba);
                w.finish()
            }
            Self::ClipboardText(ClipboardText(text)) => {
                let mut w = Writer::new(5);
                w.bytes(text.as_bytes());
                w.finish()
            }
            Self::Ended(reason) => {
                let mut w = Writer::new(6);
                w.u8(reason.to_u8());
                w.finish()
            }
        }
    }

    /// Décode et valide un corps de message (sans le préfixe de longueur). Les bornes de la
    /// région par rapport au bureau courant sont vérifiées par l'appelant, qui connaît sa taille.
    pub fn decode(body: &[u8]) -> Result<Self> {
        let mut r = Reader(body);
        let message = match r.u8()? {
            1 => Self::Stage(match r.u8()? {
                0 => Stage::Connecting,
                1 => Stage::Authenticating,
                _ => return Err(ProtocolError),
            }),
            2 => {
                let raw = r.take(32)?;
                let mut sha256 = [0; 32];
                sha256.copy_from_slice(raw);
                Self::Certificate(sha256)
            }
            3 => {
                let (width, height) = (r.u16()?, r.u16()?);
                check_desktop(width, height)?;
                Self::Connected { width, height }
            }
            4 => {
                let (x, y, width, height) = (r.u16()?, r.u16()?, r.u16()?, r.u16()?);
                let rgba = r.bytes(MAX_MESSAGE_LEN)?.to_vec();
                let expected = usize::from(width) * usize::from(height) * 4;
                if width == 0 || height == 0 || rgba.len() != expected {
                    return Err(ProtocolError);
                }
                Self::Frame {
                    x,
                    y,
                    width,
                    height,
                    rgba,
                }
            }
            5 => Self::ClipboardText(ClipboardText(r.secret(MAX_CLIPBOARD_LEN)?)),
            6 => Self::Ended(EndReason::from_u8(r.u8()?)?),
            _ => return Err(ProtocolError),
        };
        r.end()?;
        Ok(message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(encoded: &[u8]) -> &[u8] {
        let len = body_len(encoded[..4].try_into().unwrap()).unwrap();
        assert_eq!(len, encoded.len() - 4);
        &encoded[4..]
    }

    fn start() -> StartParams {
        StartParams {
            address: "win.lab".into(),
            port: 3389,
            username: "alice".into(),
            domain: "LAB".into(),
            password: Zeroizing::new("Mot de passe très secret".into()),
            width: 1280,
            height: 720,
            keyboard_layout: 0x040C,
        }
    }

    #[test]
    fn host_messages_round_trip() {
        let messages = [
            HostMessage::Start(start()),
            HostMessage::CertificateAnswer(true),
            HostMessage::Input(vec![
                InputEvent::Key {
                    scancode: 0x10,
                    extended: false,
                    pressed: true,
                },
                InputEvent::MouseMove { x: 10, y: 20 },
                InputEvent::MouseButton {
                    button: MouseButton::X2,
                    pressed: false,
                },
                InputEvent::Wheel {
                    delta: -120,
                    horizontal: true,
                },
                InputEvent::ReleaseAll,
            ]),
            HostMessage::Resize {
                width: 1920,
                height: 1080,
            },
            HostMessage::ClipboardText(ClipboardText(Zeroizing::new("héllo\r\nmonde".into()))),
            HostMessage::Close,
        ];
        for message in messages {
            let encoded = message.encode();
            assert_eq!(HostMessage::decode(body(&encoded)).unwrap(), message);
        }
    }

    #[test]
    fn engine_messages_round_trip() {
        let messages = [
            EngineMessage::Stage(Stage::Authenticating),
            EngineMessage::Certificate([7; 32]),
            EngineMessage::Connected {
                width: 1024,
                height: 768,
            },
            EngineMessage::Frame {
                x: 1,
                y: 2,
                width: 2,
                height: 1,
                rgba: vec![1, 2, 3, 4, 5, 6, 7, 8],
            },
            EngineMessage::ClipboardText(ClipboardText(Zeroizing::new("copié".into()))),
            EngineMessage::Ended(EndReason::CertificateRejected),
        ];
        for message in messages {
            let encoded = message.encode();
            assert_eq!(EngineMessage::decode(body(&encoded)).unwrap(), message);
        }
    }

    #[test]
    fn lengths_are_bounded() {
        assert!(body_len(0u32.to_le_bytes()).is_err());
        assert!(body_len((MAX_MESSAGE_LEN as u32 + 1).to_le_bytes()).is_err());
        assert_eq!(body_len(5u32.to_le_bytes()), Ok(5));
    }

    #[test]
    fn malformed_or_out_of_range_messages_are_rejected() {
        // Étiquette inconnue, octets en trop, booléen invalide.
        assert!(HostMessage::decode(&[99]).is_err());
        assert!(HostMessage::decode(&[6, 0]).is_err());
        assert!(HostMessage::decode(&[2, 2]).is_err());
        // Bureau hors bornes.
        let encoded = HostMessage::Resize {
            width: 100,
            height: 720,
        }
        .encode();
        assert!(HostMessage::decode(body(&encoded)).is_err());
        // Événements : scancode nul, lot vide ou trop grand.
        let encoded = HostMessage::Input(vec![InputEvent::Key {
            scancode: 0,
            extended: false,
            pressed: true,
        }])
        .encode();
        assert!(HostMessage::decode(body(&encoded)).is_err());
        assert!(HostMessage::decode(body(&HostMessage::Input(vec![]).encode())).is_err());
        let many = vec![InputEvent::ReleaseAll; MAX_INPUT_EVENTS + 1];
        assert!(HostMessage::decode(body(&HostMessage::Input(many).encode())).is_err());
        // Paramètres : retour à la ligne dans l'utilisateur, adresse vide.
        let mut params = start();
        params.username = "alice\nbob".into();
        assert!(HostMessage::decode(body(&HostMessage::Start(params).encode())).is_err());
        let mut params = start();
        params.address = String::new();
        assert!(HostMessage::decode(body(&HostMessage::Start(params).encode())).is_err());
        // Région dont la taille ne correspond pas aux pixels.
        let encoded = EngineMessage::Frame {
            x: 0,
            y: 0,
            width: 2,
            height: 2,
            rgba: vec![0; 4],
        }
        .encode();
        assert!(EngineMessage::decode(body(&encoded)).is_err());
        // Raison de fin inconnue, texte non UTF-8.
        assert!(EngineMessage::decode(&[6, 200]).is_err());
        assert!(EngineMessage::decode(&[5, 2, 0, 0, 0, 0xFF, 0xFE]).is_err());
        // Message tronqué.
        assert!(EngineMessage::decode(&[3, 0]).is_err());
    }

    #[test]
    fn debug_never_shows_the_password() {
        let shown = format!("{:?}", HostMessage::Start(start()));
        assert!(!shown.contains("secret"));
        assert!(!shown.contains("alice"));
        let shown = format!(
            "{:?}",
            EngineMessage::ClipboardText(ClipboardText(Zeroizing::new("hunter2".into())))
        );
        assert!(!shown.contains("hunter2"));
    }
}
