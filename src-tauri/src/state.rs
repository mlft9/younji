//! État partagé de l'application : sessions SSH ouvertes, fichiers de clé sélectionnés et
//! registre SFTP (clients, dossiers locaux, éditions), qui vit et meurt avec les sessions.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use core_ssh::known_hosts::KeyInfo;
use core_ssh::{KnownHosts, SessionHandle};

use crate::error::AppError;
use crate::sftp_state::SftpRegistry;

/// Nombre maximal de sessions SSH simultanées (protège contre une interface emballée).
pub const MAX_SESSIONS: usize = 64;
/// Nombre maximal de fichiers de clé mémorisés ; au-delà, les plus anciens sont oubliés.
const MAX_KEY_FILES: usize = 32;

/// Identifiant opaque d'une session, attribué par le cœur.
pub type SessionId = u64;
/// Identifiant opaque d'un fichier de clé choisi par l'utilisateur.
pub type KeyFileId = u64;

type Sessions = Arc<Mutex<HashMap<SessionId, SessionEntry>>>;

/// Session enregistrée et sa garde de confiance.
struct SessionEntry {
    handle: Arc<SessionHandle>,
    trust: Arc<NativeTrust>,
}

/// Garde de confiance d'une session : clé d'hôte inconnue en attente de décision.
///
/// Menace M4 : l'interface choisit l'hôte, donc l'adresse où partiront les secrets du coffre,
/// et c'est elle qui transmet la décision sur une clé d'hôte inconnue. Une clé acceptée est
/// enregistrée, puis vaut pour **toutes** les connexions suivantes, y compris celles qui
/// utilisent des secrets du coffre. Son acceptation n'est donc jamais prise sur la seule
/// parole de l'interface, quelle que soit la session : le cœur la fait confirmer par une
/// fenêtre native (ADR-061). La garde retient la clé présentée par le serveur, pour que la
/// confirmation montre l'empreinte réelle et non une empreinte fournie par l'interface.
#[derive(Debug)]
pub struct NativeTrust {
    host_pattern: String,
    pending: Mutex<Option<KeyInfo>>,
}

impl NativeTrust {
    /// Garde pour l'hôte `host_pattern` (`hôte` ou `[hôte]:port`, déjà normalisé).
    pub fn new(host_pattern: String) -> Self {
        Self {
            host_pattern,
            pending: Mutex::new(None),
        }
    }

    /// Hôte tel qu'il figurera dans les clés connues.
    pub fn host_pattern(&self) -> &str {
        &self.host_pattern
    }

    /// Retient la clé inconnue présentée par le serveur.
    pub fn record(&self, key: KeyInfo) {
        if let Ok(mut pending) = self.pending.lock() {
            *pending = Some(key);
        }
    }

    /// Clé inconnue en attente de décision, retirée de la garde (une seule confirmation).
    pub fn take(&self) -> Option<KeyInfo> {
        self.pending
            .lock()
            .ok()
            .and_then(|mut pending| pending.take())
    }
}

/// Sessions SSH et fichiers de clé.
///
/// Les fichiers de clé sont désignés par un identifiant opaque : l'interface ne manipule
/// jamais de chemin, et ne peut donc pas faire lire au cœur un fichier que l'utilisateur
/// n'a pas choisi lui-même dans la boîte de dialogue du système.
pub struct SessionManager {
    sessions: Sessions,
    key_files: Mutex<Vec<(KeyFileId, PathBuf)>>,
    next_id: AtomicU64,
    known_hosts: Arc<KnownHosts>,
    sftp: Arc<SftpRegistry>,
}

impl SessionManager {
    /// Crée le gestionnaire avec les clés d'hôte connues de l'application (dans le coffre).
    pub fn new(known_hosts: Arc<KnownHosts>) -> Self {
        Self {
            sessions: Arc::default(),
            key_files: Mutex::default(),
            next_id: AtomicU64::new(1),
            known_hosts,
            sftp: Arc::default(),
        }
    }

    /// Registre SFTP (clients ouverts sur les sessions, dossiers locaux, éditions).
    pub fn sftp(&self) -> &SftpRegistry {
        &self.sftp
    }

    /// Fichier des clés d'hôte connues.
    pub fn known_hosts(&self) -> Arc<KnownHosts> {
        self.known_hosts.clone()
    }

