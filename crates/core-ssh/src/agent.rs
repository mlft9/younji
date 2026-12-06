//! Clés de sécurité FIDO2 par l'agent OpenSSH (AUTH-04, étape 11, ADR-043).
//!
//! Younji ne parle pas directement à la clé (CTAP2) : il demande la signature à l'agent
//! OpenSSH (`ssh-agent` sous Linux, service « OpenSSH Authentication Agent » sous Windows), qui
//! fait toucher la clé à l'utilisateur. L'usage de l'agent est **limité aux clés `sk-*`** (le
//! cahier des charges exclut l'agent pour tout le reste) :
//! - seules les clés `sk-ssh-ed25519@openssh.com` et `sk-ecdsa-sha2-nistp256@openssh.com` sont
//!   listées et acceptées ;
//! - l'identité enregistre la clé publique choisie, et l'agent doit détenir **exactement**
//!   cette clé avant toute demande de signature ;
//! - aucun transfert d'agent (agent forwarding) : le serveur ne voit jamais l'agent.
//!
//! L'agent ne reçoit que des données à signer (identifiant de session et requête
//! d'authentification) : aucun secret ne lui est confié.

use std::time::Duration;

use russh::keys::agent::AgentIdentity;
use russh::keys::agent::client::{AgentClient, AgentStream};
use russh::keys::{Algorithm, HashAlg, PublicKey};
use tokio::time::timeout;

use crate::SshError;
use crate::prompt::is_invisible;

/// Délai pour joindre l'agent et lister ses clés.
const AGENT_TIMEOUT: Duration = Duration::from_secs(5);
/// Délai laissé à l'utilisateur pour toucher sa clé (la signature attend ce geste).
pub const TOUCH_TIMEOUT: Duration = Duration::from_secs(60);
/// Nombre maximal de clés renvoyées à l'interface.
const MAX_LISTED_KEYS: usize = 64;
/// Longueur maximale d'un commentaire affiché, en octets.
const MAX_COMMENT_LEN: usize = 256;
/// Tube nommé du service OpenSSH de Windows.
#[cfg(windows)]
const WINDOWS_AGENT_PIPE: &str = r"\\.\pipe\openssh-ssh-agent";

/// Client de l'agent, quel que soit le transport (socket Unix ou tube nommé).
type Agent = AgentClient<Box<dyn AgentStream + Send + Unpin>>;

/// Vrai pour un algorithme de clé de sécurité FIDO2 accepté.
pub fn is_security_key(algorithm: &Algorithm) -> bool {
    matches!(
        algorithm,
        Algorithm::SkEd25519 | Algorithm::SkEcdsaSha2NistP256
    )
}

/// Analyse une ligne de clé publique OpenSSH et la renvoie **normalisée** (`algorithme base64`,
/// sans commentaire), seulement s'il s'agit d'une clé de sécurité FIDO2.
pub fn parse_sk_public_key(line: &str) -> Result<PublicKey, SshError> {
    if line.len() > 2048 {
        return Err(SshError::NotSecurityKey);
    }
    let mut key = PublicKey::from_openssh(line.trim()).map_err(|_| SshError::NotSecurityKey)?;
    if !is_security_key(&key.algorithm()) {
        return Err(SshError::NotSecurityKey);
    }
    key.set_comment("");
    Ok(key)
}

/// Ligne normalisée d'une clé de sécurité FIDO2 (pour le coffre).
pub fn normalize_sk_public_key(line: &str) -> Result<String, SshError> {
    let key = parse_sk_public_key(line)?;
    key.to_openssh()
        .map(|text| text.trim().to_owned())
        .map_err(|_| SshError::NotSecurityKey)
}

/// Empreinte `SHA256:…` d'une ligne de clé FIDO2, ou `None` si elle est invalide.
pub fn fingerprint(line: &str) -> Option<String> {
    parse_sk_public_key(line)
        .ok()
        .map(|key| key.fingerprint(HashAlg::Sha256).to_string())
}

