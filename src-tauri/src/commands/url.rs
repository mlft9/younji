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
//! 3. le bouton par défaut (focus, Entrée, Espace) est « Ne pas ouvrir » : une frappe tapée
//!    dans le terminal au moment où un script fait surgir la fenêtre refuse ;
//! 4. un « Ouvrir » donné moins de 2 s après la demande d'affichage vaut refus (réflexe) ;
//! 5. une seule confirmation à la fois, et une pause croissante après chaque refus consécutif
//!    (3 s, 10 s, 30 s, puis 60 s), pour qu'un script ne puisse pas harceler l'utilisateur
//!    jusqu'à obtenir un clic par lassitude.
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
/// Délai minimal entre la demande d'affichage et un « Ouvrir » pris en compte. Mesuré avant
/// l'affichage réel (rfd ne signale pas l'apparition de la fenêtre) : d'où une marge large.
const MIN_READ_TIME: Duration = Duration::from_secs(2);
/// Pauses imposées après 1, 2, 3 puis 4 refus consécutifs ou plus.
const DECLINE_COOLDOWNS: [Duration; 4] = [
    Duration::from_secs(3),
    Duration::from_secs(10),
    Duration::from_secs(30),
    Duration::from_secs(60),
];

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
    /// Bouton par défaut (premier bouton, focus initial) : refuse.
    pub decline: &'static str,
    /// Seul bouton qui vaut accord.
    pub open: &'static str,
    /// Réponse rapportée pour Échap ou la fermeture de la fenêtre : refuse.
    pub close: &'static str,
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
            decline: "Ne pas ouvrir",
            open: "Ouvrir dans le navigateur",
            close: "Fermer",
        },
        DialogLanguage::En => ConfirmText {
            title: "Open an external link?",
            message: format!(
                "Younji is about to open this address in your browser. The text shown in the \
                 terminal may differ from the real address: check the site before you \
                 continue.\n\nSite: {}\n\nFull address:\n{}",
                url.host, url.normalized
            ),
            decline: "Don't open",
            open: "Open in browser",
            close: "Close",
        },
    }
}

/// Boutons de la confirmation. `YesNoCancelCustom` plutôt que `OkCancelCustom` : le premier
/// bouton est le bouton par défaut sous Windows (TaskDialog, sans réglage possible), il doit
/// donc refuser ; et Échap y est rapporté comme le troisième (`Cancel`), qui refuse aussi. Avec
/// deux boutons inversés, Échap aurait été rapporté comme « Ouvrir ».
pub fn confirm_buttons(text: &ConfirmText) -> MessageDialogButtons {
    MessageDialogButtons::YesNoCancelCustom(
        text.decline.to_owned(),
        text.open.to_owned(),
        text.close.to_owned(),
    )
}

/// Vrai seulement si la réponse est le bouton « Ouvrir ». Tout autre résultat refuse.
pub fn is_open_answer(text: &ConfirmText, result: &MessageDialogResult) -> bool {
    matches!(result, MessageDialogResult::Custom(label) if label == text.open)
}

/// Décide de la suite. Seul un « Ouvrir » explicite, donné après le délai de lecture, ouvre ;
/// un « Ouvrir » trop rapide (réflexe, frappe en cours) vaut refus.
pub fn verdict(open_pressed: bool, shown_for: Duration) -> bool {
    open_pressed && shown_for >= MIN_READ_TIME
}

/// Pause imposée après `declines` refus consécutifs (au moins un).
fn cooldown_after(declines: u32) -> Duration {
    let index = usize::try_from(declines.saturating_sub(1)).unwrap_or(usize::MAX);
    DECLINE_COOLDOWNS
        .get(index)
        .or(DECLINE_COOLDOWNS.last())
        .copied()
        .unwrap_or(Duration::from_secs(60))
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
    /// Refus consécutifs, remis à zéro par un accord.
    declines: u32,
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
        self.begin_or(now, AppError::URL_BUSY)
    }

    /// Comme [`LinkGate::begin`], avec le code d'erreur `busy` propre à la confirmation.
    pub fn begin_or(&self, now: Instant, busy: AppError) -> Result<GateTicket<'_>, AppError> {
        let mut state = self.inner.lock().map_err(|_| AppError::INTERNAL)?;
        if state.pending || state.blocked_until.is_some_and(|until| now < until) {
            return Err(busy);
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
                state.declines = state.declines.saturating_add(1);
                state.blocked_until = Some(Instant::now() + cooldown_after(state.declines));
            } else {
                state.declines = 0;
            }
        }
    }
}

