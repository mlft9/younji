//! Ouverture d'un lien dans le navigateur du système (liens du terminal, SECURITE.md §4.2,
//! ADR-051).
//!
//! L'interface est non fiable (menace M4 : dépendance npm compromise dans la WebView). Une
//! demande d'ouverture n'est donc **jamais** exécutée sur la seule parole de l'interface :
//! 1. l'adresse est revalidée ici. Seuls `http:` et `https:` sont admis (jamais `file:`,
//!    `javascript:`, schémas d'applications…), avec un hôte, sans identifiants intégrés
//!    (`user:pass@`, qui servent à déguiser une adresse), et de longueur raisonnable ;
//! 2. le cœur affiche lui-même une **confirmation native** (hors WebView, qu'aucun script ne
//!    peut cliquer ni masquer) qui montre le site et l'adresse normalisée (ASCII, hôte en
//!    punycode) ;
//! 3. une seule confirmation à la fois, et une pause après un refus, pour qu'un script ne
//!    puisse pas harceler l'utilisateur jusqu'à obtenir un clic ;
//! 4. un « Ouvrir » donné moins d'une seconde après l'affichage n'est pas pris en compte (la
//!    confirmation réapparaît) : une touche Entrée tapée dans le terminal au moment où un
//!    script fait surgir la fenêtre ne vaut pas accord.
//!
//! C'est l'adresse normalisée par l'analyseur qui est transmise au système, en argument d'un
//! processus (jamais interprétée par un shell).

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, State, Url, WebviewWindow};
use tauri_plugin_dialog::{
    DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult,
};

use crate::error::AppError;

/// Longueur maximale d'une adresse ouverte.
const MAX_URL_LEN: usize = 2048;
/// Durée minimale d'affichage avant qu'un « Ouvrir » soit pris en compte.
const MIN_READ_TIME: Duration = Duration::from_secs(1);
/// Pause imposée après un refus : aucune nouvelle confirmation pendant ce délai.
const DECLINE_COOLDOWN: Duration = Duration::from_secs(3);
/// Nombre maximal d'affichages pour une même demande (accords trop rapides compris).
const MAX_PROMPTS: u32 = 3;

/// Adresse validée, prête à être montrée puis ouverte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalUrl {
    /// Forme normalisée par l'analyseur (ASCII uniquement).
    pub normalized: String,
    /// Hôte tel qu'il sera contacté (punycode pour un nom internationalisé).
    pub host: String,
}

/// Valide une adresse et renvoie sa forme normalisée.
pub fn validate_external_url(raw: &str) -> Result<ExternalUrl, AppError> {
    if raw.len() > MAX_URL_LEN || raw.chars().any(char::is_control) {
        return Err(AppError::URL_INVALID);
    }
    let url = Url::parse(raw).map_err(|_| AppError::URL_INVALID)?;
    let host = match url.host_str() {
        Some(h) if !h.is_empty() => h.to_owned(),
        _ => return Err(AppError::URL_INVALID),
    };
    let valid = matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none();
    if !valid {
        return Err(AppError::URL_INVALID);
    }
    let normalized = url.to_string();
    // L'analyseur encode en pourcentage tout caractère non ASCII : l'adresse montrée ne peut
    // contenir ni caractère invisible, ni caractère bidirectionnel. Vérifié par précaution.
    if normalized.len() > MAX_URL_LEN || !normalized.is_ascii() || !host.is_ascii() {
        return Err(AppError::URL_INVALID);
    }
    Ok(ExternalUrl { normalized, host })
}

/// Langue de la confirmation native. Une valeur inconnue retombe sur le français : la langue
/// ne choisit qu'entre deux textes constants, l'interface ne peut rien y injecter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogLanguage {
    Fr,
    En,
}

impl DialogLanguage {
    pub fn from_hint(hint: &str) -> Self {
        if hint == "en" || hint.starts_with("en-") {
            Self::En
        } else {
            Self::Fr
        }
    }
}

/// Textes de la confirmation native.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmText {
    pub title: &'static str,
    pub message: String,
    pub open: &'static str,
    pub cancel: &'static str,
}

/// Construit le texte de la confirmation. Seules l'adresse et l'hôte validés y figurent.
pub fn confirm_text(language: DialogLanguage, url: &ExternalUrl) -> ConfirmText {
    match language {
        DialogLanguage::Fr => ConfirmText {
            title: "Ouvrir un lien externe ?",
            message: format!(
                "Younji va ouvrir cette adresse dans votre navigateur. Le texte affiché dans le \
                 terminal peut différer de l'adresse réelle : vérifiez le site avant de \
                 continuer.\n\nSite : {}\n\nAdresse complète :\n{}",
                url.host, url.normalized
            ),
            open: "Ouvrir dans le navigateur",
            cancel: "Annuler",
        },
        DialogLanguage::En => ConfirmText {
            title: "Open an external link?",
            message: format!(
                "Younji is about to open this address in your browser. The text shown in the \
                 terminal may differ from the real address: check the site before you \
                 continue.\n\nSite: {}\n\nFull address:\n{}",
                url.host, url.normalized
            ),
            open: "Open in browser",
            cancel: "Cancel",
        },
    }
}

