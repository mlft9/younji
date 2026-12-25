//! Détection du client RDP, lancement supervisé et nettoyage.
//!
//! - **Windows** : fichier `.rdp` temporaire (nom aléatoire, sans mot de passe) et identifiant
//!   `TERMSRV/<hôte>` écrit par l'API du gestionnaire d'identifiants (jamais `cmdkey /pass:`).
//!   Les deux sont supprimés à la fin de mstsc, au plus tard [`CLEANUP_DELAY`] après le
//!   lancement, et à l'arrêt demandé par Younji (verrouillage).
//! - **Linux** : FreeRDP 3 (`xfreerdp3`, ou `xfreerdp` si sa version est vérifiée), mot de passe écrit sur l'entrée standard puis tube
//!   fermé (`/from-stdin:force`).
//!
//! Le mot de passe n'apparaît jamais dans les arguments ni dans l'environnement du processus.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use secrecy::SecretString;
use tempfile::TempPath;

use crate::RdpError;
use crate::target::RdpTarget;

/// Délai maximal de conservation de l'identifiant et du fichier `.rdp` après le lancement.
pub const CLEANUP_DELAY: Duration = Duration::from_secs(60);
/// Fréquence de surveillance du client.
const POLL: Duration = Duration::from_millis(250);
/// Délai maximal de réponse à `xfreerdp --version`.
#[cfg_attr(windows, allow(dead_code))]
const VERSION_TIMEOUT: Duration = Duration::from_secs(3);
/// Taille maximale lue de la réponse à `xfreerdp --version`.
#[cfg_attr(windows, allow(dead_code))]
const VERSION_OUTPUT_MAX: u64 = 4096;
/// Préfixe des fichiers `.rdp` temporaires.
const RDP_FILE_PREFIX: &str = "younji-";

/// Client RDP du système.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RdpClient {
    /// `mstsc.exe` (Windows).
    Mstsc(PathBuf),
    /// FreeRDP 3 (Linux) : `xfreerdp3`, ou `xfreerdp` en version 3.
    FreeRdp(PathBuf),
}

/// Identifiants temporaires que Younji a écrits et pas encore supprimés (cibles en minuscules).
/// Un second lancement vers la même cible est refusé tant que le premier n'a pas nettoyé :
/// sinon il prendrait l'identifiant du premier (autre compte) pour celui de l'utilisateur.
#[derive(Debug, Default)]
pub struct ActiveCredentials(Mutex<HashSet<String>>);

impl ActiveCredentials {
    #[cfg_attr(not(windows), allow(dead_code))]
    fn claim(&self, target: &str) -> Result<(), RdpError> {
        let mut active = self.0.lock().map_err(|_| RdpError::Busy)?;
        if active.insert(target.to_ascii_lowercase()) {
            Ok(())
        } else {
            Err(RdpError::Busy)
        }
    }

    fn release(&self, target: &str) {
        if let Ok(mut active) = self.0.lock() {
            active.remove(&target.to_ascii_lowercase());
        }
    }
}

/// Supprime les identifiants `TERMSRV/*` laissés par une exécution interrompue de Younji
/// (reconnus à leur marqueur ; ceux de l'utilisateur ne sont jamais touchés). Sans effet hors
/// de Windows. Renvoie leur nombre.
pub fn cleanup_stale_credentials() -> usize {
    #[cfg(windows)]
    {
        crate::wincred::cleanup_stale()
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// Cherche le client du système : `%SystemRoot%\System32\mstsc.exe` sous Windows ; sous les
/// autres systèmes, FreeRDP 3 (seul à connaître `/cert:tofu,deny` et `/from-stdin:force`)
/// dans les seuls dossiers **absolus** du `PATH`. Peut attendre [`VERSION_TIMEOUT`] par
/// candidat `xfreerdp` : à appeler hors de l'exécuteur async.
pub fn find_client() -> Result<RdpClient, RdpError> {
    #[cfg(windows)]
    {
        let root = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute() && p.is_dir())
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let mstsc = root.join("System32").join("mstsc.exe");
        if mstsc.is_file() {
            Ok(RdpClient::Mstsc(mstsc))
        } else {
            Err(RdpError::ClientNotFound)
        }
    }
    #[cfg(not(windows))]
    {
        find_freerdp(std::env::var_os("PATH").as_deref())
            .map(RdpClient::FreeRdp)
            .ok_or(RdpError::ClientNotFound)
    }
}

/// Recherche de FreeRDP 3 dans un `PATH` (dossiers relatifs ignorés : ils dépendraient du
/// dossier courant). `xfreerdp3` (Debian, Ubuntu, Arch) est toujours préféré ; `xfreerdp`
/// (Fedora) peut être FreeRDP 2 : il n'est retenu que s'il s'annonce en version 3.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn find_freerdp(path: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    let dirs: Vec<PathBuf> = path
        .map(|p| {
            std::env::split_paths(p)
                .filter(|d| d.is_absolute())
                .collect()
        })
        .unwrap_or_default();
    let candidates = |name: &'static str| {
        dirs.iter()
            .map(move |dir| dir.join(name))
            .filter(|candidate| is_executable(candidate))
    };
    candidates("xfreerdp3")
        .next()
        .or_else(|| candidates("xfreerdp").find(|candidate| is_freerdp3(candidate)))
}