/// Clé de sécurité détenue par l'agent (données publiques seulement).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentKeyInfo {
    /// Algorithme (`sk-ssh-ed25519@openssh.com`…).
    pub algorithm: String,
    /// Empreinte `SHA256:…`.
    pub fingerprint: String,
    /// Clé publique normalisée (`algorithme base64`).
    pub public_key: String,
    /// Commentaire donné par l'agent, nettoyé (donnée non fiable).
    pub comment: String,
}

/// Commentaire de l'agent sans caractère de contrôle ni invisible, borné.
fn clean_comment(comment: &str) -> String {
    let mut out = String::new();
    for c in comment.chars() {
        if c.is_control() || is_invisible(c) {
            continue;
        }
        if out.len() + c.len_utf8() > MAX_COMMENT_LEN {
            break;
        }
        out.push(c);
    }
    out
}

/// Chemin de la socket de l'agent (`SSH_AUTH_SOCK`) : absolu seulement, car un chemin relatif
/// dépendrait du dossier courant.
#[cfg(unix)]
fn agent_socket(value: Option<std::ffi::OsString>) -> Result<std::path::PathBuf, SshError> {
    let path = std::path::PathBuf::from(value.ok_or(SshError::AgentUnavailable)?);
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(SshError::AgentUnavailable)
    }
}

/// Sous Linux, la socket de l'agent doit appartenir à l'utilisateur qui exécute Younji
/// (propriétaire de `/proc/self`) : une socket d'un autre compte n'est pas son agent.
#[cfg(target_os = "linux")]
fn check_socket_owner(path: &std::path::Path) -> Result<(), SshError> {
    use std::os::unix::fs::MetadataExt;
    let owner = |p: &std::path::Path| std::fs::metadata(p).map(|m| m.uid());
    match (owner(path), owner(std::path::Path::new("/proc/self"))) {
        (Ok(socket), Ok(me)) if socket == me => Ok(()),
        _ => {
            tracing::debug!("socket de l'agent absente ou d'un autre utilisateur");
            Err(SshError::AgentUnavailable)
        }
    }
}

#[cfg(all(unix, not(target_os = "linux")))]
fn check_socket_owner(_path: &std::path::Path) -> Result<(), SshError> {
    Ok(())
}

/// Joint l'agent OpenSSH de l'utilisateur.
async fn connect() -> Result<Agent, SshError> {
    let unavailable = |error: &dyn std::fmt::Display| {
        tracing::debug!(%error, "agent OpenSSH injoignable");
        SshError::AgentUnavailable
    };
    #[cfg(unix)]
    {
        let path = agent_socket(std::env::var_os("SSH_AUTH_SOCK"))?;
        check_socket_owner(&path)?;
        let client = timeout(AGENT_TIMEOUT, AgentClient::connect_uds(&path))
            .await
            .map_err(|_| SshError::AgentUnavailable)?
            .map_err(|e| unavailable(&e))?;
        Ok(client.dynamic())
    }
    #[cfg(windows)]
    {
        let client = timeout(
            AGENT_TIMEOUT,
            AgentClient::connect_named_pipe(WINDOWS_AGENT_PIPE),
        )
        .await
        .map_err(|_| SshError::AgentUnavailable)?
        .map_err(|e| unavailable(&e))?;
        Ok(client.dynamic())
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = unavailable;
        Err(SshError::AgentUnavailable)
    }
}

/// Clés publiques de l'agent (clés simples, pas les certificats).
async fn identities(agent: &mut Agent) -> Result<Vec<(PublicKey, String)>, SshError> {
    let list = timeout(AGENT_TIMEOUT, agent.request_identities())
        .await
        .map_err(|_| SshError::AgentUnavailable)?
        .map_err(|error| {
            tracing::debug!(%error, "liste des clés de l'agent illisible");
            SshError::AgentUnavailable
        })?;
    Ok(list
        .into_iter()
        .filter_map(|identity| match identity {
            AgentIdentity::PublicKey { key, comment } => Some((key, comment)),
            AgentIdentity::Certificate { .. } => None,
        })
        .collect())
}