/// Suite donnée à une réponse de la confirmation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Open,
    Decline,
    /// « Ouvrir » trop rapide : réflexe ou touche Entrée, la confirmation est réaffichée.
    AskAgain,
}

/// Décide de la suite. Seul un « Ouvrir » explicite, donné après le délai de lecture, ouvre.
pub fn verdict(open_pressed: bool, shown_for: Duration) -> Verdict {
    match (open_pressed, shown_for >= MIN_READ_TIME) {
        (true, true) => Verdict::Open,
        (true, false) => Verdict::AskAgain,
        (false, _) => Verdict::Decline,
    }
}

/// Garde des confirmations : une seule à la fois, pause après un refus.
#[derive(Debug, Default)]
pub struct LinkGate {
    inner: Mutex<GateState>,
}

#[derive(Debug, Default)]
struct GateState {
    pending: bool,
    blocked_until: Option<Instant>,
}

/// Confirmation en cours. La libère à la destruction (y compris si la commande est abandonnée).
#[derive(Debug)]
pub struct GateTicket<'a> {
    gate: &'a LinkGate,
    declined: bool,
}

impl LinkGate {
    /// Réserve la confirmation, ou refuse (`url.busy`) si une autre est affichée ou si un refus
    /// est trop récent.
    pub fn begin(&self, now: Instant) -> Result<GateTicket<'_>, AppError> {
        let mut state = self.inner.lock().map_err(|_| AppError::INTERNAL)?;
        if state.pending || state.blocked_until.is_some_and(|until| now < until) {
            return Err(AppError::URL_BUSY);
        }
        state.pending = true;
        state.blocked_until = None;
        Ok(GateTicket {
            gate: self,
            declined: true,
        })
    }
}

impl GateTicket<'_> {
    /// Indique que l'utilisateur a accepté : pas de pause à la libération.
    pub fn accepted(&mut self) {
        self.declined = false;
    }
}

impl Drop for GateTicket<'_> {
    fn drop(&mut self) {
        // Un verrou empoisonné reste bloqué : plus aucune confirmation (choix le plus sûr).
        if let Ok(mut state) = self.gate.inner.lock() {
            state.pending = false;
            if self.declined {
                state.blocked_until = Some(Instant::now() + DECLINE_COOLDOWN);
            }
        }
    }
}

/// Affiche la confirmation native et attend la réponse.
async fn ask(
    app: &AppHandle,
    window: &WebviewWindow,
    text: &ConfirmText,
) -> Result<bool, AppError> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    app.dialog()
        .message(text.message.clone())
        .title(text.title)
        .parent(window)
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            text.open.to_owned(),
            text.cancel.to_owned(),
        ))
        .show_with_result(move |result| {
            let _ = sender.send(result);
        });
    let result = receiver.await.map_err(|_| AppError::DIALOG_FAILED)?;
    // Seul le bouton « Ouvrir » vaut accord : Échap, fermeture ou tout autre résultat refusent.
    Ok(matches!(result, MessageDialogResult::Custom(label) if label == text.open))
}

