//! Données du coffre (HST-01 à HST-03, KEY-02, HKY-04) et règles de validation.
//!
//! Tout ce qui est ici est chiffré sur le disque. Les secrets (mot de passe d'une identité,
//! clé privée importée) sont gardés en `SecretString` : ils ne sont jamais affichés par `Debug`
//! et ne sortent du coffre que vers le cœur SSH, jamais vers l'interface.
//!
//! Chaque modification passe par une méthode de [`VaultData`] qui valide les champs (longueurs,
//! caractères de contrôle, nombre d'entrées) et l'intégrité des références (une identité ou un
//! groupe désigné doit exister).

use std::fmt;

use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize, Serializer};
use uuid::Uuid;

use crate::VaultError;

/// Version du schéma des données (indépendante de la version du format de fichier).
pub const SCHEMA_VERSION: u32 = 1;

/// Longueur maximale d'un nom (hôte, groupe, identité, clé), en caractères.
pub const MAX_NAME_LEN: usize = 128;
/// Longueur maximale d'une adresse d'hôte.
pub const MAX_ADDRESS_LEN: usize = 255;
/// Longueur maximale d'un nom d'utilisateur.
pub const MAX_USERNAME_LEN: usize = 256;
/// Nombre maximal d'étiquettes par hôte.
pub const MAX_TAGS: usize = 16;
/// Longueur maximale d'une étiquette.
pub const MAX_TAG_LEN: usize = 32;
/// Longueur maximale des notes, en caractères.
pub const MAX_NOTES_LEN: usize = 4096;
/// Longueur maximale d'un mot de passe d'identité, en octets.
pub const MAX_SECRET_LEN: usize = 1024;
/// Nombre maximal d'hôtes.
pub const MAX_HOSTS: usize = 10_000;
/// Nombre maximal de groupes, d'identités ou de clés.
pub const MAX_ENTRIES: usize = 1_000;
/// Taille maximale des clés d'hôte connues (texte `known_hosts`).
pub const MAX_KNOWN_HOSTS_LEN: usize = 4 * 1024 * 1024;
/// Nombre maximal de snippets.
pub const MAX_SNIPPETS: usize = 1_000;
/// Nombre maximal de certificats RDP acceptés (TOFU, étape 12).
pub const MAX_RDP_CERTIFICATES: usize = 1_000;
/// Taille maximale du contenu d'un snippet, en octets.
pub const MAX_SNIPPET_LEN: usize = 16 * 1024;
/// Longueur maximale de la description d'un snippet, en caractères.
pub const MAX_SNIPPET_DESCRIPTION_LEN: usize = 512;
/// Nombre maximal de variables distinctes `{{nom}}` dans un snippet.
pub const MAX_SNIPPET_VARIABLES: usize = 32;
/// Longueur maximale d'un nom de variable.
pub const MAX_VARIABLE_NAME_LEN: usize = 32;
/// Délais de verrouillage automatique proposés, en minutes. Pas d'option « jamais ».
pub const AUTO_LOCK_CHOICES: [u32; 6] = [1, 5, 10, 15, 30, 60];
/// Délai de verrouillage par défaut, en minutes.
pub const DEFAULT_AUTO_LOCK_MINUTES: u32 = 15;

/// Identifiant opaque d'une entrée du coffre.
pub type EntryId = Uuid;

/// Sérialise un secret dans le coffre chiffré (et nulle part ailleurs).
fn serialize_secret<S: Serializer>(secret: &SecretString, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(secret.expose_secret())
}

fn serialize_optional_secret<S: Serializer>(
    secret: &Option<SecretString>,
    s: S,
) -> Result<S::Ok, S::Error> {
    match secret {
        Some(secret) => s.serialize_some(secret.expose_secret()),
        None => s.serialize_none(),
    }
}

/// Longueur maximale d'un domaine RDP.
pub const MAX_RDP_DOMAIN_LEN: usize = 255;
/// Largeur RDP admise (pixels).
pub const RDP_WIDTH_RANGE: std::ops::RangeInclusive<u16> = 640..=7680;
/// Hauteur RDP admise (pixels).
pub const RDP_HEIGHT_RANGE: std::ops::RangeInclusive<u16> = 480..=4320;

/// Résolution d'une session RDP (RDP-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "mode",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum RdpResolution {
    /// Plein écran.
    Fullscreen {},
    /// Taille fixe, en pixels.
    Fixed {
        /// Largeur.
        width: u16,
        /// Hauteur.
        height: u16,
    },
}

/// Protocole d'un hôte (étape 8). Absent des coffres créés avant : SSH.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum HostProtocol {
    /// SSH (terminal, SFTP).
    Ssh {},
    /// RDP, ouvert dans le client du système (RDP-02).
    Rdp {
        /// Domaine Windows (vide : aucun).
        domain: String,
        /// Résolution.
        resolution: RdpResolution,
    },
}

impl Default for HostProtocol {
    fn default() -> Self {
        Self::Ssh {}
    }
}

impl HostProtocol {
    /// Vrai pour un hôte RDP.
    pub fn is_rdp(&self) -> bool {
        matches!(self, Self::Rdp { .. })
    }
}

/// Domaine RDP : vide, ou 1 à 255 caractères parmi lettres, chiffres, `.`, `-`, `_`. Il finit
/// dans un fichier `.rdp` et en argument de FreeRDP : rien qui puisse changer de ligne ou
/// d'option.
pub fn is_valid_rdp_domain(domain: &str) -> bool {
    domain.len() <= MAX_RDP_DOMAIN_LEN
        && !domain.starts_with(['-', '/'])
        && domain
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

fn check_protocol(protocol: &HostProtocol) -> Result<(), VaultError> {
    match protocol {
        HostProtocol::Ssh {} => Ok(()),
        HostProtocol::Rdp { domain, resolution } => {
            let resolution_ok = match resolution {
                RdpResolution::Fullscreen {} => true,
                RdpResolution::Fixed { width, height } => {
                    RDP_WIDTH_RANGE.contains(width) && RDP_HEIGHT_RANGE.contains(height)
                }
            };
            if is_valid_rdp_domain(domain) && resolution_ok {
                Ok(())
            } else {
                Err(VaultError::InvalidRdpSettings)
            }
        }
    }
}

/// Authentification d'un hôte : identité **ou** clé/mot de passe propres, jamais les deux (pour
/// qu'il n'y ait aucun doute sur le secret envoyé) ; pas de clé SSH sur un hôte RDP.
fn check_host_auth(
    protocol: &HostProtocol,
    has_identity: bool,
    has_key: bool,
    has_password: bool,
) -> Result<(), VaultError> {
    if (has_identity && (has_key || has_password)) || (has_key && protocol.is_rdp()) {
        return Err(VaultError::HostAuthConflict);
    }
    Ok(())
}

/// Hôte du carnet (HST-01).
///
/// L'authentification vient soit d'une identité partagée (`identity_id`), soit d'une clé du
/// coffre et/ou d'un mot de passe propres à l'hôte (`key_id`, `password`), jamais des deux.
/// Pas de `Debug` dérivé : le mot de passe est un secret.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Host {
    /// Identifiant.
    pub id: EntryId,
    /// Nom affiché.
    pub name: String,
    /// Nom d'hôte ou adresse IP.
    pub address: String,
    /// Port SSH.
    pub port: u16,
    /// Utilisateur ; vide = celui de l'identité.
    pub username: String,
    /// Identité utilisée pour se connecter.
    pub identity_id: Option<EntryId>,
    /// Groupe (dossier).
    pub group_id: Option<EntryId>,
    /// Étiquettes.
    pub tags: Vec<String>,
    /// Notes libres.
    pub notes: String,
    /// Protocole (SSH par défaut, pour les coffres créés avant l'étape 8).
    #[serde(default)]
    pub protocol: HostProtocol,
    /// Clé du coffre utilisée directement, sans identité (SSH seulement). Exclusive avec
    /// `identity_id`. Absente des coffres antérieurs, et omise à l'écriture si vide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_id: Option<EntryId>,
    /// Mot de passe enregistré directement, sans identité. Exclusif avec `identity_id`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_optional_secret"
    )]
    pub password: Option<SecretString>,
}

impl Host {
    /// Vrai si l'hôte porte lui-même un moyen d'authentification (clé ou mot de passe).
    pub fn has_direct_auth(&self) -> bool {
        self.key_id.is_some() || self.password.is_some()
    }
}

impl fmt::Debug for Host {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Host")
            .field("id", &self.id)
            .field("protocol", &self.protocol)
            .field("identity_id", &self.identity_id)
            .field("key_id", &self.key_id)
            .field("has_password", &self.password.is_some())
            .finish_non_exhaustive()
    }
}

/// Groupe d'hôtes, à un seul niveau (HST-02).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Group {
    /// Identifiant.
    pub id: EntryId,
    /// Nom affiché.
    pub name: String,
}

/// Identité réutilisable : utilisateur + mot de passe et/ou clé (HST-03).
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Identity {
    /// Identifiant.
    pub id: EntryId,
    /// Nom affiché.
    pub name: String,
    /// Utilisateur.
    pub username: String,
    /// Mot de passe.
    #[serde(serialize_with = "serialize_optional_secret")]
    pub password: Option<SecretString>,
    /// Clé privée du coffre.
    pub key_id: Option<EntryId>,
    /// Clé de sécurité FIDO2 utilisée par l'agent OpenSSH (AUTH-04, étape 11) : ligne de clé
    /// publique `sk-*` normalisée (`algorithme base64`). Exclusive avec `key_id`. Absente des
    /// coffres créés avant l'étape 11.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_key: Option<String>,
}