/// Affiche la confirmation native et attend la réponse. Vrai seulement pour le bouton d'accord.
pub(crate) async fn ask(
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
        .buttons(confirm_buttons(text))
        .show_with_result(move |result| {
            let _ = sender.send(result);
        });
    let result = receiver.await.map_err(|_| AppError::DIALOG_FAILED)?;
    Ok(is_open_answer(text, &result))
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

    let shown_at = Instant::now();
    let open_pressed = ask(&app, &window, &text).await?;
    if !verdict(open_pressed, shown_at.elapsed()) {
        if open_pressed {
            tracing::info!("ouverture de lien confirmée trop vite : refusée");
        }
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
            assert_ne!(text.open, text.decline);
            assert_ne!(text.open, text.close);
            assert_ne!(text.decline, text.close);
        }
    }

    #[test]
    fn default_button_and_escape_never_open() {
        let url = validate_external_url("https://example.com/").unwrap();
        for language in [DialogLanguage::Fr, DialogLanguage::En] {
            let text = confirm_text(language, &url);
            // Le premier bouton (défaut sous Windows : Entrée, Espace) refuse ; « Ouvrir » n'est
            // jamais en première ni en troisième position (Échap y est rapporté).
            match confirm_buttons(&text) {
                MessageDialogButtons::YesNoCancelCustom(first, second, third) => {
                    assert_eq!(first, text.decline);
                    assert_eq!(second, text.open);
                    assert_eq!(third, text.close);
                }
                other => panic!("boutons inattendus : {other:?}"),
            }
            assert!(is_open_answer(
                &text,
                &MessageDialogResult::Custom(text.open.into())
            ));
            for refused in [
                MessageDialogResult::Custom(text.decline.into()),
                MessageDialogResult::Custom(text.close.into()),
                MessageDialogResult::Ok,
                MessageDialogResult::Yes,
                MessageDialogResult::No,
                MessageDialogResult::Cancel,
            ] {
                assert!(!is_open_answer(&text, &refused), "{refused:?}");
            }
        }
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
        assert!(verdict(true, MIN_READ_TIME));
        assert!(verdict(true, Duration::from_secs(10)));
        // Clic réflexe juste après l'apparition : refusé.
        assert!(!verdict(true, Duration::from_millis(1500)));
        assert!(!verdict(false, Duration::from_secs(10)));
        assert!(!verdict(false, Duration::ZERO));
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
        let later = Instant::now() + DECLINE_COOLDOWNS[0] + Duration::from_millis(1);
        assert!(gate.begin(later).is_ok());
    }

    #[test]
    fn pause_grows_with_consecutive_declines_and_resets_on_accept() {
        assert_eq!(cooldown_after(1), Duration::from_secs(3));
        assert_eq!(cooldown_after(2), Duration::from_secs(10));
        assert_eq!(cooldown_after(3), Duration::from_secs(30));
        assert_eq!(cooldown_after(4), Duration::from_secs(60));
        assert_eq!(cooldown_after(u32::MAX), Duration::from_secs(60));

        let gate = LinkGate::default();
        let far = || Instant::now() + Duration::from_secs(3600);
        drop(gate.begin(Instant::now()).unwrap());
        drop(gate.begin(far()).unwrap());
        // Deux refus : la pause dépasse 3 s.
        let soon = Instant::now() + Duration::from_secs(4);
        assert_eq!(gate.begin(soon).unwrap_err(), AppError::URL_BUSY);
        let mut accepted = gate.begin(far()).unwrap();
        accepted.accepted();
        drop(accepted);
        assert_eq!(gate.inner.lock().unwrap().declines, 0);
    }
}