/// Ouvre un lien `http(s)` dans le navigateur par défaut, après confirmation native.
///
/// Renvoie `true` si le lien a été ouvert, `false` si l'utilisateur a refusé.
#[tauri::command]
pub async fn open_external_url(
    url: String,
    language: String,
    app: AppHandle,
    window: WebviewWindow,
    gate: State<'_, LinkGate>,
) -> Result<bool, AppError> {
    let url = validate_external_url(&url)?;
    let text = confirm_text(DialogLanguage::from_hint(&language), &url);
    let mut ticket = gate.begin(Instant::now())?;

    let mut opened = false;
    for _ in 0..MAX_PROMPTS {
        let shown_at = Instant::now();
        let open_pressed = ask(&app, &window, &text).await?;
        match verdict(open_pressed, shown_at.elapsed()) {
            Verdict::Open => {
                opened = true;
                break;
            }
            Verdict::Decline => break,
            Verdict::AskAgain => {
                tracing::info!("ouverture de lien confirmée trop vite : confirmation réaffichée");
            }
        }
    }
    if !opened {
        return Ok(false);
    }
    ticket.accepted();
    drop(ticket);

    let target = url.normalized;
    tauri::async_runtime::spawn_blocking(move || open::that_detached(target))
        .await
        .map_err(|_| AppError::INTERNAL)?
        .map_err(|error| {
            tracing::warn!(%error, "ouverture du navigateur impossible");
            AppError::URL_OPEN_FAILED
        })?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn normalized(raw: &str) -> String {
        validate_external_url(raw).unwrap().normalized
    }

    #[test]
    fn accepts_http_and_https() {
        assert_eq!(
            normalized("https://example.com/a?b=c&d=e#f"),
            "https://example.com/a?b=c&d=e#f"
        );
        assert_eq!(
            normalized("http://192.168.1.10:8080"),
            "http://192.168.1.10:8080/"
        );
        // Le nom d'hôte est normalisé (punycode), ce qui révèle les homographes.
        let homograph = validate_external_url("https://exаmple.com/").unwrap();
        assert_eq!(homograph.normalized, "https://xn--exmple-4nf.com/");
        assert_eq!(homograph.host, "xn--exmple-4nf.com");
    }

    #[test]
    fn normalized_url_is_ascii_only() {
        // Caractères bidirectionnels et invisibles : encodés, donc visibles dans la confirmation.
        let url = validate_external_url("https://example.com/\u{202E}fdp.exe\u{200B}").unwrap();
        assert!(url.normalized.is_ascii());
        assert!(url.normalized.contains("%E2%80%AE"));
    }

    #[test]
    fn rejects_dangerous_or_malformed_urls() {
        let long = format!("https://example.com/{}", "a".repeat(MAX_URL_LEN));
        for bad in [
            "file:///C:/Windows/System32/calc.exe",
            "javascript:alert(1)",
            "ms-settings:",
            "ssh://host",
            "ftp://example.com",
            "https://user:pass@example.com",
            "https://user@example.com",
            "https://exa\nmple.com",
            "\\\\server\\share",
            "C:\\Windows\\notepad.exe",
            "example.com",
            "",
            long.as_str(),
        ] {
            assert_eq!(
                validate_external_url(bad),
                Err(AppError::URL_INVALID),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn confirmation_shows_host_and_full_address() {
        let url = validate_external_url("https://evil.example/?d=carnet").unwrap();
        for language in [DialogLanguage::Fr, DialogLanguage::En] {
            let text = confirm_text(language, &url);
            assert!(text.message.contains("evil.example"));
            assert!(text.message.contains("https://evil.example/?d=carnet"));
            assert_ne!(text.open, text.cancel);
        }
        assert_eq!(confirm_text(DialogLanguage::En, &url).cancel, "Cancel");
    }

    #[test]
    fn language_hint_is_a_closed_choice() {
        assert_eq!(DialogLanguage::from_hint("en"), DialogLanguage::En);
        assert_eq!(DialogLanguage::from_hint("en-US"), DialogLanguage::En);
        assert_eq!(DialogLanguage::from_hint("fr"), DialogLanguage::Fr);
        assert_eq!(
            DialogLanguage::from_hint("<b>pirate</b>"),
            DialogLanguage::Fr
        );
        assert_eq!(DialogLanguage::from_hint(""), DialogLanguage::Fr);
    }

    #[test]
    fn only_a_deliberate_open_is_accepted() {
        assert_eq!(verdict(true, MIN_READ_TIME), Verdict::Open);
        assert_eq!(verdict(true, Duration::from_secs(10)), Verdict::Open);
        // Entrée tapée au moment où la fenêtre surgit : redemandé, jamais ouvert.
        assert_eq!(verdict(true, Duration::from_millis(80)), Verdict::AskAgain);
        assert_eq!(verdict(false, Duration::from_secs(10)), Verdict::Decline);
        assert_eq!(verdict(false, Duration::ZERO), Verdict::Decline);
    }

    #[test]
    fn gate_allows_one_confirmation_at_a_time() {
        let gate = LinkGate::default();
        let now = Instant::now();
        let mut first = gate.begin(now).unwrap();
        assert_eq!(gate.begin(now).unwrap_err(), AppError::URL_BUSY);
        first.accepted();
        drop(first);
        // Après un accord, aucune pause.
        assert!(gate.begin(Instant::now()).is_ok());
    }

    #[test]
    fn gate_pauses_after_a_decline() {
        let gate = LinkGate::default();
        drop(gate.begin(Instant::now()).unwrap());
        // Refus (ticket libéré sans accord) : nouvelles demandes refusées pendant la pause.
        assert_eq!(gate.begin(Instant::now()).unwrap_err(), AppError::URL_BUSY);
        let later = Instant::now() + DECLINE_COOLDOWN + Duration::from_millis(1);
        assert!(gate.begin(later).is_ok());
    }
}