/// Interroge `<programme> --version`, sans aucun secret ni entrée. Tout échec (délai dépassé,
/// sortie inattendue) vaut refus.
#[cfg_attr(windows, allow(dead_code))]
fn is_freerdp3(program: &Path) -> bool {
    use std::io::Read;

    let Ok(mut child) = Command::new(program)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let (sender, receiver) = std::sync::mpsc::channel();
    if let Some(stdout) = child.stdout.take() {
        // Fil séparé : une lecture bloquée ne doit pas dépasser le délai.
        let _ = std::thread::Builder::new()
            .name("younji-rdp-version".into())
            .spawn(move || {
                let mut output = Vec::new();
                let _ = stdout.take(VERSION_OUTPUT_MAX).read_to_end(&mut output);
                let _ = sender.send(output);
            });
    }
    let output = receiver.recv_timeout(VERSION_TIMEOUT).unwrap_or_default();
    let _ = child.kill();
    let _ = child.wait();
    freerdp_major(&String::from_utf8_lossy(&output)) == Some(3)
}

/// Version majeure annoncée : `This is FreeRDP version 3.15.0 (…)`, ou, dans les versions à
/// venir, `This is FreeRDP version [nom] 3.… (…)`.
#[cfg_attr(windows, allow(dead_code))]
fn freerdp_major(output: &str) -> Option<u32> {
    output
        .lines()
        .find_map(|line| line.trim().strip_prefix("This is FreeRDP version "))?
        .split_whitespace()
        .find(|word| !word.starts_with('['))?
        .split_once('.')?
        .0
        .parse()
        .ok()
}

#[cfg_attr(windows, allow(dead_code))]
fn is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

/// Traces temporaires d'un lancement, supprimées une seule fois (et à la destruction).
struct Cleanup {
    rdp_file: Option<TempPath>,
    #[cfg_attr(not(windows), allow(dead_code))]
    credential: Option<String>,
    active: Arc<ActiveCredentials>,
}

impl Cleanup {
    fn run(&mut self) {
        if let Some(file) = self.rdp_file.take()
            && file.close().is_err()
        {
            tracing::warn!("fichier .rdp temporaire non supprimé");
        }
        if let Some(target) = self.credential.take() {
            #[cfg(windows)]
            crate::wincred::delete(&target);
            self.active.release(&target);
        }
    }
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        self.run();
    }
}

struct Inner {
    child: Child,
    cleanup: Cleanup,
    running: bool,
}

/// Client RDP lancé par Younji. [`RdpProcess::terminate`] l'arrête et nettoie.
pub struct RdpProcess {
    inner: Arc<Mutex<Inner>>,
    existing_credential: bool,
}

impl std::fmt::Debug for RdpProcess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RdpProcess").finish_non_exhaustive()
    }
}

impl RdpProcess {
    /// Vrai tant que le client tourne.
    pub fn is_running(&self) -> bool {
        self.inner.lock().map(|i| i.running).unwrap_or(false)
    }

    /// Windows : un identifiant enregistré par l'utilisateur existait déjà pour ce serveur ; il
    /// a été laissé intact et mstsc l'utilise.
    pub fn used_existing_credential(&self) -> bool {
        self.existing_credential
    }

    /// Arrête le client (verrouillage) et supprime ses traces.
    pub fn terminate(&self) {
        if let Ok(mut inner) = self.inner.lock() {
            if inner.running {
                let _ = inner.child.kill();
                let _ = inner.child.wait();
                inner.running = false;
            }
            inner.cleanup.run();
        }
    }
}