/// Clés de sécurité FIDO2 détenues par l'agent. Les autres clés de l'agent ne sont ni
/// listées ni utilisables par Younji.
pub async fn list_security_keys() -> Result<Vec<AgentKeyInfo>, SshError> {
    let mut agent = connect().await?;
    Ok(security_keys(identities(&mut agent).await?))
}

fn security_keys(identities: Vec<(PublicKey, String)>) -> Vec<AgentKeyInfo> {
    identities
        .into_iter()
        .filter(|(key, _)| is_security_key(&key.algorithm()))
        .filter_map(|(mut key, comment)| {
            key.set_comment("");
            let public_key = key.to_openssh().ok()?.trim().to_owned();
            Some(AgentKeyInfo {
                algorithm: key.algorithm().as_str().to_owned(),
                fingerprint: key.fingerprint(HashAlg::Sha256).to_string(),
                public_key,
                comment: clean_comment(&comment),
            })
        })
        .take(MAX_LISTED_KEYS)
        .collect()
}

/// Agent prêt à signer avec une clé FIDO2 précise.
pub(crate) struct SecurityKeySigner {
    agent: Agent,
    key: PublicKey,
    on_touch: Box<dyn Fn() + Send + Sync>,
}

impl SecurityKeySigner {
    /// Joint l'agent et vérifie qu'il détient exactement `key` (clé `sk-*`).
    pub(crate) async fn new(
        key: PublicKey,
        on_touch: Box<dyn Fn() + Send + Sync>,
    ) -> Result<Self, SshError> {
        if !is_security_key(&key.algorithm()) {
            return Err(SshError::NotSecurityKey);
        }
        let mut agent = connect().await?;
        let held = identities(&mut agent)
            .await?
            .into_iter()
            .any(|(candidate, _)| candidate.key_data() == key.key_data());
        if !held {
            return Err(SshError::AgentKeyMissing);
        }
        Ok(Self {
            agent,
            key,
            on_touch,
        })
    }

    /// Clé publique utilisée.
    pub(crate) fn key(&self) -> &PublicKey {
        &self.key
    }
}

/// Échec d'une signature par l'agent.
#[derive(Debug)]
pub(crate) enum SignFailure {
    /// La connexion SSH est fermée.
    Send,
    /// L'agent a refusé (clé non touchée, absente, retirée) ou n'a pas répondu à temps.
    Agent,
}

impl From<russh::SendError> for SignFailure {
    fn from(_: russh::SendError) -> Self {
        Self::Send
    }
}

impl russh::Signer for SecurityKeySigner {
    type Error = SignFailure;

