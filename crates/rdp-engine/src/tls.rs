//! Passage en TLS de la connexion RDP (SECURITE.md §4.3).
//!
//! On n'utilise pas `ironrdp_tls::upgrade` : son mode par défaut accepte n'importe quel
//! certificat **et** n'importe quelle signature de handshake, ce qui permet à un attaquant
//! placé sur le réseau de rejouer le vrai certificat du serveur sans en détenir la clé privée
//! (le TOFU ne protégerait alors plus rien). Il active aussi `SSLKEYLOGFILE`.
//!
//! Ici :
//! - le certificat n'est pas validé par une autorité (serveurs RDP autosignés) : c'est Younji
//!   qui tranche ensuite, par empreinte (TOFU) ;
//! - les signatures TLS 1.2 et 1.3 du handshake **sont vérifiées** avec la clé publique du
//!   certificat présenté : le serveur prouve qu'il détient la clé privée correspondante ;
//! - échange de clés hybride post-quantique `X25519MLKEM768` proposé en premier (TLS 1.3,
//!   ADR-056), puis X25519 et ECDHE classiques si le serveur ne le gère pas ;
//! - algorithmes de signature de la pile aws-lc-rs de rustls (aucun SHA-1) ;
//! - pas de journal des clés de session, pas de reprise de session.

use std::io;
use std::sync::Arc;

use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt as _};
use tokio_rustls::rustls::client::danger::{
    HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier,
};
use tokio_rustls::rustls::crypto::{
    CryptoProvider, SupportedKxGroup, WebPkiSupportedAlgorithms, aws_lc_rs, verify_tls12_signature,
    verify_tls13_signature,
};
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use tokio_rustls::rustls::{
    ClientConfig, DigitallySignedStruct, Error as TlsError, SignatureScheme, client::Resumption,
};

/// Flux TLS côté client.
pub type TlsStream<S> = tokio_rustls::client::TlsStream<S>;