/// Lance le client pour la cible. `password` : mot de passe de l'identité (facultatif sous
/// Windows, où mstsc le demande lui-même ; obligatoire avec FreeRDP). `temp_dir` : dossier
/// privé de l'application pour le fichier `.rdp`. `active` : identifiants temporaires en cours,
/// partagés par tous les lancements de l'application.
pub fn launch(
    client: &RdpClient,
    target: &RdpTarget,
    password: Option<&SecretString>,
    temp_dir: &Path,
    active: &Arc<ActiveCredentials>,
) -> Result<RdpProcess, RdpError> {
    let (child, cleanup, existing_credential) = match client {
        RdpClient::Mstsc(program) => spawn_mstsc(program, target, password, temp_dir, active)?,
        RdpClient::FreeRdp(program) => (
            spawn_freerdp(program, target, password)?,
            Cleanup {
                rdp_file: None,
                credential: None,
                active: active.clone(),
            },
            false,
        ),
    };
    let inner = Arc::new(Mutex::new(Inner {
        child,
        cleanup,
        running: true,
    }));
    supervise(inner.clone());
    tracing::debug!("client RDP lancé");
    Ok(RdpProcess {
        inner,
        existing_credential,
    })
}

/// Surveille le client : nettoyage à sa fin ou au plus tard après [`CLEANUP_DELAY`], puis
/// attente de sa fin pour ne pas laisser de processus zombie.
fn supervise(inner: Arc<Mutex<Inner>>) {
    let spawned = std::thread::Builder::new()
        .name("younji-rdp".into())
        .spawn(move || {
            let start = Instant::now();
            loop {
                std::thread::sleep(POLL);
                let Ok(mut guard) = inner.lock() else {
                    return;
                };
                if !guard.running {
                    guard.cleanup.run();
                    return;
                }
                match guard.child.try_wait() {
                    Ok(Some(_)) | Err(_) => {
                        guard.running = false;
                        guard.cleanup.run();
                        tracing::debug!("client RDP terminé");
                        return;
                    }
                    Ok(None) => {
                        if start.elapsed() >= CLEANUP_DELAY {
                            guard.cleanup.run();
                        }
                    }
                }
            }
        });
    if spawned.is_err() {
        tracing::warn!("surveillance du client RDP impossible");
    }
}

fn spawn_freerdp(
    program: &Path,
    target: &RdpTarget,
    password: Option<&SecretString>,
) -> Result<Child, RdpError> {
    use std::io::Write;

    let password = password.ok_or(RdpError::PasswordRequired)?;
    let input = crate::freerdp::freerdp_stdin(target, password)?;
    let mut child = Command::new(program)
        .args(crate::freerdp::freerdp_args(target, true))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| {
            tracing::warn!(%error, "lancement de FreeRDP impossible");
            RdpError::LaunchFailed
        })?;
    // Écriture puis fermeture immédiate du tube : FreeRDP ne lit rien d'autre sur l'entrée.
    let written = child
        .stdin
        .take()
        .map(|mut stdin| stdin.write_all(&input).and_then(|()| stdin.flush()));
    if !matches!(written, Some(Ok(()))) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(RdpError::LaunchFailed);
    }
    Ok(child)
}

#[cfg_attr(not(windows), allow(unused_variables, unused_mut))]
fn spawn_mstsc(
    program: &Path,
    target: &RdpTarget,
    password: Option<&SecretString>,
    temp_dir: &Path,
    active: &Arc<ActiveCredentials>,
) -> Result<(Child, Cleanup, bool), RdpError> {
    let mut cleanup = Cleanup {
        rdp_file: Some(write_rdp_file(target, temp_dir)?),
        credential: None,
        active: active.clone(),
    };
    let mut existing = false;
    #[cfg(windows)]
    if let Some(password) = password {
        use crate::wincred::Existing;
        let name = crate::wincred::target_name(target.address());
        active.claim(&name)?;
        match crate::wincred::existing(&name) {
            Existing::User => {
                // Identifiant de l'utilisateur : ni écrasé, ni supprimé.
                active.release(&name);
                existing = true;
            }
            // Identifiant marqué par une **autre** instance de Younji (les restes d'un arrêt
            // brutal sont supprimés au démarrage) : ne pas l'écraser avec un autre compte.
            Existing::Younji => {
                active.release(&name);
                return Err(RdpError::Busy);
            }
            Existing::None => {
                cleanup.credential = Some(name.clone());
                let username = if target.domain().is_empty() || target.username_has_domain() {
                    target.username().to_owned()
                } else {
                    format!("{}\\{}", target.domain(), target.username())
                };
                crate::wincred::write(&name, &username, password)?;
            }
        }
    }
    let file = cleanup
        .rdp_file
        .as_ref()
        .map(|f| f.to_path_buf())
        .ok_or(RdpError::TempFileFailed)?;
    let child = Command::new(program)
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| {
            tracing::warn!(%error, "lancement de mstsc impossible");
            RdpError::LaunchFailed
        })?;
    // En cas d'échec ci-dessus, `cleanup` est détruit : fichier et identifiant supprimés.
    Ok((child, cleanup, existing))
}