impl fmt::Debug for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Identity")
            .field("id", &self.id)
            .field("has_password", &self.password.is_some())
            .field("key_id", &self.key_id)
            .field("has_agent_key", &self.agent_key.is_some())
            .finish_non_exhaustive()
    }
}

/// Clé privée importée dans le coffre (KEY-02). Elle est stockée au format OpenSSH, **sans**
/// passphrase : le coffre la protège déjà, et la connexion ne doit rien redemander.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StoredKey {
    /// Identifiant.
    pub id: EntryId,
    /// Nom affiché.
    pub name: String,
    /// Algorithme (`ssh-ed25519`…).
    pub algorithm: String,
    /// Empreinte `SHA256:…`.
    pub fingerprint: String,
    /// Clé publique au format OpenSSH (une ligne).
    pub public_key: String,
    /// Clé privée au format OpenSSH, non chiffrée (le coffre la chiffre).
    #[serde(serialize_with = "serialize_secret")]
    pub private_key: SecretString,
}

impl fmt::Debug for StoredKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoredKey")
            .field("id", &self.id)
            .field("algorithm", &self.algorithm)
            .field("fingerprint", &self.fingerprint)
            .finish_non_exhaustive()
    }
}

/// Snippet : commande réutilisable, avec des variables `{{nom}}` demandées à l'envoi (SNP-01,
/// SNP-02). Ce n'est **pas** un secret : il est affiché par l'interface. Il est chiffré au repos
/// avec le reste du coffre.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Snippet {
    /// Identifiant.
    pub id: EntryId,
    /// Nom affiché.
    pub name: String,
    /// Texte envoyé au terminal (une ou plusieurs lignes).
    pub content: String,
    /// Description libre.
    pub description: String,
}

/// Saisie d'un snippet (création si `id` est `None`).
#[derive(Debug, Clone)]
pub struct SnippetInput {
    /// Snippet à modifier, ou `None` pour en créer un.
    pub id: Option<EntryId>,
    /// Nom affiché.
    pub name: String,
    /// Contenu.
    pub content: String,
    /// Description.
    pub description: String,
}

/// Réglages stockés dans le coffre (authentifiés, donc non modifiables hors de l'application).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VaultSettings {
    /// Délai de verrouillage automatique, en minutes.
    pub auto_lock_minutes: u32,
}

impl Default for VaultSettings {
    fn default() -> Self {
        Self {
            auto_lock_minutes: DEFAULT_AUTO_LOCK_MINUTES,
        }
    }
}

/// Contenu déchiffré du coffre.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VaultData {
    schema_version: u32,
    hosts: Vec<Host>,
    groups: Vec<Group>,
    identities: Vec<Identity>,
    keys: Vec<StoredKey>,
    /// Clés d'hôte acceptées, au format `known_hosts` d'OpenSSH (ADR à l'étape 2).
    known_hosts: String,
    settings: VaultSettings,
    /// Snippets (étape 5). Absent des coffres créés avant l'étape 5 : liste vide par défaut.
    #[serde(default)]
    snippets: Vec<Snippet>,
    /// Certificats RDP acceptés (TOFU, étape 12). Absent des coffres plus anciens : liste vide.
    #[serde(default)]
    rdp_certificates: Vec<RdpCertificate>,
    /// Tunnels enregistrés par les versions de test de l'étape 6, retirée (ADR-038). Le champ
    /// est accepté à la lecture puis oublié, et jamais réécrit : sans lui, ces coffres seraient
    /// refusés (`deny_unknown_fields`). Le contenu n'est ni interprété ni conservé.
    #[serde(default, rename = "tunnels", skip_serializing)]
    _legacy_tunnels: serde::de::IgnoredAny,
}

impl fmt::Debug for VaultData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VaultData")
            .field("hosts", &self.hosts.len())
            .field("groups", &self.groups.len())
            .field("identities", &self.identities.len())
            .field("keys", &self.keys.len())
            .field("snippets", &self.snippets.len())
            .field("rdp_certificates", &self.rdp_certificates.len())
            .finish_non_exhaustive()
    }
}

impl Default for VaultData {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            hosts: Vec::new(),
            groups: Vec::new(),
            identities: Vec::new(),
            keys: Vec::new(),
            known_hosts: String::new(),
            settings: VaultSettings::default(),
            snippets: Vec::new(),
            rdp_certificates: Vec::new(),
            _legacy_tunnels: serde::de::IgnoredAny,
        }
    }
}

/// Bilan d'une fusion de sauvegarde.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MergeCounts {
    /// Hôtes ajoutés.
    pub hosts: usize,
    /// Groupes ajoutés.
    pub groups: usize,
    /// Identités ajoutées.
    pub identities: usize,
    /// Clés ajoutées.
    pub keys: usize,
    /// Snippets ajoutés.
    pub snippets: usize,
    /// Certificats RDP ajoutés.
    pub rdp_certificates: usize,
    /// Entrées déjà présentes, ignorées.
    pub skipped: usize,
}

/// Saisie d'un hôte (création si `id` est `None`). Pas de `Debug` : peut contenir un secret.
#[derive(Clone)]
pub struct HostInput {
    /// Hôte à modifier, ou `None` pour en créer un.
    pub id: Option<EntryId>,
    /// Nom affiché.
    pub name: String,
    /// Adresse (déjà validée comme cible SSH par l'appelant).
    pub address: String,
    /// Port.
    pub port: u16,
    /// Utilisateur (peut être vide si une identité est choisie).
    pub username: String,
    /// Identité.
    pub identity_id: Option<EntryId>,
    /// Groupe.
    pub group_id: Option<EntryId>,
    /// Étiquettes.
    pub tags: Vec<String>,
    /// Notes.
    pub notes: String,
    /// Protocole.
    pub protocol: HostProtocol,
    /// Clé du coffre propre à l'hôte (exclusive avec `identity_id`, SSH seulement).
    pub key_id: Option<EntryId>,
    /// Mot de passe propre à l'hôte (exclusif avec `identity_id`).
    pub password: PasswordChange,
}

/// Changement d'un mot de passe enregistré (identité ou hôte).
#[derive(Clone)]
pub enum PasswordChange {
    /// Garder le mot de passe actuel.
    Keep,
    /// Retirer le mot de passe.
    Clear,
    /// Remplacer par un nouveau mot de passe.
    Set(SecretString),
}

/// Saisie d'une identité (création si `id` est `None`).
pub struct IdentityInput {
    /// Identité à modifier, ou `None` pour en créer une.
    pub id: Option<EntryId>,
    /// Nom affiché.
    pub name: String,
    /// Utilisateur.
    pub username: String,
    /// Mot de passe.
    pub password: PasswordChange,
    /// Clé du coffre.
    pub key_id: Option<EntryId>,
    /// Clé de sécurité FIDO2 (ligne de clé publique `sk-*`), exclusive avec `key_id`.
    pub agent_key: Option<String>,
}

/// Clé à ajouter au coffre (déjà décodée et ré-encodée par l'appelant).
pub struct NewKey {
    /// Nom affiché.
    pub name: String,
    /// Algorithme.
    pub algorithm: String,
    /// Empreinte `SHA256:…`.
    pub fingerprint: String,
    /// Clé publique OpenSSH.
    pub public_key: String,
    /// Clé privée OpenSSH non chiffrée.
    pub private_key: SecretString,
}

/// Certificat RDP accepté : extrémité (`hôte:port`, normalisée par [`rdp_endpoint`]) et
/// empreinte SHA-256 du certificat feuille (DER), en hexadécimal minuscule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RdpCertificate {
    /// Extrémité `hôte:port` (ou `[ipv6]:port`), hôte en minuscules.
    pub endpoint: String,
    /// Empreinte SHA-256 (64 caractères hexadécimaux minuscules).
    pub sha256: String,
}

/// Extrémité normalisée d'un serveur RDP, clé des certificats acceptés.
pub fn rdp_endpoint(address: &str, port: u16) -> String {
    let host = address.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

fn check_rdp_endpoint(endpoint: &str) -> Result<(), VaultError> {
    let invalid = || VaultError::InvalidRdpCertificate;
    let (host, port) = endpoint.rsplit_once(':').ok_or_else(invalid)?;
    let host = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host);
    let port_ok = port.parse::<u16>().is_ok_and(|p| p != 0) && !port.starts_with('0');
    let host_ok = !host.is_empty()
        && host.len() <= MAX_ADDRESS_LEN
        && host.chars().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | ':' | '_')
        });
    if port_ok && host_ok && rdp_endpoint(host, port.parse().unwrap_or(0)) == endpoint {
        Ok(())
    } else {
        Err(invalid())
    }
}

fn is_sha256_hex(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn has_control(text: &str) -> bool {
    text.chars().any(char::is_control)
}

/// Nom : 1 à 128 caractères, sans caractère de contrôle, espaces de bord retirés. Publique pour
/// valider un nom avant une opération coûteuse (génération de clé RSA).
pub fn clean_name(name: &str) -> Result<String, VaultError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_LEN || has_control(name) {
        return Err(VaultError::InvalidName);
    }
    Ok(name.to_owned())
}