    fn next_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    fn lock_sessions(&self) -> Result<MutexGuard<'_, HashMap<SessionId, SessionEntry>>, AppError> {
        self.sessions.lock().map_err(|_| AppError::INTERNAL)
    }

    /// Enregistre une session. `start` reçoit l'identifiant attribué et un moyen de retirer la
    /// session quand elle se termine. Le verrou est tenu pendant le démarrage : une session qui
    /// échoue immédiatement ne peut pas se retirer avant d'avoir été enregistrée.
    ///
    /// `trust` : garde de confiance de la session ([`NativeTrust`]).
    pub fn insert_session(
        &self,
        trust: Arc<NativeTrust>,
        start: impl FnOnce(SessionId, SessionRemover) -> SessionHandle,
    ) -> Result<SessionId, AppError> {
        let mut sessions = self.lock_sessions()?;
        if sessions.len() >= MAX_SESSIONS {
            return Err(AppError::TOO_MANY_SESSIONS);
        }
        let id = self.next_id();
        let remover = SessionRemover {
            sessions: self.sessions.clone(),
            sftp: self.sftp.clone(),
            id,
        };
        let handle = Arc::new(start(id, remover));
        sessions.insert(id, SessionEntry { handle, trust });
        Ok(id)
    }

    /// Session ouverte correspondant à l'identifiant.
    pub fn session(&self, id: SessionId) -> Result<Arc<SessionHandle>, AppError> {
        self.lock_sessions()?
            .get(&id)
            .map(|entry| entry.handle.clone())
            .ok_or(AppError::SESSION_NOT_FOUND)
    }

    /// Session et sa garde de confiance.
    pub fn session_with_trust(
        &self,
        id: SessionId,
    ) -> Result<(Arc<SessionHandle>, Arc<NativeTrust>), AppError> {
        self.lock_sessions()?
            .get(&id)
            .map(|entry| (entry.handle.clone(), entry.trust.clone()))
            .ok_or(AppError::SESSION_NOT_FOUND)
    }

    /// Ferme et oublie une session.
    pub fn close_session(&self, id: SessionId) -> Result<(), AppError> {
        let entry = self
            .lock_sessions()?
            .remove(&id)
            .ok_or(AppError::SESSION_NOT_FOUND)?;
        entry.handle.close();
        self.sftp.close_session(id);
        Ok(())
    }

    /// Ferme toutes les sessions (rechargement de l'interface : plus personne ne les pilote),
    /// avec leurs clients SFTP, transferts et éditions, et oublie les dossiers locaux.
    pub fn close_all_sessions(&self) {
        self.sftp.close_all();
        let handles: Vec<_> = match self.sessions.lock() {
            Ok(mut sessions) => sessions.drain().map(|(_, entry)| entry.handle).collect(),
            Err(_) => return,
        };
        for handle in handles {
            handle.close();
        }
    }

    /// Mémorise un fichier de clé choisi par l'utilisateur et renvoie son identifiant.
    pub fn remember_key_file(&self, path: PathBuf) -> Result<KeyFileId, AppError> {
        let mut files = self.key_files.lock().map_err(|_| AppError::INTERNAL)?;
        if files.len() >= MAX_KEY_FILES {
            files.remove(0);
        }
        let id = self.next_id();
        files.push((id, path));
        Ok(id)
    }

    /// Oublie tous les fichiers de clé choisis (verrouillage, ADR-026) : un identifiant
    /// obtenu avant ne vaut plus rien, même après le déverrouillage suivant.
    pub fn forget_key_files(&self) {
        if let Ok(mut files) = self.key_files.lock() {
            files.clear();
        }
    }

    /// Chemin d'un fichier de clé précédemment choisi.
    pub fn key_file(&self, id: KeyFileId) -> Result<PathBuf, AppError> {
        self.key_files
            .lock()
            .map_err(|_| AppError::INTERNAL)?
            .iter()
            .find(|(candidate, _)| *candidate == id)
            .map(|(_, path)| path.clone())
            .ok_or(AppError::KEY_FILE_UNKNOWN)
    }
}

/// Retire une session du gestionnaire quand elle se termine d'elle-même.
pub struct SessionRemover {
    sessions: Sessions,
    sftp: Arc<SftpRegistry>,
    id: SessionId,
}

impl SessionRemover {
    /// Retire la session (sans effet si elle a déjà été fermée) et ferme ses clients SFTP.
    pub fn remove(&self) {
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.remove(&self.id);
        }
        self.sftp.close_session(self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_files_are_only_reachable_by_their_id() {
        let manager = SessionManager::new(Arc::new(KnownHosts::new("known_hosts")));
        let id = manager.remember_key_file(PathBuf::from("/cle")).unwrap();
        assert_eq!(manager.key_file(id).unwrap(), PathBuf::from("/cle"));
        assert_eq!(manager.key_file(id + 1000), Err(AppError::KEY_FILE_UNKNOWN));
    }

    #[test]
    fn locking_forgets_the_chosen_key_files() {
        let manager = SessionManager::new(Arc::new(KnownHosts::new("known_hosts")));
        let id = manager.remember_key_file(PathBuf::from("/cle")).unwrap();
        manager.forget_key_files();
        assert_eq!(manager.key_file(id), Err(AppError::KEY_FILE_UNKNOWN));
        // Les identifiants ne sont pas réattribués : un ancien ne désigne jamais un nouveau.
        let new = manager.remember_key_file(PathBuf::from("/autre")).unwrap();
        assert_ne!(new, id);
        assert_eq!(manager.key_file(id), Err(AppError::KEY_FILE_UNKNOWN));
    }

    #[test]
    fn oldest_key_files_are_forgotten() {
        let manager = SessionManager::new(Arc::new(KnownHosts::new("known_hosts")));
        let first = manager.remember_key_file(PathBuf::from("/0")).unwrap();
        for i in 1..=MAX_KEY_FILES {
            manager
                .remember_key_file(PathBuf::from(format!("/{i}")))
                .unwrap();
        }
        assert_eq!(manager.key_file(first), Err(AppError::KEY_FILE_UNKNOWN));
    }

    #[test]
    fn unknown_sessions_are_reported() {
        let manager = SessionManager::new(Arc::new(KnownHosts::new("known_hosts")));
        assert_eq!(
            manager.session(42).unwrap_err(),
            AppError::SESSION_NOT_FOUND
        );
        assert_eq!(manager.close_session(42), Err(AppError::SESSION_NOT_FOUND));
    }
}