/// Écrit le fichier `.rdp` (nom aléatoire, 0600 sous Unix) dans le dossier privé.
fn write_rdp_file(target: &RdpTarget, dir: &Path) -> Result<TempPath, RdpError> {
    use std::io::Write;

    create_private_dir(dir).map_err(|_| RdpError::TempFileFailed)?;
    let mut file = tempfile::Builder::new()
        .prefix(RDP_FILE_PREFIX)
        .suffix(".rdp")
        .tempfile_in(dir)
        .map_err(|_| RdpError::TempFileFailed)?;
    file.write_all(crate::rdpfile::rdp_file(target).as_bytes())
        .and_then(|()| file.flush())
        .map_err(|_| RdpError::TempFileFailed)?;
    Ok(file.into_temp_path())
}

fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Supprime les fichiers `.rdp` restés d'une exécution interrompue. Renvoie leur nombre.
pub fn cleanup_stale(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with(RDP_FILE_PREFIX) && name.ends_with(".rdp")
        })
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter(|e| std::fs::remove_file(e.path()).is_ok())
        .count()
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::Resolution;

    fn target() -> RdpTarget {
        RdpTarget::new("win.lab", 3389, "alice", "LAB", Resolution::Fullscreen).unwrap()
    }

    /// Faux client : enregistre ses arguments et son entrée standard, puis attend un peu.
    fn fake_client(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        let out = dir.display();
        std::fs::write(
            &path,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > {out}/args\nenv > {out}/env\ncat > {out}/stdin\nsleep 30\n"
            ),
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn wait_for(path: &Path) -> String {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            if let Ok(text) = std::fs::read_to_string(path)
                && !text.is_empty()
            {
                return text;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("fichier attendu absent");
    }

    #[test]
    fn freerdp_gets_the_password_on_stdin_only() {
        let dir = tempfile::tempdir().unwrap();
        let client = RdpClient::FreeRdp(fake_client(dir.path(), "xfreerdp3"));
        let password = SecretString::from("Mot-De-Passe-Unique-42");
        let process = launch(
            &client,
            &target(),
            Some(&password),
            dir.path(),
            &Arc::default(),
        )
        .unwrap();
        let stdin = wait_for(&dir.path().join("stdin"));
        assert_eq!(stdin, "Mot-De-Passe-Unique-42\n");
        let args = wait_for(&dir.path().join("args"));
        assert!(!args.contains("Mot-De-Passe-Unique-42"), "{args}");
        assert!(args.contains("/from-stdin:force"));
        let env = wait_for(&dir.path().join("env"));
        assert!(!env.contains("Mot-De-Passe-Unique-42"));
        assert!(process.is_running());
        process.terminate();
        assert!(!process.is_running());
    }

    #[test]
    fn freerdp_requires_a_password() {
        let dir = tempfile::tempdir().unwrap();
        let client = RdpClient::FreeRdp(fake_client(dir.path(), "xfreerdp"));
        assert_eq!(
            launch(&client, &target(), None, dir.path(), &Arc::default()).unwrap_err(),
            RdpError::PasswordRequired
        );
    }

    #[test]
    fn the_rdp_file_is_private_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let rdp_dir = dir.path().join("rdp");
        let client = RdpClient::Mstsc(fake_client(dir.path(), "mstsc"));
        let process = launch(&client, &target(), None, &rdp_dir, &Arc::default()).unwrap();
        let args = wait_for(&dir.path().join("args"));
        let file = PathBuf::from(args.trim());
        assert!(file.starts_with(&rdp_dir));
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0);
        assert_eq!(
            std::fs::metadata(&rdp_dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("full address:s:win.lab:3389")
        );
        process.terminate();
        assert!(!file.exists());
    }

    #[test]
    fn the_rdp_file_is_removed_when_the_client_exits() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("quick");
        std::fs::write(&program, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Un autre test qui lance un processus au même moment peut garder ouvert, le temps de
        // son `exec`, le descripteur d'écriture du script : son exécution échoue alors
        // (ETXTBSY, course connue sous Linux). On réessaie brièvement.
        let mut attempts = 0;
        let process = loop {
            match launch(
                &RdpClient::Mstsc(program.clone()),
                &target(),
                None,
                dir.path(),
                &Arc::default(),
            ) {
                Ok(process) => break process,
                Err(RdpError::LaunchFailed) if attempts < 20 => {
                    attempts += 1;
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(error) => panic!("lancement impossible : {error:?}"),
            }
        };
        let start = Instant::now();
        while process.is_running() && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!process.is_running());
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(cleanup_stale(dir.path()), 0);
    }

    #[test]
    fn freerdp_is_searched_in_absolute_path_entries_only() {
        let dir = tempfile::tempdir().unwrap();
        fake_client(dir.path(), "xfreerdp");
        let found = fake_client(dir.path(), "xfreerdp3");
        let path =
            std::env::join_paths([PathBuf::from("relative"), dir.path().to_path_buf()]).unwrap();
        assert_eq!(find_freerdp(Some(&path)), Some(found));
        assert_eq!(
            find_freerdp(Some(std::ffi::OsStr::new("relative:bin"))),
            None
        );
        assert_eq!(find_freerdp(None), None);
    }

    /// Faux `xfreerdp` : script dont le corps est donné.
    fn fake_xfreerdp(dir: &Path, body: &str) -> PathBuf {
        let path = dir.join("xfreerdp");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[test]
    fn xfreerdp_is_accepted_in_version_3() {
        let dir = tempfile::tempdir().unwrap();
        let body = "[ \"$*\" = --version ] && echo 'This is FreeRDP version 3.15.0 (3.15.0)'";
        let found = fake_xfreerdp(dir.path(), body);
        // ETXTBSY possible (voir plus haut) : on réessaie brièvement.
        let accepted = (0..20).any(|_| {
            find_freerdp(Some(dir.path().as_os_str())) == Some(found.clone()) || {
                std::thread::sleep(Duration::from_millis(50));
                false
            }
        });
        assert!(accepted);
    }

    #[test]
    fn xfreerdp_is_refused_in_version_2_or_without_an_answer() {
        for body in [
            "echo 'This is FreeRDP version 2.11.7 (2.11.7)'",
            "echo 'autre programme 3.0'",
            "exit 1",
            "exec sleep 30",
        ] {
            let dir = tempfile::tempdir().unwrap();
            fake_xfreerdp(dir.path(), body);
            let start = Instant::now();
            assert_eq!(find_freerdp(Some(dir.path().as_os_str())), None, "{body}");
            assert!(start.elapsed() < Duration::from_secs(15), "{body}");
        }
    }

    #[test]
    fn the_freerdp_version_is_parsed_strictly() {
        let major = |v: &str| freerdp_major(&format!("This is FreeRDP version {v}\n"));
        assert_eq!(major("3.33.1 (3.33.1)"), Some(3));
        assert_eq!(major("3.5.1-dev0 (n/a)"), Some(3));
        assert_eq!(major("[xfreerdp] 3.34.0 (abc)"), Some(3));
        assert_eq!(major("2.11.7 (2.11.7)"), Some(2));
        assert_eq!(major("30.1.0 (x)"), Some(30));
        assert_eq!(major("3"), None);
        assert_eq!(major(""), None);
        assert_eq!(freerdp_major("3.15.0"), None);
    }

    #[test]
    fn a_target_cannot_be_claimed_twice() {
        let active = ActiveCredentials::default();
        active.claim("TERMSRV/srv").unwrap();
        assert_eq!(active.claim("termsrv/SRV"), Err(RdpError::Busy));
        active.release("TERMSRV/srv");
        assert!(active.claim("TERMSRV/srv").is_ok());
    }

    #[test]
    fn stale_rdp_files_are_removed() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("younji-abc.rdp"), "x").unwrap();
        std::fs::write(dir.path().join("autre.rdp"), "x").unwrap();
        assert_eq!(cleanup_stale(dir.path()), 1);
        assert!(dir.path().join("autre.rdp").exists());
    }
}