fn check_username(username: &str, required: bool) -> Result<(), VaultError> {
    let invalid = username.len() > MAX_USERNAME_LEN
        || has_control(username)
        || (required && username.is_empty());
    if invalid {
        Err(VaultError::InvalidUsername)
    } else {
        Ok(())
    }
}

fn clean_tags(tags: &[String]) -> Result<Vec<String>, VaultError> {
    if tags.len() > MAX_TAGS {
        return Err(VaultError::InvalidTags);
    }
    let mut out: Vec<String> = Vec::with_capacity(tags.len());
    for tag in tags {
        let tag = tag.trim();
        if tag.is_empty() || tag.chars().count() > MAX_TAG_LEN || has_control(tag) {
            return Err(VaultError::InvalidTags);
        }
        if !out.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
            out.push(tag.to_owned());
        }
    }
    Ok(out)
}

fn check_notes(notes: &str) -> Result<(), VaultError> {
    let bad_control = notes
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t');
    if notes.chars().count() > MAX_NOTES_LEN || bad_control {
        Err(VaultError::InvalidNotes)
    } else {
        Ok(())
    }
}

fn check_secret(secret: &SecretString) -> Result<(), VaultError> {
    let len = secret.expose_secret().len();
    if len == 0 || len > MAX_SECRET_LEN {
        Err(VaultError::InvalidSecret)
    } else {
        Ok(())
    }
}

/// Vrai pour un nom de variable admis : `[A-Za-z_][A-Za-z0-9_-]{0,31}`.
pub fn is_variable_name(name: &str) -> bool {
    let mut chars = name.chars();
    let first_ok = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    first_ok
        && name.len() <= MAX_VARIABLE_NAME_LEN
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Noms des variables `{{nom}}` d'un contenu, dans l'ordre de première apparition et sans
/// doublon. Un motif `{{…}}` dont le nom n'est pas admis reste du texte littéral. Même règle que
/// `src/features/snippets/variables.ts`.
pub fn snippet_variables(content: &str) -> Vec<&str> {
    let mut names: Vec<&str> = Vec::new();
    let mut rest = content;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        match after.find("}}") {
            Some(end) => {
                let name = &after[..end];
                if is_variable_name(name) {
                    if !names.contains(&name) {
                        names.push(name);
                    }
                    rest = &after[end + 2..];
                } else {
                    // Pas une variable : on reprend juste après la première accolade.
                    rest = &rest[start + 1..];
                }
            }
            None => break,
        }
    }
    names
}

/// Caractères invisibles de mise en forme (largeur nulle, contrôles bidirectionnels, BOM) :
/// ils feraient afficher dans l'aperçu un texte différent de celui qui part (« Trojan Source »).
pub fn is_invisible_format(c: char) -> bool {
    matches!(
        c,
        '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}'
    )
}

/// Contenu de snippet : 1 octet à 16 Kio, sans caractère de contrôle hors saut de ligne et
/// tabulation (un `ESC` permettrait de sortir du collage encadré ou de cacher une commande),
/// 32 variables au plus. Les fins de ligne `\r\n` sont ramenées à `\n`.
fn clean_snippet_content(content: &str) -> Result<String, VaultError> {
    let content = content.replace("\r\n", "\n");
    let bad_char = content
        .chars()
        .any(|c| (c.is_control() && c != '\n' && c != '\t') || is_invisible_format(c));
    if content.trim().is_empty() || content.len() > MAX_SNIPPET_LEN || bad_char {
        return Err(VaultError::InvalidSnippet);
    }
    if snippet_variables(&content).len() > MAX_SNIPPET_VARIABLES {
        return Err(VaultError::InvalidSnippet);
    }
    Ok(content)
}

fn check_snippet_description(description: &str) -> Result<(), VaultError> {
    let bad_char = description
        .chars()
        .any(|c| c.is_control() || is_invisible_format(c));
    if description.chars().count() > MAX_SNIPPET_DESCRIPTION_LEN || bad_char {
        Err(VaultError::InvalidSnippet)
    } else {
        Ok(())
    }
}

/// Algorithmes de clés de sécurité FIDO2 acceptés (AUTH-04).
pub const AGENT_KEY_ALGORITHMS: [&str; 2] = [
    "sk-ssh-ed25519@openssh.com",
    "sk-ecdsa-sha2-nistp256@openssh.com",
];
/// Longueur maximale d'une ligne de clé FIDO2 (une clé `sk-ecdsa` fait ~230 caractères).
const MAX_AGENT_KEY_LEN: usize = 1024;

/// Vérifie la forme d'une ligne de clé FIDO2 normalisée : `algorithme base64`, algorithme
/// `sk-*` accepté, base64 strict, sans commentaire. Le contenu de la clé est vérifié par
/// `core-ssh` (décodage) avant l'enregistrement et à la connexion.
pub fn check_agent_key(line: &str) -> Result<(), VaultError> {
    let invalid = Err(VaultError::InvalidAgentKey);
    if line.len() > MAX_AGENT_KEY_LEN {
        return invalid;
    }
    let Some((algorithm, data)) = line.split_once(' ') else {
        return invalid;
    };
    let base64 = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=');
    if !AGENT_KEY_ALGORITHMS.contains(&algorithm)
        || data.is_empty()
        || data.len() % 4 != 0
        || !data.chars().all(base64)
    {
        return invalid;
    }
    Ok(())
}