/// Vérificateur « TOFU » : accepte le certificat, vérifie les signatures du handshake.
#[derive(Debug)]
struct TofuVerifier {
    algorithms: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for TofuVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        // Décision déléguée à Younji (empreinte SHA-256 du certificat feuille, TOFU).
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        verify_tls12_signature(message, cert, dss, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

/// Groupes d'échange de clés, du plus préféré au moins préféré (ADR-056).
///
/// Liste explicite plutôt que les défauts de rustls, qui évoluent d'une version à l'autre.
/// L'hybride `X25519MLKEM768` (TLS 1.3 seulement) reste au moins aussi sûr que X25519 seul ;
/// ML-KEM n'est jamais proposé sans X25519. Un serveur qui ne le gère pas (TLS 1.2, Windows
/// sans le correctif ou sans activation) négocie X25519 ou ECDHE NIST, comme avant.
const KX_GROUPS: &[&dyn SupportedKxGroup] = &[
    aws_lc_rs::kx_group::X25519MLKEM768,
    aws_lc_rs::kx_group::X25519,
    aws_lc_rs::kx_group::SECP256R1,
    aws_lc_rs::kx_group::SECP384R1,
];

/// Pile cryptographique aws-lc-rs, avec la liste explicite de groupes d'échange de clés.
fn provider() -> Arc<CryptoProvider> {
    Arc::new(CryptoProvider {
        kx_groups: KX_GROUPS.to_vec(),
        ..aws_lc_rs::default_provider()
    })
}

/// Configuration TLS du client RDP.
pub fn client_config() -> Result<ClientConfig, TlsError> {
    let provider = provider();
    let verifier = Arc::new(TofuVerifier {
        algorithms: provider.signature_verification_algorithms,
    });
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    // Pas de `key_log` (valeur par défaut : aucun journal) ; pas de reprise de session.
    config.resumption = Resumption::disabled();
    Ok(config)
}

/// Passe `stream` en TLS vers `server_name` (nom ou adresse IP).
pub async fn upgrade<S>(stream: S, server_name: &str) -> io::Result<TlsStream<S>>
where
    S: Unpin + AsyncRead + AsyncWrite,
{
    let config = Arc::new(client_config().map_err(io::Error::other)?);
    let domain = ServerName::try_from(server_name.to_owned()).map_err(io::Error::other)?;
    let mut tls = tokio_rustls::TlsConnector::from(config)
        .connect(domain, stream)
        .await?;
    tls.flush().await?;
    Ok(tls)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_rustls::rustls::ServerConfig;
    use tokio_rustls::rustls::server::{ClientHello, ResolvesServerCert};
    use tokio_rustls::rustls::sign::CertifiedKey;

    /// Résolveur qui présente un certificat avec une clé de signature arbitraire, même si elle
    /// ne correspond pas au certificat (cas d'un attaquant qui rejoue le vrai certificat).
    #[derive(Debug)]
    struct Fixed(Arc<CertifiedKey>);

    impl ResolvesServerCert for Fixed {
        fn resolve(&self, _hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
            Some(Arc::clone(&self.0))
        }
    }

    /// Clés générées à l'exécution : aucune clé privée dans le dépôt.
    fn certified(cert_key: &rcgen::KeyPair, signing_key: &rcgen::KeyPair) -> Arc<CertifiedKey> {
        let params = rcgen::CertificateParams::new(vec!["rdp.test".to_owned()]).unwrap();
        let cert = params.self_signed(cert_key).unwrap();
        let der =
            tokio_rustls::rustls::pki_types::PrivateKeyDer::try_from(signing_key.serialize_der())
                .unwrap();
        let signer = provider().key_provider.load_private_key(der).unwrap();
        Arc::new(CertifiedKey::new(vec![cert.der().clone()], signer))
    }

    async fn handshake(
        key: Arc<CertifiedKey>,
        versions: &[&'static tokio_rustls::rustls::SupportedProtocolVersion],
    ) -> io::Result<()> {
        let server = ServerConfig::builder_with_provider(provider())
            .with_protocol_versions(versions)
            .unwrap()
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(Fixed(key)));
        let (client_io, server_io) = tokio::io::duplex(64 * 1024);
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(server));
        let server_task = tokio::spawn(async move { acceptor.accept(server_io).await.map(|_| ()) });
        let client = upgrade(client_io, "rdp.test").await.map(|_| ());
        let _ = server_task.await;
        client
    }

    const TLS12: &[&tokio_rustls::rustls::SupportedProtocolVersion] =
        &[&tokio_rustls::rustls::version::TLS12];
    const TLS13: &[&tokio_rustls::rustls::SupportedProtocolVersion] =
        &[&tokio_rustls::rustls::version::TLS13];

    #[tokio::test]
    async fn accepts_self_signed_certificate_with_matching_key() {
        let key = rcgen::KeyPair::generate().unwrap();
        for versions in [TLS12, TLS13] {
            handshake(certified(&key, &key), versions).await.unwrap();
        }
    }

    #[tokio::test]
    async fn rejects_replayed_certificate_without_its_private_key() {
        let real = rcgen::KeyPair::generate().unwrap();
        let attacker = rcgen::KeyPair::generate().unwrap();
        for versions in [TLS12, TLS13] {
            assert!(
                handshake(certified(&real, &attacker), versions)
                    .await
                    .is_err()
            );
        }
    }

    /// Groupe négocié face à un serveur TLS 1.3 qui n'accepte que `server_groups`.
    async fn negotiated_group(
        server_groups: &[&'static dyn SupportedKxGroup],
    ) -> Option<tokio_rustls::rustls::NamedGroup> {
        let key = rcgen::KeyPair::generate().unwrap();
        let server_provider = CryptoProvider {
            kx_groups: server_groups.to_vec(),
            ..aws_lc_rs::default_provider()
        };
        let server = ServerConfig::builder_with_provider(Arc::new(server_provider))
            .with_protocol_versions(TLS13)
            .unwrap()
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(Fixed(certified(&key, &key))));
        let (client_io, server_io) = tokio::io::duplex(64 * 1024);
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(server));
        let server_task = tokio::spawn(async move { acceptor.accept(server_io).await.map(|_| ()) });
        let client = upgrade(client_io, "rdp.test").await.unwrap();
        let _ = server_task.await;
        client
            .get_ref()
            .1
            .negotiated_key_exchange_group()
            .map(|g| g.name())
    }

    #[tokio::test]
    async fn negotiates_x25519mlkem768_when_the_server_supports_it() {
        use tokio_rustls::rustls::NamedGroup;
        let all = aws_lc_rs::ALL_KX_GROUPS;
        assert_eq!(
            negotiated_group(all).await,
            Some(NamedGroup::X25519MLKEM768)
        );
        // Serveur classique (Windows sans ML-KEM activé) : repli sur X25519, sans échec.
        assert_eq!(
            negotiated_group(&[aws_lc_rs::kx_group::X25519]).await,
            Some(NamedGroup::X25519)
        );
    }

    #[test]
    fn prefers_post_quantum_hybrid_key_exchange() {
        use tokio_rustls::rustls::NamedGroup;
        let groups: Vec<NamedGroup> = provider().kx_groups.iter().map(|g| g.name()).collect();
        assert_eq!(
            groups,
            [
                NamedGroup::X25519MLKEM768,
                NamedGroup::X25519,
                NamedGroup::secp256r1,
                NamedGroup::secp384r1,
            ]
        );
        // Jamais de ML-KEM seul, sans composante classique.
        assert!(!groups.contains(&NamedGroup::MLKEM768));
    }

    #[test]
    fn no_sha1_and_no_key_log() {
        let config = client_config().unwrap();
        assert!(!config.key_log.will_log("CLIENT_RANDOM"));
        let schemes = TofuVerifier {
            algorithms: provider().signature_verification_algorithms,
        }
        .supported_verify_schemes();
        assert!(!schemes.contains(&SignatureScheme::RSA_PKCS1_SHA1));
        assert!(!schemes.contains(&SignatureScheme::ECDSA_SHA1_Legacy));
    }
}
