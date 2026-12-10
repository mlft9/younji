//! Erreurs de la crate. Chaque variante correspond à un code stable (`rdp.*`), traduit côté
//! interface par la clé `errors.<code>`. Aucune variante ne transporte de secret ni d'entrée.

/// Erreur du lancement RDP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RdpError {
    /// Adresse invalide.
    #[error("adresse invalide")]
    InvalidAddress,
    /// Port invalide.
    #[error("port invalide")]
    InvalidPort,
    /// Utilisateur invalide (vide, trop long, caractères interdits).
    #[error("utilisateur invalide")]
    InvalidUsername,
    /// Domaine invalide.
    #[error("domaine invalide")]
    InvalidDomain,
    /// Résolution hors bornes.
    #[error("résolution invalide")]
    InvalidResolution,
    /// Mot de passe trop long ou contenant un retour à la ligne.
    #[error("mot de passe inutilisable")]
    InvalidPassword,
    /// Aucun client RDP trouvé (mstsc, xfreerdp3).
    #[error("client RDP introuvable")]
    ClientNotFound,
    /// Mot de passe requis (FreeRDP ne peut pas le demander sans terminal).
    #[error("mot de passe requis")]
    PasswordRequired,
    /// Écriture de l'identifiant dans le gestionnaire d'identifiants impossible.
    #[error("identifiant temporaire impossible à créer")]
    CredentialFailed,
    /// Fichier temporaire impossible à créer.
    #[error("fichier temporaire impossible à créer")]
    TempFileFailed,
    /// Un lancement vers ce serveur est déjà en cours (identifiant temporaire encore présent).
    #[error("lancement déjà en cours")]
    Busy,
    /// Le client n'a pas pu être lancé.
    #[error("lancement du client impossible")]
    LaunchFailed,
    /// Moteur RDP intégré introuvable ou impossible à lancer.
    #[error("moteur RDP introuvable")]
    EngineNotFound,
    /// Le moteur RDP s'est arrêté ou a envoyé un message invalide.
    #[error("moteur RDP défaillant")]
    EngineFailed,
    /// Session RDP intégrée déjà terminée.
    #[error("session RDP terminée")]
    SessionClosed,
    /// Événement d'entrée, taille ou texte hors bornes.
    #[error("entrée RDP invalide")]
    InvalidInput,
    /// Aucune décision de certificat n'est attendue.
    #[error("aucune décision de certificat attendue")]
    NoPendingCertificate,
    /// Le certificat du serveur a changé depuis la dernière connexion : connexion refusée.
    #[error("certificat du serveur modifié")]
    CertificateChanged,
    /// Certificat refusé par l'utilisateur (ou décision non prise à temps).
    #[error("certificat refusé")]
    CertificateRejected,
    /// Le certificat n'a pas pu être enregistré (coffre verrouillé, limite atteinte).
    #[error("certificat non enregistré")]
    CertificateStoreFailed,
    /// Serveur injoignable ou connexion refusée.
    #[error("serveur injoignable")]
    ConnectFailed,
    /// Le serveur n'accepte pas NLA, seule méthode autorisée.
    #[error("NLA requise")]
    NlaRequired,
    /// Négociation TLS impossible.
    #[error("échec TLS")]
    TlsFailed,
    /// Identifiants refusés par le serveur.
    #[error("authentification refusée")]
    AuthFailed,
    /// Délai dépassé.
    #[error("délai dépassé")]
    Timeout,
    /// Erreur de protocole RDP.
    #[error("erreur de protocole RDP")]
    ProtocolError,
    /// Session fermée par le serveur.
    #[error("session fermée par le serveur")]
    ServerClosed,
}

impl RdpError {
    /// Toutes les variantes (test des traductions).
    pub const ALL: [Self; 27] = [
        Self::InvalidAddress,
        Self::InvalidPort,
        Self::InvalidUsername,
        Self::InvalidDomain,
        Self::InvalidResolution,
        Self::InvalidPassword,
        Self::ClientNotFound,
        Self::PasswordRequired,
        Self::CredentialFailed,
        Self::TempFileFailed,
        Self::Busy,
        Self::LaunchFailed,
        Self::EngineNotFound,
        Self::EngineFailed,
        Self::SessionClosed,
        Self::InvalidInput,
        Self::NoPendingCertificate,
        Self::CertificateChanged,
        Self::CertificateRejected,
        Self::CertificateStoreFailed,
        Self::ConnectFailed,
        Self::NlaRequired,
        Self::TlsFailed,
        Self::AuthFailed,
        Self::Timeout,
        Self::ProtocolError,
        Self::ServerClosed,
    ];

    /// Code stable, clé i18n `errors.<code>`.
    pub fn code(self) -> &'static str {
        match self {
            Self::InvalidAddress => "rdp.invalid_address",
            Self::InvalidPort => "rdp.invalid_port",
            Self::InvalidUsername => "rdp.invalid_username",
            Self::InvalidDomain => "rdp.invalid_domain",
            Self::InvalidResolution => "rdp.invalid_resolution",
            Self::InvalidPassword => "rdp.invalid_password",
            Self::ClientNotFound => "rdp.client_not_found",
            Self::PasswordRequired => "rdp.password_required",
            Self::CredentialFailed => "rdp.credential_failed",
            Self::TempFileFailed => "rdp.temp_file_failed",
            Self::Busy => "rdp.busy",
            Self::LaunchFailed => "rdp.launch_failed",
            Self::EngineNotFound => "rdp.engine_not_found",
            Self::EngineFailed => "rdp.engine_failed",
            Self::SessionClosed => "rdp.session_closed",
            Self::InvalidInput => "rdp.invalid_input",
            Self::NoPendingCertificate => "rdp.no_pending_certificate",
            Self::CertificateChanged => "rdp.certificate_changed",
            Self::CertificateRejected => "rdp.certificate_rejected",
            Self::CertificateStoreFailed => "rdp.certificate_store_failed",
            Self::ConnectFailed => "rdp.connect_failed",
            Self::NlaRequired => "rdp.nla_required",
            Self::TlsFailed => "rdp.tls_failed",
            Self::AuthFailed => "rdp.auth_failed",
            Self::Timeout => "rdp.timeout",
            Self::ProtocolError => "rdp.protocol_error",
            Self::ServerClosed => "rdp.server_closed",
        }
    }
}