impl VaultData {
    /// Vérifie un contenu relu du disque : version de schéma et bornes.
    pub(crate) fn check_loaded(&self) -> Result<(), VaultError> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(VaultError::UnsupportedVersion);
        }
        if self.hosts.len() > MAX_HOSTS
            || self.groups.len() > MAX_ENTRIES
            || self.identities.len() > MAX_ENTRIES
            || self.keys.len() > MAX_ENTRIES
            || self.known_hosts.len() > MAX_KNOWN_HOSTS_LEN
            || self.snippets.len() > MAX_SNIPPETS
            || self.rdp_certificates.len() > MAX_RDP_CERTIFICATES
        {
            return Err(VaultError::InvalidFile);
        }
        // Certificats RDP : extrémité normalisée, empreinte valide, une seule par extrémité.
        let mut endpoints = std::collections::HashSet::new();
        for cert in &self.rdp_certificates {
            let valid = check_rdp_endpoint(&cert.endpoint).is_ok()
                && is_sha256_hex(&cert.sha256)
                && endpoints.insert(cert.endpoint.as_str());
            if !valid {
                return Err(VaultError::InvalidFile);
            }
        }
        // Délai de verrouillage : une des valeurs proposées, jamais « jamais » ni zéro (un coffre
        // ou une sauvegarde fabriqués ne doivent pas pouvoir désactiver le verrouillage).
        if !AUTO_LOCK_CHOICES.contains(&self.settings.auto_lock_minutes) {
            return Err(VaultError::InvalidFile);
        }
        // Les snippets sont envoyés au terminal : leur contenu est revérifié à chaque chargement.
        for snippet in &self.snippets {
            let valid = clean_name(&snippet.name).is_ok_and(|n| n == snippet.name)
                && clean_snippet_content(&snippet.content).is_ok_and(|c| c == snippet.content)
                && check_snippet_description(&snippet.description).is_ok();
            if !valid {
                return Err(VaultError::InvalidFile);
            }
        }
        Ok(())
    }

    /// Revalide **chaque** entrée comme une saisie, plus l'intégrité référentielle et
    /// l'unicité des identifiants. Sert à l'import d'une sauvegarde : un fichier fabriqué avec la
    /// bonne phrase de passe ne doit pas pouvoir introduire de données que l'interface refuserait.
    pub(crate) fn validate_all(&self) -> Result<(), VaultError> {
        let invalid = |ok: bool| {
            if ok {
                Ok(())
            } else {
                Err(VaultError::InvalidFile)
            }
        };
        self.check_loaded()?;
        fn unique<T>(items: &[T], id: impl Fn(&T) -> EntryId) -> bool {
            let mut seen = std::collections::HashSet::new();
            items.iter().all(|item| seen.insert(id(item)))
        }
        invalid(
            unique(&self.hosts, |h| h.id)
                && unique(&self.groups, |g| g.id)
                && unique(&self.identities, |i| i.id)
                && unique(&self.keys, |k| k.id)
                && unique(&self.snippets, |s| s.id),
        )?;
        for group in &self.groups {
            invalid(clean_name(&group.name).is_ok_and(|n| n == group.name))?;
        }
        for key in &self.keys {
            invalid(
                clean_name(&key.name).is_ok_and(|n| n == key.name)
                    && !key.private_key.expose_secret().is_empty()
                    && key.private_key.expose_secret().len() <= 64 * 1024
                    && !has_control(&key.algorithm)
                    && !has_control(&key.fingerprint)
                    && !has_control(&key.public_key),
            )?;
        }
        for identity in &self.identities {
            invalid(
                clean_name(&identity.name).is_ok_and(|n| n == identity.name)
                    && check_username(&identity.username, true).is_ok()
                    && identity
                        .password
                        .as_ref()
                        .is_none_or(|p| check_secret(p).is_ok())
                    && (identity.password.is_some()
                        || identity.key_id.is_some()
                        || identity.agent_key.is_some())
                    && identity.key_id.is_none_or(|k| self.key(k).is_ok())
                    && identity
                        .agent_key
                        .as_deref()
                        .is_none_or(|line| check_agent_key(line).is_ok())
                    && !(identity.key_id.is_some() && identity.agent_key.is_some()),
            )?;
        }
        for host in &self.hosts {
            let address_ok = !host.address.is_empty()
                && host.address.len() <= MAX_ADDRESS_LEN
                && !host
                    .address
                    .chars()
                    .any(|c| c.is_control() || c.is_whitespace());
            invalid(
                clean_name(&host.name).is_ok_and(|n| n == host.name)
                    && address_ok
                    && host.port != 0
                    && check_username(&host.username, host.identity_id.is_none()).is_ok()
                    && clean_tags(&host.tags).is_ok_and(|t| t == host.tags)
                    && check_notes(&host.notes).is_ok()
                    && check_protocol(&host.protocol).is_ok()
                    && host.identity_id.is_none_or(|i| self.identity(i).is_ok())
                    && host.key_id.is_none_or(|k| self.key(k).is_ok())
                    && host
                        .password
                        .as_ref()
                        .is_none_or(|p| check_secret(p).is_ok())
                    && check_host_auth(
                        &host.protocol,
                        host.identity_id.is_some(),
                        host.key_id.is_some(),
                        host.password.is_some(),
                    )
                    .is_ok()
                    && self.check_group(host.group_id).is_ok(),
            )?;
        }
        Ok(())
    }

    /// Fusionne une sauvegarde (VLT-06) : les entrées absentes sont ajoutées, **aucune entrée
    /// existante n'est modifiée** (même identifiant : la version actuelle gagne ; hôte de même
    /// adresse, port et utilisateur : ignoré). Les clés d'hôte et les réglages ne sont pas
    /// fusionnés ici (voir l'appelant pour les clés d'hôte ; les réglages actuels sont gardés).
    pub fn merge_from(&mut self, other: &VaultData) -> Result<MergeCounts, VaultError> {
        let mut counts = MergeCounts::default();
        let mut merged = self.clone();
        for group in &other.groups {
            if merged.groups.iter().any(|g| g.id == group.id) {
                counts.skipped += 1;
            } else {
                merged.groups.push(group.clone());
                counts.groups += 1;
            }
        }
        for key in &other.keys {
            if merged.keys.iter().any(|k| k.id == key.id) {
                counts.skipped += 1;
            } else {
                merged.keys.push(key.clone());
                counts.keys += 1;
            }
        }
        for identity in &other.identities {
            if merged.identities.iter().any(|i| i.id == identity.id) {
                counts.skipped += 1;
            } else {
                merged.identities.push(identity.clone());
                counts.identities += 1;
            }
        }
        for host in &other.hosts {
            let same = merged.hosts.iter().any(|h| {
                h.id == host.id
                    || (h.address.eq_ignore_ascii_case(&host.address)
                        && h.port == host.port
                        && h.username == host.username
                        && h.protocol.is_rdp() == host.protocol.is_rdp())
            });
            if same {
                counts.skipped += 1;
            } else {
                merged.hosts.push(host.clone());
                counts.hosts += 1;
            }
        }
        for snippet in &other.snippets {
            if merged.snippets.iter().any(|s| s.id == snippet.id) {
                counts.skipped += 1;
            } else {
                merged.snippets.push(snippet.clone());
                counts.snippets += 1;
            }
        }
        // Certificats RDP : comme les clés d'hôte, une confiance existante n'est jamais remplacée
        // par celle d'une sauvegarde (même extrémité, autre empreinte : ignoré).
        for cert in &other.rdp_certificates {
            if merged
                .rdp_certificates
                .iter()
                .any(|c| c.endpoint == cert.endpoint)
            {
                counts.skipped += 1;
            } else {
                merged.rdp_certificates.push(cert.clone());
                counts.rdp_certificates += 1;
            }
        }
        if merged.hosts.len() > MAX_HOSTS
            || merged.groups.len() > MAX_ENTRIES
            || merged.identities.len() > MAX_ENTRIES
            || merged.keys.len() > MAX_ENTRIES
            || merged.snippets.len() > MAX_SNIPPETS
            || merged.rdp_certificates.len() > MAX_RDP_CERTIFICATES
        {
            return Err(VaultError::TooManyEntries);
        }
        // Une sauvegarde cohérente donne un résultat cohérent ; on le vérifie quand même.
        merged.validate_all()?;
        *self = merged;
        Ok(counts)
    }

    /// Accès direct aux réglages, réservé aux tests (fabriquer un contenu invalide).
    #[cfg(test)]
    pub(crate) fn settings_mut(&mut self) -> &mut VaultSettings {
        &mut self.settings
    }

    /// Accès direct aux hôtes, réservé aux tests (fabriquer un contenu invalide).
    #[cfg(test)]
    pub(crate) fn hosts_mut(&mut self) -> &mut Vec<Host> {
        &mut self.hosts
    }

    /// Hôtes.
    pub fn hosts(&self) -> &[Host] {
        &self.hosts
    }

    /// Groupes.
    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    /// Identités.
    pub fn identities(&self) -> &[Identity] {
        &self.identities
    }

    /// Clés importées.
    pub fn keys(&self) -> &[StoredKey] {
        &self.keys
    }

    /// Réglages du coffre.
    pub fn settings(&self) -> &VaultSettings {
        &self.settings
    }

    /// Hôte par identifiant.
    pub fn host(&self, id: EntryId) -> Result<&Host, VaultError> {
        self.hosts
            .iter()
            .find(|h| h.id == id)
            .ok_or(VaultError::EntryNotFound)
    }

    /// Identité par identifiant.
    pub fn identity(&self, id: EntryId) -> Result<&Identity, VaultError> {
        self.identities
            .iter()
            .find(|i| i.id == id)
            .ok_or(VaultError::EntryNotFound)
    }

    /// Clé par identifiant.
    pub fn key(&self, id: EntryId) -> Result<&StoredKey, VaultError> {
        self.keys
            .iter()
            .find(|k| k.id == id)
            .ok_or(VaultError::EntryNotFound)
    }

    fn check_group(&self, id: Option<EntryId>) -> Result<(), VaultError> {
        match id {
            Some(id) if !self.groups.iter().any(|g| g.id == id) => Err(VaultError::EntryNotFound),
            _ => Ok(()),
        }
    }

    /// Crée ou modifie un hôte. Renvoie son identifiant.
    pub fn upsert_host(&mut self, input: HostInput) -> Result<EntryId, VaultError> {
        let name = clean_name(&input.name)?;
        let address = input.address.trim().to_owned();
        if address.is_empty()
            || address.len() > MAX_ADDRESS_LEN
            || address.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return Err(VaultError::InvalidAddress);
        }
        if input.port == 0 {
            return Err(VaultError::InvalidPort);
        }
        // Sans identité, l'utilisateur est obligatoire.
        check_username(&input.username, input.identity_id.is_none())?;
        let tags = clean_tags(&input.tags)?;
        check_notes(&input.notes)?;
        check_protocol(&input.protocol)?;
        if let Some(identity) = input.identity_id {
            self.identity(identity)?;
        }
        if let Some(key) = input.key_id {
            self.key(key)?;
        }
        if let PasswordChange::Set(secret) = &input.password {
            check_secret(secret)?;
        }
        self.check_group(input.group_id)?;
        let existing = match input.id {
            Some(id) => Some(self.host(id)?),
            None => None,
        };
        let password = match input.password {
            PasswordChange::Keep => existing.and_then(|h| h.password.clone()),
            PasswordChange::Clear => None,
            PasswordChange::Set(secret) => Some(secret),
        };
        check_host_auth(
            &input.protocol,
            input.identity_id.is_some(),
            input.key_id.is_some(),
            password.is_some(),
        )?;

        let host = |id| Host {
            id,
            name,
            address,
            port: input.port,
            username: input.username,
            identity_id: input.identity_id,
            group_id: input.group_id,
            tags,
            notes: input.notes,
            protocol: input.protocol,
            key_id: input.key_id,
            password,
        };
        match input.id {
            Some(id) => {
                let slot = self
                    .hosts
                    .iter_mut()
                    .find(|h| h.id == id)
                    .ok_or(VaultError::EntryNotFound)?;
                *slot = host(id);
                Ok(id)
            }
            None => {
                if self.hosts.len() >= MAX_HOSTS {
                    return Err(VaultError::TooManyEntries);
                }
                let id = Uuid::new_v4();
                self.hosts.push(host(id));
                Ok(id)
            }
        }
    }

    /// Supprime un hôte.
    pub fn delete_host(&mut self, id: EntryId) -> Result<(), VaultError> {
        let before = self.hosts.len();
        self.hosts.retain(|h| h.id != id);
        if self.hosts.len() == before {
            return Err(VaultError::EntryNotFound);
        }
        Ok(())
    }

    /// Crée ou renomme un groupe. Renvoie son identifiant.
    pub fn upsert_group(&mut self, id: Option<EntryId>, name: &str) -> Result<EntryId, VaultError> {
        let name = clean_name(name)?;
        match id {
            Some(id) => {
                let slot = self
                    .groups
                    .iter_mut()
                    .find(|g| g.id == id)
                    .ok_or(VaultError::EntryNotFound)?;
                slot.name = name;
                Ok(id)
            }
            None => {
                if self.groups.len() >= MAX_ENTRIES {
                    return Err(VaultError::TooManyEntries);
                }
                let id = Uuid::new_v4();
                self.groups.push(Group { id, name });
                Ok(id)
            }
        }
    }

    /// Supprime un groupe ; ses hôtes passent « sans groupe ».
    pub fn delete_group(&mut self, id: EntryId) -> Result<(), VaultError> {
        let before = self.groups.len();
        self.groups.retain(|g| g.id != id);
        if self.groups.len() == before {
            return Err(VaultError::EntryNotFound);
        }
        for host in &mut self.hosts {
            if host.group_id == Some(id) {
                host.group_id = None;
            }
        }
        Ok(())
    }

    /// Crée ou modifie une identité. Renvoie son identifiant.
    pub fn upsert_identity(&mut self, input: IdentityInput) -> Result<EntryId, VaultError> {
        let name = clean_name(&input.name)?;
        check_username(&input.username, true)?;
        if let PasswordChange::Set(secret) = &input.password {
            check_secret(secret)?;
        }
        if let Some(key) = input.key_id {
            self.key(key)?;
        }
        if let Some(line) = &input.agent_key {
            check_agent_key(line)?;
            if input.key_id.is_some() {
                return Err(VaultError::IdentityKeyConflict);
            }
        }
        let existing = match input.id {
            Some(id) => Some(
                self.identities
                    .iter()
                    .position(|i| i.id == id)
                    .ok_or(VaultError::EntryNotFound)?,
            ),
            None => None,
        };
        let password = match input.password {
            PasswordChange::Keep => existing
                .and_then(|index| self.identities.get(index))
                .and_then(|i| i.password.clone()),
            PasswordChange::Clear => None,
            PasswordChange::Set(secret) => Some(secret),
        };
        if password.is_none() && input.key_id.is_none() && input.agent_key.is_none() {
            return Err(VaultError::IdentityIncomplete);
        }
        match existing.and_then(|index| self.identities.get_mut(index)) {
            Some(slot) => {
                slot.name = name;
                slot.username = input.username;
                slot.password = password;
                slot.key_id = input.key_id;
                slot.agent_key = input.agent_key;
                Ok(slot.id)
            }
            None => {
                if self.identities.len() >= MAX_ENTRIES {
                    return Err(VaultError::TooManyEntries);
                }
                let id = Uuid::new_v4();
                self.identities.push(Identity {
                    id,
                    name,
                    username: input.username,
                    password,
                    key_id: input.key_id,
                    agent_key: input.agent_key,
                });
                Ok(id)
            }
        }
    }

    /// Supprime une identité, sauf si un hôte l'utilise.
    pub fn delete_identity(&mut self, id: EntryId) -> Result<(), VaultError> {
        self.identity(id)?;
        if self.hosts.iter().any(|h| h.identity_id == Some(id)) {
            return Err(VaultError::IdentityInUse);
        }
        self.identities.retain(|i| i.id != id);
        Ok(())
    }

    /// Ajoute une clé importée. Renvoie son identifiant.
    pub fn add_key(&mut self, key: NewKey) -> Result<EntryId, VaultError> {
        let name = clean_name(&key.name)?;
        if self.keys.len() >= MAX_ENTRIES {
            return Err(VaultError::TooManyEntries);
        }
        let id = Uuid::new_v4();
        self.keys.push(StoredKey {
            id,
            name,
            algorithm: key.algorithm,
            fingerprint: key.fingerprint,
            public_key: key.public_key,
            private_key: key.private_key,
        });
        Ok(id)
    }

    /// Renomme une clé.
    pub fn rename_key(&mut self, id: EntryId, name: &str) -> Result<(), VaultError> {
        let name = clean_name(name)?;
        let slot = self
            .keys
            .iter_mut()
            .find(|k| k.id == id)
            .ok_or(VaultError::EntryNotFound)?;
        slot.name = name;
        Ok(())
    }

    /// Supprime une clé, sauf si une identité ou un hôte l'utilise.
    pub fn delete_key(&mut self, id: EntryId) -> Result<(), VaultError> {
        self.key(id)?;
        if self.identities.iter().any(|i| i.key_id == Some(id))
            || self.hosts.iter().any(|h| h.key_id == Some(id))
        {
            return Err(VaultError::KeyInUse);
        }
        self.keys.retain(|k| k.id != id);
        Ok(())
    }

    /// Clés d'hôte connues, au format `known_hosts`.
    pub fn known_hosts(&self) -> &str {
        &self.known_hosts
    }

    /// Remplace les clés d'hôte connues.
    pub fn set_known_hosts(&mut self, content: String) -> Result<(), VaultError> {
        if content.len() > MAX_KNOWN_HOSTS_LEN {
            return Err(VaultError::KnownHostsTooLarge);
        }
        self.known_hosts = content;
        Ok(())
    }

    /// Certificats RDP acceptés (TOFU).
    pub fn rdp_certificates(&self) -> &[RdpCertificate] {
        &self.rdp_certificates
    }

    /// Empreinte acceptée pour une extrémité RDP (`rdp_endpoint`), si elle est connue.
    pub fn rdp_certificate(&self, endpoint: &str) -> Option<&str> {
        self.rdp_certificates
            .iter()
            .find(|c| c.endpoint == endpoint)
            .map(|c| c.sha256.as_str())
    }

    /// Accepte le certificat d'une extrémité RDP inconnue. Une extrémité déjà connue n'est
    /// **jamais** remplacée (TOFU strict) : il faut d'abord supprimer l'ancien certificat.
    pub fn trust_rdp_certificate(
        &mut self,
        endpoint: &str,
        sha256: &str,
    ) -> Result<(), VaultError> {
        check_rdp_endpoint(endpoint)?;
        if !is_sha256_hex(sha256) {
            return Err(VaultError::InvalidRdpCertificate);
        }
        match self.rdp_certificate(endpoint) {
            Some(known) if known == sha256 => Ok(()),
            Some(_) => Err(VaultError::RdpCertificateConflict),
            None if self.rdp_certificates.len() >= MAX_RDP_CERTIFICATES => {
                Err(VaultError::TooManyEntries)
            }
            None => {
                self.rdp_certificates.push(RdpCertificate {
                    endpoint: endpoint.to_owned(),
                    sha256: sha256.to_owned(),
                });
                Ok(())
            }
        }
    }

    /// Supprime un certificat RDP accepté (désignation exacte : extrémité et empreinte).
    pub fn remove_rdp_certificate(
        &mut self,
        endpoint: &str,
        sha256: &str,
    ) -> Result<(), VaultError> {
        let before = self.rdp_certificates.len();
        self.rdp_certificates
            .retain(|c| !(c.endpoint == endpoint && c.sha256 == sha256));
        if self.rdp_certificates.len() == before {
            return Err(VaultError::EntryNotFound);
        }
        Ok(())
    }

    /// Snippets.
    pub fn snippets(&self) -> &[Snippet] {
        &self.snippets
    }

    /// Crée ou modifie un snippet. Renvoie son identifiant.
    pub fn upsert_snippet(&mut self, input: SnippetInput) -> Result<EntryId, VaultError> {
        let name = clean_name(&input.name)?;
        let content = clean_snippet_content(&input.content)?;
        let description = input.description.trim().to_owned();
        check_snippet_description(&description)?;
        let snippet = |id| Snippet {
            id,
            name,
            content,
            description,
        };
        match input.id {
            Some(id) => {
                let slot = self
                    .snippets
                    .iter_mut()
                    .find(|s| s.id == id)
                    .ok_or(VaultError::EntryNotFound)?;
                *slot = snippet(id);
                Ok(id)
            }
            None => {
                if self.snippets.len() >= MAX_SNIPPETS {
                    return Err(VaultError::TooManyEntries);
                }
                let id = Uuid::new_v4();
                self.snippets.push(snippet(id));
                Ok(id)
            }
        }
    }

    /// Supprime un snippet.
    pub fn delete_snippet(&mut self, id: EntryId) -> Result<(), VaultError> {
        let before = self.snippets.len();
        self.snippets.retain(|s| s.id != id);
        if self.snippets.len() == before {
            return Err(VaultError::EntryNotFound);
        }
        Ok(())
    }

    /// Change le délai de verrouillage automatique.
    pub fn set_auto_lock(&mut self, minutes: u32) -> Result<(), VaultError> {
        if !AUTO_LOCK_CHOICES.contains(&minutes) {
            return Err(VaultError::InvalidAutoLock);
        }
        self.settings.auto_lock_minutes = minutes;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host_input(name: &str) -> HostInput {
        HostInput {
            id: None,
            name: name.into(),
            address: "srv.lab".into(),
            port: 22,
            username: "admin".into(),
            identity_id: None,
            group_id: None,
            tags: vec!["lab".into()],
            notes: String::new(),
            protocol: HostProtocol::default(),
            key_id: None,
            password: PasswordChange::Keep,
        }
    }

    #[test]
    fn hosts_without_protocol_are_ssh() {
        let json = r#"{"id":"6f9619ff-8b86-d011-b42d-00c04fc964ff","name":"n","address":"a","port":22,"username":"u","identityId":null,"groupId":null,"tags":[],"notes":""}"#;
        let host: Host = serde_json::from_str(json).unwrap();
        assert_eq!(host.protocol, HostProtocol::Ssh {});
    }

    #[test]
    fn rdp_settings_are_validated() {
        let rdp = |domain: &str, resolution| HostProtocol::Rdp {
            domain: domain.into(),
            resolution,
        };
        let fixed = |width, height| RdpResolution::Fixed { width, height };
        let mut data = VaultData::default();
        for ok in [
            rdp("", RdpResolution::Fullscreen {}),
            rdp("LAB", fixed(1920, 1080)),
            rdp("corp.example.com", fixed(640, 480)),
        ] {
            let mut input = host_input("w");
            input.protocol = ok.clone();
            let id = data.upsert_host(input).unwrap();
            assert_eq!(data.host(id).unwrap().protocol, ok);
        }
        for bad in [
            rdp("LAB\nalternate shell:s:cmd", RdpResolution::Fullscreen {}),
            rdp("a b", RdpResolution::Fullscreen {}),
            rdp("/p:x", RdpResolution::Fullscreen {}),
            rdp("-x", RdpResolution::Fullscreen {}),
            rdp(&"a".repeat(256), RdpResolution::Fullscreen {}),
            rdp("", fixed(100, 1080)),
            rdp("", fixed(1920, 9000)),
        ] {
            let mut input = host_input("w");
            input.protocol = bad;
            assert_eq!(data.upsert_host(input), Err(VaultError::InvalidRdpSettings));
        }
    }

    /// Contenu d'un coffre écrit par une version de test de l'étape 6 (tunnels, retirée par
    /// ADR-038) : il est lu, le champ est oublié et n'est jamais réécrit.
    #[test]
    fn legacy_tunnels_are_read_then_forgotten() {
        let mut json = serde_json::to_value(VaultData::default()).unwrap();
        json["tunnels"] = serde_json::json!([{
            "id": "6f9619ff-8b86-d011-b42d-00c04fc964ff",
            "name": "web",
            "hostId": "6f9619ff-8b86-d011-b42d-00c04fc964fe",
            "kind": "local",
            "bindScope": "loopback",
            "bindPort": 8080,
            "destHost": "localhost",
            "destPort": 80,
            "autoStart": false
        }]);
        let data: VaultData = serde_json::from_value(json).unwrap();
        data.check_loaded().unwrap();
        assert!(
            serde_json::to_value(&data)
                .unwrap()
                .get("tunnels")
                .is_none()
        );
        // Un autre champ inconnu reste refusé.
        let mut json = serde_json::to_value(VaultData::default()).unwrap();
        json["inconnu"] = serde_json::json!(1);
        assert!(serde_json::from_value::<VaultData>(json).is_err());
    }

    fn identity_input(password: Option<&str>, key_id: Option<EntryId>) -> IdentityInput {
        IdentityInput {
            id: None,
            name: "Admin".into(),
            username: "admin".into(),
            password: password.map_or(PasswordChange::Clear, |p| {
                PasswordChange::Set(SecretString::from(p))
            }),
            key_id,
            agent_key: None,
        }
    }

    fn new_key() -> NewKey {
        NewKey {
            name: "Ma clé".into(),
            algorithm: "ssh-ed25519".into(),
            fingerprint: "SHA256:abc".into(),
            public_key: "ssh-ed25519 AAAA".into(),
            private_key: SecretString::from("-----BEGIN OPENSSH PRIVATE KEY-----"),
        }
    }

    #[test]
    fn hosts_are_created_updated_and_deleted() {
        let mut data = VaultData::default();
        let id = data.upsert_host(host_input("  Web  ")).unwrap();
        assert_eq!(data.host(id).unwrap().name, "Web");
        let mut update = host_input("Web 2");
        update.id = Some(id);
        update.port = 2222;
        assert_eq!(data.upsert_host(update).unwrap(), id);
        assert_eq!(data.hosts().len(), 1);
        assert_eq!(data.host(id).unwrap().port, 2222);
        data.delete_host(id).unwrap();
        assert_eq!(data.delete_host(id), Err(VaultError::EntryNotFound));
    }

    #[test]
    fn host_fields_are_validated() {
        let mut data = VaultData::default();
        type Mutation = fn(&mut HostInput);
        let cases: [(Mutation, VaultError); 8] = [
            (|h| h.name = String::new(), VaultError::InvalidName),
            (|h| h.name = "a\u{1b}b".into(), VaultError::InvalidName),
            (
                |h| h.name = "x".repeat(MAX_NAME_LEN + 1),
                VaultError::InvalidName,
            ),
            (|h| h.address = "a b".into(), VaultError::InvalidAddress),
            (|h| h.port = 0, VaultError::InvalidPort),
            (|h| h.username = String::new(), VaultError::InvalidUsername),
            (
                |h| h.tags = vec!["t".into(); MAX_TAGS + 1],
                VaultError::InvalidTags,
            ),
            (|h| h.notes = "a\u{7}".into(), VaultError::InvalidNotes),
        ];
        for (mutate, expected) in cases {
            let mut input = host_input("ok");
            mutate(&mut input);
            assert_eq!(data.upsert_host(input), Err(expected));
        }
        let mut input = host_input("ok");
        input.notes = "ligne 1\n\tligne 2".into();
        assert!(data.upsert_host(input).is_ok());
    }

    #[test]
    fn duplicate_tags_are_merged() {
        let mut data = VaultData::default();
        let mut input = host_input("ok");
        input.tags = vec!["Prod".into(), "prod".into(), " web ".into()];
        let id = data.upsert_host(input).unwrap();
        assert_eq!(data.host(id).unwrap().tags, vec!["Prod", "web"]);
    }

    #[test]
    fn references_must_exist() {
        let mut data = VaultData::default();
        let mut input = host_input("ok");
        input.identity_id = Some(Uuid::new_v4());
        assert_eq!(data.upsert_host(input), Err(VaultError::EntryNotFound));
        let mut input = host_input("ok");
        input.group_id = Some(Uuid::new_v4());
        assert_eq!(data.upsert_host(input), Err(VaultError::EntryNotFound));
        assert_eq!(
            data.upsert_identity(identity_input(None, Some(Uuid::new_v4())))
                .err(),
            Some(VaultError::EntryNotFound)
        );
    }

    #[test]
    fn host_with_identity_may_omit_username() {
        let mut data = VaultData::default();
        let identity = data
            .upsert_identity(identity_input(Some("pw"), None))
            .unwrap();
        let mut input = host_input("ok");
        input.username = String::new();
        input.identity_id = Some(identity);
        assert!(data.upsert_host(input).is_ok());
    }

    #[test]
    fn deleting_a_group_ungroups_its_hosts() {
        let mut data = VaultData::default();
        let group = data.upsert_group(None, "Lab").unwrap();
        let mut input = host_input("ok");
        input.group_id = Some(group);
        let host = data.upsert_host(input).unwrap();
        data.upsert_group(Some(group), "Lab 2").unwrap();
        assert_eq!(data.groups()[0].name, "Lab 2");
        data.delete_group(group).unwrap();
        assert_eq!(data.host(host).unwrap().group_id, None);
    }

    #[test]
    fn identities_need_a_password_or_a_key() {
        let mut data = VaultData::default();
        assert_eq!(
            data.upsert_identity(identity_input(None, None)).err(),
            Some(VaultError::IdentityIncomplete)
        );
        assert_eq!(
            data.upsert_identity(identity_input(Some(""), None)).err(),
            Some(VaultError::InvalidSecret)
        );
        let key = data.add_key(new_key()).unwrap();
        let id = data
            .upsert_identity(identity_input(Some("pw"), Some(key)))
            .unwrap();

        // « Garder » conserve le mot de passe ; retirer la clé reste possible grâce à lui.
        let keep = IdentityInput {
            id: Some(id),
            name: "Admin".into(),
            username: "root".into(),
            password: PasswordChange::Keep,
            key_id: None,
            agent_key: None,
        };
        data.upsert_identity(keep).unwrap();
        let identity = data.identity(id).unwrap();
        assert!(identity.password.is_some());
        assert_eq!(identity.username, "root");

        // Retirer le mot de passe sans clé : refusé.
        let clear = IdentityInput {
            id: Some(id),
            name: "Admin".into(),
            username: "root".into(),
            password: PasswordChange::Clear,
            key_id: None,
            agent_key: None,
        };
        assert_eq!(
            data.upsert_identity(clear).err(),
            Some(VaultError::IdentityIncomplete)
        );
    }

    #[test]
    fn used_keys_and_identities_cannot_be_deleted() {
        let mut data = VaultData::default();
        let key = data.add_key(new_key()).unwrap();
        let identity = data
            .upsert_identity(identity_input(None, Some(key)))
            .unwrap();
        let mut input = host_input("ok");
        input.identity_id = Some(identity);
        let host = data.upsert_host(input).unwrap();

        assert_eq!(data.delete_key(key), Err(VaultError::KeyInUse));
        assert_eq!(
            data.delete_identity(identity),
            Err(VaultError::IdentityInUse)
        );
        data.delete_host(host).unwrap();
        data.delete_identity(identity).unwrap();
        data.rename_key(key, "Autre").unwrap();
        data.delete_key(key).unwrap();
        assert!(data.keys().is_empty());
    }

    #[test]
    fn auto_lock_accepts_only_the_proposed_values() {
        let mut data = VaultData::default();
        assert_eq!(data.settings().auto_lock_minutes, 15);
        data.set_auto_lock(5).unwrap();
        assert_eq!(data.set_auto_lock(0), Err(VaultError::InvalidAutoLock));
        assert_eq!(data.set_auto_lock(7), Err(VaultError::InvalidAutoLock));
        assert_eq!(data.settings().auto_lock_minutes, 5);
    }

    const FP_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const FP_B: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn rdp_endpoints_are_normalized() {
        assert_eq!(rdp_endpoint("Win.Lab.", 3389), "win.lab:3389");
        assert_eq!(rdp_endpoint("fe80::1", 3389), "[fe80::1]:3389");
        assert!(check_rdp_endpoint("win.lab:3389").is_ok());
        assert!(check_rdp_endpoint("[fe80::1]:3389").is_ok());
        for bad in [
            "Win.lab:3389",
            "win.lab",
            "win.lab:0",
            "win.lab:03389",
            ":3389",
            "a b:1",
            "win.lab:99999",
        ] {
            assert_eq!(
                check_rdp_endpoint(bad),
                Err(VaultError::InvalidRdpCertificate),
                "{bad}"
            );
        }
    }

    #[test]
    fn rdp_certificates_are_trusted_once_and_never_replaced() {
        let mut data = VaultData::default();
        assert_eq!(data.rdp_certificate("win.lab:3389"), None);
        data.trust_rdp_certificate("win.lab:3389", FP_A).unwrap();
        assert_eq!(data.rdp_certificate("win.lab:3389"), Some(FP_A));
        // Même empreinte : sans effet ; autre empreinte : refusée.
        data.trust_rdp_certificate("win.lab:3389", FP_A).unwrap();
        assert_eq!(
            data.trust_rdp_certificate("win.lab:3389", FP_B),
            Err(VaultError::RdpCertificateConflict)
        );
        assert_eq!(data.rdp_certificate("win.lab:3389"), Some(FP_A));
        // Empreinte mal formée.
        assert_eq!(
            data.trust_rdp_certificate("win.lab:3390", &FP_A.to_uppercase()),
            Err(VaultError::InvalidRdpCertificate)
        );
        // Suppression exacte seulement.
        assert_eq!(
            data.remove_rdp_certificate("win.lab:3389", FP_B),
            Err(VaultError::EntryNotFound)
        );
        data.remove_rdp_certificate("win.lab:3389", FP_A).unwrap();
        data.trust_rdp_certificate("win.lab:3389", FP_B).unwrap();
        data.check_loaded().unwrap();
    }

    #[test]
    fn rdp_certificates_are_checked_on_load_and_merged_without_replacing() {
        let mut data = VaultData::default();
        data.trust_rdp_certificate("win.lab:3389", FP_A).unwrap();
        let mut backup = VaultData::default();
        backup.trust_rdp_certificate("win.lab:3389", FP_B).unwrap();
        backup.trust_rdp_certificate("srv.lab:3389", FP_B).unwrap();
        let counts = data.merge_from(&backup).unwrap();
        assert_eq!(counts.rdp_certificates, 1);
        assert_eq!(counts.skipped, 1);
        assert_eq!(data.rdp_certificate("win.lab:3389"), Some(FP_A));

        // Doublon ou entrée mal formée dans un fichier relu : refusé.
        let mut forged = data.clone();
        forged.rdp_certificates.push(RdpCertificate {
            endpoint: "win.lab:3389".into(),
            sha256: FP_B.into(),
        });
        assert_eq!(forged.check_loaded(), Err(VaultError::InvalidFile));
        let mut forged = data.clone();
        forged.rdp_certificates[0].endpoint = "WIN.lab:3389".into();
        assert_eq!(forged.check_loaded(), Err(VaultError::InvalidFile));

        // Ancien coffre sans le champ : liste vide.
        let json = serde_json::to_string(&VaultData::default()).unwrap();
        let without: String = json.replace(",\"rdpCertificates\":[]", "");
        assert!(!without.contains("rdpCertificates"));
        let old: VaultData = serde_json::from_str(&without).unwrap();
        assert!(old.rdp_certificates().is_empty());
    }

    #[test]
    fn known_hosts_are_bounded() {
        let mut data = VaultData::default();
        data.set_known_hosts("srv ssh-ed25519 AAAA\n".into())
            .unwrap();
        assert_eq!(
            data.set_known_hosts("x".repeat(MAX_KNOWN_HOSTS_LEN + 1)),
            Err(VaultError::KnownHostsTooLarge)
        );
    }

    #[test]
    fn debug_never_shows_secrets() {
        let mut data = VaultData::default();
        let key = data.add_key(new_key()).unwrap();
        data.upsert_identity(identity_input(Some("hunter2"), Some(key)))
            .unwrap();
        let shown = format!("{data:?} {:?} {:?}", data.identities(), data.keys());
        assert!(!shown.contains("hunter2"));
        assert!(!shown.contains("PRIVATE KEY"));
    }

    #[test]
    fn serialization_round_trips_secrets_inside_the_vault() {
        let mut data = VaultData::default();
        let key = data.add_key(new_key()).unwrap();
        data.upsert_identity(identity_input(Some("hunter2"), Some(key)))
            .unwrap();
        let json = serde_json::to_string(&data).unwrap();
        let back: VaultData = serde_json::from_str(&json).unwrap();
        back.check_loaded().unwrap();
        assert_eq!(
            back.identities()[0]
                .password
                .as_ref()
                .unwrap()
                .expose_secret(),
            "hunter2"
        );
        // Un champ inconnu est refusé (fichier fabriqué ou version future).
        let tampered = json.replacen("\"hosts\"", "\"extra\":1,\"hosts\"", 1);
        assert!(serde_json::from_str::<VaultData>(&tampered).is_err());
    }

    fn snippet_input(content: &str) -> SnippetInput {
        SnippetInput {
            id: None,
            name: "Redémarrer".into(),
            content: content.into(),
            description: String::new(),
        }
    }

    #[test]
    fn snippets_are_created_updated_and_deleted() {
        let mut data = VaultData::default();
        let id = data
            .upsert_snippet(snippet_input("sudo systemctl restart {{service}}"))
            .unwrap();
        assert_eq!(data.snippets().len(), 1);
        let mut edit = snippet_input("ls -la\r\npwd");
        edit.id = Some(id);
        edit.description = "  liste  ".into();
        data.upsert_snippet(edit).unwrap();
        let snippet = &data.snippets()[0];
        assert_eq!(snippet.content, "ls -la\npwd");
        assert_eq!(snippet.description, "liste");
        let mut unknown = snippet_input("ls");
        unknown.id = Some(Uuid::new_v4());
        assert_eq!(data.upsert_snippet(unknown), Err(VaultError::EntryNotFound));
        data.delete_snippet(id).unwrap();
        assert_eq!(data.delete_snippet(id), Err(VaultError::EntryNotFound));
    }

    #[test]
    fn snippet_content_is_validated() {
        let mut data = VaultData::default();
        for bad in [
            "",
            "   \n ",
            "echo \u{1b}[31m",
            "a\rb",
            "echo \u{7f}",
            "echo \u{0}",
            "echo \u{9b}",
        ] {
            assert_eq!(
                data.upsert_snippet(snippet_input(bad)),
                Err(VaultError::InvalidSnippet),
                "{bad:?}"
            );
        }
        let too_long = "a".repeat(MAX_SNIPPET_LEN + 1);
        assert_eq!(
            data.upsert_snippet(snippet_input(&too_long)),
            Err(VaultError::InvalidSnippet)
        );
        let many: String = (0..=MAX_SNIPPET_VARIABLES)
            .map(|i| format!("{{{{v{i}}}}} "))
            .collect();
        assert_eq!(
            data.upsert_snippet(snippet_input(&many)),
            Err(VaultError::InvalidSnippet)
        );
        assert!(data.upsert_snippet(snippet_input("a\tb\nc")).is_ok());
        let mut bad_desc = snippet_input("ls");
        bad_desc.description = "a\nb".into();
        assert_eq!(
            data.upsert_snippet(bad_desc),
            Err(VaultError::InvalidSnippet)
        );
        for invisible in ["ls\u{202E}fdp", "ls\u{200B}", "\u{FEFF}ls", "a\u{2066}b"] {
            assert_eq!(
                data.upsert_snippet(snippet_input(invisible)),
                Err(VaultError::InvalidSnippet),
                "{invisible:?}"
            );
        }
        let mut bad_name = snippet_input("ls");
        bad_name.name = " ".into();
        assert_eq!(data.upsert_snippet(bad_name), Err(VaultError::InvalidName));
    }

    #[test]
    fn snippet_variables_are_extracted() {
        assert_eq!(
            snippet_variables("a {{service}} {{ x }} {{_n-1}} {{service}} {{9a}} {{{{b}}"),
            vec!["service", "_n-1", "b"]
        );
        assert_eq!(snippet_variables("{{a}"), Vec::<&str>::new());
        assert_eq!(snippet_variables("{{}} {{é}}"), Vec::<&str>::new());
        let long = format!("{{{{{}}}}}", "a".repeat(MAX_VARIABLE_NAME_LEN + 1));
        assert!(snippet_variables(&long).is_empty());
        assert!(is_variable_name("A_b-9"));
        assert!(!is_variable_name("-a"));
    }

    #[test]
    fn vault_without_snippets_still_loads() {
        let mut json = serde_json::to_value(VaultData::default()).unwrap();
        json.as_object_mut().unwrap().remove("snippets");
        let data: VaultData = serde_json::from_value(json).unwrap();
        assert!(data.snippets().is_empty());
        data.check_loaded().unwrap();
    }

    #[test]
    fn invalid_snippets_are_rejected_on_load() {
        let mut data = VaultData::default();
        let snippet = Snippet {
            id: Uuid::new_v4(),
            name: "x".into(),
            content: "ls".into(),
            description: String::new(),
        };
        data.snippets = vec![snippet.clone(); MAX_SNIPPETS + 1];
        assert_eq!(data.check_loaded(), Err(VaultError::InvalidFile));
        data.snippets = vec![snippet.clone()];
        data.check_loaded().unwrap();
        for bad in ["echo \u{1b}[31m", "", "a\r\nb", "ls\u{202E}"] {
            data.snippets = vec![Snippet {
                content: bad.into(),
                ..snippet.clone()
            }];
            assert_eq!(data.check_loaded(), Err(VaultError::InvalidFile), "{bad:?}");
        }
    }

    const SK_LINE: &str =
        "sk-ssh-ed25519@openssh.com AAAAGnNrLXNzaC1lZDI1NTE5QG9wZW5zc2guY29tAAAAIBz1";

    #[test]
    fn agent_key_form_is_checked() {
        assert!(check_agent_key(SK_LINE).is_ok());
        for bad in [
            "",
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5",
            "sk-ssh-ed25519@openssh.com",
            "sk-ssh-ed25519@openssh.com AAAA commentaire",
            "sk-ssh-ed25519@openssh.com AAA",
            "sk-ssh-ed25519@openssh.com AAAA\n",
            "sk-ssh-ed25519@openssh.com  AAAA",
        ] {
            assert_eq!(
                check_agent_key(bad),
                Err(VaultError::InvalidAgentKey),
                "{bad:?}"
            );
        }
        let long = format!("sk-ssh-ed25519@openssh.com {}", "A".repeat(1024));
        assert_eq!(check_agent_key(&long), Err(VaultError::InvalidAgentKey));
    }

    #[test]
    fn identity_with_agent_key_only_is_complete_and_exclusive() {
        let mut data = VaultData::default();
        let mut input = identity_input(None, None);
        input.agent_key = Some(SK_LINE.into());
        let id = data.upsert_identity(input).unwrap();
        assert_eq!(
            data.identity(id).unwrap().agent_key.as_deref(),
            Some(SK_LINE)
        );
        data.validate_all().unwrap();

        let key = data.add_key(new_key()).unwrap();
        let mut both = identity_input(None, Some(key));
        both.agent_key = Some(SK_LINE.into());
        assert_eq!(
            data.upsert_identity(both).err(),
            Some(VaultError::IdentityKeyConflict)
        );

        let mut bad = identity_input(None, None);
        bad.agent_key = Some("ssh-ed25519 AAAA".into());
        assert_eq!(
            data.upsert_identity(bad).err(),
            Some(VaultError::InvalidAgentKey)
        );

        // Une sauvegarde fabriquée avec une clé non FIDO2 ou deux clés est refusée.
        let mut forged = data.clone();
        forged.identities[0].agent_key = Some("ssh-rsa AAAA".into());
        assert_eq!(forged.validate_all(), Err(VaultError::InvalidFile));
        let mut forged = data.clone();
        forged.identities[0].key_id = Some(key);
        assert_eq!(forged.validate_all(), Err(VaultError::InvalidFile));
    }

    #[test]
    fn identities_without_agent_key_keep_their_serialized_form() {
        let mut data = VaultData::default();
        data.upsert_identity(identity_input(Some("pw"), None))
            .unwrap();
        let json = serde_json::to_string(&data).unwrap();
        assert!(!json.contains("agentKey"));
        let back: VaultData = serde_json::from_str(&json).unwrap();
        assert!(back.identities[0].agent_key.is_none());
    }

    #[test]
    fn hosts_can_carry_their_own_key_and_password() {
        let mut data = VaultData::default();
        let key = data.add_key(new_key()).unwrap();
        let mut input = host_input("direct");
        input.key_id = Some(key);
        input.password = PasswordChange::Set(SecretString::from("pw"));
        let id = data.upsert_host(input).unwrap();
        let host = data.host(id).unwrap();
        assert_eq!(host.key_id, Some(key));
        assert!(host.password.is_some());
        assert!(host.has_direct_auth());
        // Le mot de passe n'apparaît jamais dans `Debug`.
        assert!(!format!("{host:?}").contains("pw\""));
        data.validate_all().unwrap();

        // « Garder » conserve le mot de passe ; « retirer » l'efface.
        let mut keep = host_input("direct");
        keep.id = Some(id);
        data.upsert_host(keep).unwrap();
        assert!(data.host(id).unwrap().password.is_some());
        assert_eq!(data.host(id).unwrap().key_id, None);
        let mut clear = host_input("direct");
        clear.id = Some(id);
        clear.password = PasswordChange::Clear;
        data.upsert_host(clear).unwrap();
        assert!(!data.host(id).unwrap().has_direct_auth());

        // Mot de passe vide ou clé inconnue : refusés.
        let mut empty = host_input("x");
        empty.password = PasswordChange::Set(SecretString::from(""));
        assert_eq!(data.upsert_host(empty), Err(VaultError::InvalidSecret));
        let mut unknown = host_input("x");
        unknown.key_id = Some(Uuid::new_v4());
        assert_eq!(data.upsert_host(unknown), Err(VaultError::EntryNotFound));
    }

    #[test]
    fn host_auth_is_identity_or_direct_never_both() {
        let mut data = VaultData::default();
        let key = data.add_key(new_key()).unwrap();
        let identity = data
            .upsert_identity(identity_input(Some("pw"), None))
            .unwrap();
        let mut both = host_input("both");
        both.identity_id = Some(identity);
        both.key_id = Some(key);
        assert_eq!(data.upsert_host(both), Err(VaultError::HostAuthConflict));
        let mut both = host_input("both");
        both.identity_id = Some(identity);
        both.password = PasswordChange::Set(SecretString::from("pw"));
        assert_eq!(data.upsert_host(both), Err(VaultError::HostAuthConflict));

        // Passer d'un mot de passe propre à une identité exige de retirer le mot de passe.
        let mut direct = host_input("h");
        direct.password = PasswordChange::Set(SecretString::from("pw"));
        let id = data.upsert_host(direct).unwrap();
        let mut switch = host_input("h");
        switch.id = Some(id);
        switch.identity_id = Some(identity);
        assert_eq!(data.upsert_host(switch), Err(VaultError::HostAuthConflict));
        let mut switch = host_input("h");
        switch.id = Some(id);
        switch.identity_id = Some(identity);
        switch.password = PasswordChange::Clear;
        data.upsert_host(switch).unwrap();
        assert!(!data.host(id).unwrap().has_direct_auth());

        // Pas de clé SSH sur un hôte RDP (un mot de passe, si).
        let rdp = HostProtocol::Rdp {
            domain: String::new(),
            resolution: RdpResolution::Fullscreen {},
        };
        let mut rdp_key = host_input("rdp");
        rdp_key.protocol = rdp.clone();
        rdp_key.key_id = Some(key);
        assert_eq!(data.upsert_host(rdp_key), Err(VaultError::HostAuthConflict));
        let mut rdp_pw = host_input("rdp");
        rdp_pw.protocol = rdp;
        rdp_pw.password = PasswordChange::Set(SecretString::from("pw"));
        data.upsert_host(rdp_pw).unwrap();

        // Une sauvegarde fabriquée qui mélange les deux est refusée.
        let mut forged = data.clone();
        let last = forged.hosts.len() - 1;
        forged.hosts[last].identity_id = Some(identity);
        assert_eq!(forged.validate_all(), Err(VaultError::InvalidFile));
        let mut forged = data.clone();
        forged.hosts[0].key_id = Some(Uuid::new_v4());
        assert_eq!(forged.validate_all(), Err(VaultError::InvalidFile));
    }

    #[test]
    fn keys_used_directly_by_a_host_cannot_be_deleted() {
        let mut data = VaultData::default();
        let key = data.add_key(new_key()).unwrap();
        let mut input = host_input("h");
        input.key_id = Some(key);
        let host = data.upsert_host(input).unwrap();
        assert_eq!(data.delete_key(key), Err(VaultError::KeyInUse));
        data.delete_host(host).unwrap();
        data.delete_key(key).unwrap();
    }

    #[test]
    fn hosts_without_direct_auth_keep_their_serialized_form() {
        let mut data = VaultData::default();
        data.upsert_host(host_input("h")).unwrap();
        let json = serde_json::to_string(&data).unwrap();
        assert!(!json.contains("keyId") && !json.contains("password"));
        let back: VaultData = serde_json::from_str(&json).unwrap();
        assert!(!back.hosts[0].has_direct_auth());
    }
}