    #[allow(clippy::manual_async_fn)] // Le trait impose `impl Future + Send`.
    fn auth_sign(
        &mut self,
        key: &AgentIdentity,
        _hash_alg: Option<HashAlg>,
        to_sign: Vec<u8>,
    ) -> impl Future<Output = Result<Vec<u8>, Self::Error>> + Send {
        async move {
            // russh ne demande que la clé fournie ; toute autre est refusée par principe.
            let same = matches!(key, AgentIdentity::PublicKey { key, .. }
                if key.key_data() == self.key.key_data());
            if !same {
                return Err(SignFailure::Agent);
            }
            (self.on_touch)();
            let identity = AgentIdentity::PublicKey {
                key: self.key.clone(),
                comment: String::new(),
            };
            match timeout(
                TOUCH_TIMEOUT,
                self.agent.sign_request(&identity, None, to_sign),
            )
            .await
            {
                Ok(Ok(signature)) => Ok(signature),
                Ok(Err(error)) => {
                    tracing::debug!(%error, "signature refusée par l'agent");
                    Err(SignFailure::Agent)
                }
                Err(_) => {
                    tracing::debug!("clé de sécurité non touchée à temps");
                    Err(SignFailure::Agent)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use russh::keys::ssh_key::public::{Ed25519PublicKey, KeyData};

    use super::*;

    fn ordinary_key() -> PublicKey {
        PublicKey::new(KeyData::Ed25519(Ed25519PublicKey([9u8; 32])), "")
    }

    // Clé sk-ssh-ed25519 publique d'exemple (format OpenSSH ; aucune clé privée associée).
    fn sk_line() -> String {
        // Construite à l'exécution : algorithme + clé Ed25519 publique + application `ssh:`.
        use russh::keys::ssh_key::public::SkEd25519;
        let ed = Ed25519PublicKey([7u8; 32]);
        let data = KeyData::SkEd25519(SkEd25519::new(ed, "ssh:".to_owned()));
        PublicKey::new(data, "yubikey@poste").to_openssh().unwrap()
    }

    #[test]
    fn only_security_keys_are_accepted_and_normalized() {
        let line = sk_line();
        assert!(line.ends_with("yubikey@poste"));
        let normalized = normalize_sk_public_key(&line).unwrap();
        assert!(normalized.starts_with("sk-ssh-ed25519@openssh.com "));
        assert!(!normalized.contains("yubikey"));
        assert_eq!(normalize_sk_public_key(&normalized).unwrap(), normalized);
        assert!(fingerprint(&normalized).unwrap().starts_with("SHA256:"));

        let ordinary = ordinary_key().to_openssh().unwrap();
        assert_eq!(
            normalize_sk_public_key(&ordinary),
            Err(SshError::NotSecurityKey)
        );
        assert_eq!(fingerprint(&ordinary), None);
        assert_eq!(
            normalize_sk_public_key("sk-ssh-ed25519@openssh.com !!!"),
            Err(SshError::NotSecurityKey)
        );
    }

    #[test]
    fn agent_listing_keeps_only_security_keys_with_clean_comments() {
        let sk = PublicKey::from_openssh(&sk_line()).unwrap();
        let ordinary = ordinary_key();
        let listed = security_keys(vec![
            (ordinary, "clé ordinaire".into()),
            (sk.clone(), "ma\u{202E}clé\x1b[31m".into()),
        ]);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].algorithm, "sk-ssh-ed25519@openssh.com");
        assert_eq!(listed[0].comment, "macl\u{e9}[31m");
        assert_eq!(listed[0].public_key.split(' ').count(), 2);
        assert_eq!(clean_comment(&"é".repeat(400)).len(), 256);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn agent_socket_must_belong_to_the_user() {
        let dir = tempfile::tempdir().unwrap();
        let own = dir.path().join("agent.sock");
        std::fs::write(&own, b"").unwrap();
        assert_eq!(check_socket_owner(&own), Ok(()));
        assert_eq!(
            check_socket_owner(&dir.path().join("absente")),
            Err(SshError::AgentUnavailable)
        );
        // `/` appartient à root : refusé, sauf si les tests tournent eux-mêmes en root.
        let me = std::fs::metadata("/proc/self").map(|m| {
            use std::os::unix::fs::MetadataExt;
            m.uid()
        });
        if me.unwrap() != 0 {
            assert_eq!(
                check_socket_owner(std::path::Path::new("/")),
                Err(SshError::AgentUnavailable)
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn agent_socket_must_be_absolute() {
        assert_eq!(agent_socket(None), Err(SshError::AgentUnavailable));
        assert_eq!(
            agent_socket(Some("agent.sock".into())),
            Err(SshError::AgentUnavailable)
        );
        assert_eq!(
            agent_socket(Some("/run/user/1000/ssh-agent.sock".into())).unwrap(),
            std::path::PathBuf::from("/run/user/1000/ssh-agent.sock")
        );
    }
}
