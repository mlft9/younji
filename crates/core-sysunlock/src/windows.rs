//! Windows : clé Windows Hello (`KeyCredentialManager`) et DPAPI (ADR-042).
//!
//! - La clé est créée par Windows Hello (RSA 2048, dans le TPM quand il existe, **non
//!   exportable**) et ne signe qu'après un geste de l'utilisateur (PIN, empreinte, visage).
//!   Sa signature PKCS#1 v1.5 d'un défi est déterministe : elle sert de matériau à la clé
//!   système (HKDF, `core_vault::sysunlock`). Ce n'est donc pas un simple consentement
//!   (`UserConsentVerifier`), qu'un programme pourrait contourner en lisant directement une
//!   DEK protégée par DPAPI seul.
//! - Le fichier `.sys` est en plus protégé par DPAPI (portée de l'utilisateur) : copié sur une
//!   autre machine ou lu depuis un autre compte, il est illisible.
//!
//! Seul autre module de Younji (avec `core-rdp::wincred`) autorisé à utiliser `unsafe` :
//! `CryptProtectData`, `CryptUnprotectData`, `LocalFree`, `FindWindowW`, `SetForegroundWindow`.
#![allow(unsafe_code)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use core_vault::sysunlock::SystemMethod;
use windows::Security::Credentials::{
    KeyCredential, KeyCredentialCreationOption, KeyCredentialManager, KeyCredentialStatus,
};
use windows::Security::Cryptography::CryptographicBuffer;
use windows::core::{Array, HSTRING};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow};
use zeroize::{Zeroize, Zeroizing};

use crate::{Material, Protector, SysUnlockError};

/// Nom de la clé Windows Hello de Younji (non secret).
const CREDENTIAL_NAME: &str = "Younji - deverrouillage du coffre";
/// Entropie supplémentaire de DPAPI : sépare ce fichier de toute autre donnée DPAPI.
const DPAPI_ENTROPY: &[u8] = b"younji/sysunlock/v1/dpapi";
/// Classe de la fenêtre de saisie Windows Hello, ramenée au premier plan (sinon elle s'ouvre
/// souvent derrière l'application, faute d'API qui accepte la fenêtre parente).
const PROMPT_CLASS: &str = "Credential Dialog Xaml Host";

/// Protecteur Windows Hello + DPAPI.
pub struct WindowsHello;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn winrt_error(error: &windows::core::Error) -> SysUnlockError {
    tracing::warn!(code = error.code().0, "erreur WinRT de Windows Hello");
    SysUnlockError::Failed
}

fn status_error(status: KeyCredentialStatus) -> SysUnlockError {
    match status {
        KeyCredentialStatus::UserCanceled | KeyCredentialStatus::UserPrefersPassword => {
            SysUnlockError::Cancelled
        }
        KeyCredentialStatus::NotFound => SysUnlockError::NotEnabled,
        _ => {
            tracing::warn!(status = status.0, "Windows Hello a refusé l'opération");
            SysUnlockError::Failed
        }
    }
}

/// Ramène la fenêtre Windows Hello au premier plan pendant qu'une opération attend.
struct PromptFocus {
    stop: Arc<AtomicBool>,
}

impl PromptFocus {
    fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        std::thread::spawn(move || {
            let class = wide(PROMPT_CLASS);
            // 10 s au plus : au-delà, la fenêtre a été trouvée ou l'utilisateur l'a déjà vue.
            for _ in 0..100 {
                if flag.load(Ordering::Relaxed) {
                    return;
                }
                // SAFETY: `class` est une chaîne UTF-16 terminée par zéro qui vit pendant
                // l'appel ; le nom de fenêtre nul est accepté. La poignée renvoyée n'est utilisée
                // que pour `SetForegroundWindow`, qui tolère une fenêtre déjà fermée.
                let found = unsafe {
                    let hwnd = FindWindowW(class.as_ptr(), std::ptr::null());
                    !hwnd.is_null() && SetForegroundWindow(hwnd) != 0
                };
                if found {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        Self { stop }
    }
}

impl Drop for PromptFocus {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn ensure_supported() -> Result<(), SysUnlockError> {
    let supported = KeyCredentialManager::IsSupportedAsync()
        .and_then(|op| op.join())
        .map_err(|e| winrt_error(&e))?;
    if supported {
        Ok(())
    } else {
        Err(SysUnlockError::Unavailable)
    }
}

fn sign(credential: &KeyCredential, challenge: &[u8; 32]) -> Result<Material, SysUnlockError> {
    let buffer =
        CryptographicBuffer::CreateFromByteArray(challenge).map_err(|e| winrt_error(&e))?;
    let result = {
        let _focus = PromptFocus::start();
        credential
            .RequestSignAsync(&buffer)
            .and_then(|op| op.join())
            .map_err(|e| winrt_error(&e))?
    };
    let status = result.Status().map_err(|e| winrt_error(&e))?;
    if status != KeyCredentialStatus::Success {
        return Err(status_error(status));
    }
    let signature = result.Result().map_err(|e| winrt_error(&e))?;
    let mut array = Array::<u8>::new();
    CryptographicBuffer::CopyToByteArray(&signature, &mut array).map_err(|e| winrt_error(&e))?;
    let material = Zeroizing::new(array.to_vec());
    // Le tableau WinRT est effacé avant sa libération ; le tampon `IBuffer` de Windows ne peut
    // pas l'être (limite documentée).
    array.zeroize();
    Ok(material)
}

impl Protector for WindowsHello {
    fn method(&self) -> SystemMethod {
        SystemMethod::WindowsHello
    }

    fn enroll(&self, challenge: &[u8; 32]) -> Result<Material, SysUnlockError> {
        ensure_supported()?;
        let result = {
            let _focus = PromptFocus::start();
            KeyCredentialManager::RequestCreateAsync(
                &HSTRING::from(CREDENTIAL_NAME),
                KeyCredentialCreationOption::ReplaceExisting,
            )
            .and_then(|op| op.join())
            .map_err(|e| winrt_error(&e))?
        };
        let status = result.Status().map_err(|e| winrt_error(&e))?;
        if status != KeyCredentialStatus::Success {
            return Err(status_error(status));
        }
        let credential = result.Credential().map_err(|e| winrt_error(&e))?;
        let first = sign(&credential, challenge)?;
        // La clé système suppose une signature déterministe (PKCS#1 v1.5) : on le vérifie dès
        // l'activation, plutôt que de découvrir au déverrouillage qu'elle ne sert à rien.
        let second = sign(&credential, challenge)?;
        if *first != *second {
            tracing::warn!("signature Windows Hello non déterministe : option refusée");
            let _ = self.remove();
            return Err(SysUnlockError::Unavailable);
        }
        Ok(first)
    }

    fn respond(&self, challenge: &[u8; 32]) -> Result<Material, SysUnlockError> {
        ensure_supported()?;
        let result = KeyCredentialManager::OpenAsync(&HSTRING::from(CREDENTIAL_NAME))
            .and_then(|op| op.join())
            .map_err(|e| winrt_error(&e))?;
        let status = result.Status().map_err(|e| winrt_error(&e))?;
        if status != KeyCredentialStatus::Success {
            return Err(status_error(status));
        }
        let credential = result.Credential().map_err(|e| winrt_error(&e))?;
        sign(&credential, challenge)
    }

    fn remove(&self) -> Result<(), SysUnlockError> {
        match KeyCredentialManager::DeleteAsync(&HSTRING::from(CREDENTIAL_NAME))
            .and_then(|op| op.join())
        {
            Ok(()) => Ok(()),
            // Clé absente (jamais créée, ou déjà supprimée) : rien à faire. Windows renvoie
            // alors une erreur dont le code n'est pas documenté de façon stable ; on la
            // journalise sans la remonter, la DEK n'étant plus utilisable sans le fichier.
            Err(error) => {
                tracing::info!(code = error.code().0, "clé Windows Hello non supprimée");
                Ok(())
            }
        }
    }

    fn seal_file(&self, bytes: &[u8]) -> Result<Vec<u8>, SysUnlockError> {
        dpapi(bytes, true)
    }

    fn open_file(&self, bytes: &[u8]) -> Result<Vec<u8>, SysUnlockError> {
        dpapi(bytes, false)
    }
}

/// Chiffre (`protect`) ou déchiffre un tampon avec DPAPI, portée de l'utilisateur, sans
/// interface (`CRYPTPROTECT_UI_FORBIDDEN`).
fn dpapi(bytes: &[u8], protect: bool) -> Result<Vec<u8>, SysUnlockError> {
    let len = u32::try_from(bytes.len()).map_err(|_| SysUnlockError::Io)?;
    let input = CRYPT_INTEGER_BLOB {
        cbData: len,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let entropy = CRYPT_INTEGER_BLOB {
        cbData: DPAPI_ENTROPY.len() as u32,
        pbData: DPAPI_ENTROPY.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    // SAFETY: `input` et `entropy` désignent des tampons valides de la longueur indiquée, qui
    // vivent pendant l'appel et ne sont que lus par DPAPI (le `cast_mut` ne sert qu'à la
    // signature C) ; description, réservé et invite sont nuls, ce qui est permis ; `output` est
    // un pointeur de sortie valide. En cas de succès, `output.pbData` désigne `output.cbData`
    // octets alloués par `LocalAlloc`, copiés puis effacés et libérés une seule fois.
    unsafe {
        let ok = if protect {
            CryptProtectData(
                &input,
                std::ptr::null(),
                &entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                &entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 || output.pbData.is_null() {
            tracing::warn!(protect, "échec de DPAPI");
            // Un fichier que DPAPI ne sait pas ouvrir (autre compte, autre machine, fichier
            // altéré) est traité comme invalide : l'activation sera supprimée.
            return Err(if protect {
                SysUnlockError::Failed
            } else {
                SysUnlockError::Vault(core_vault::VaultError::InvalidFile)
            });
        }
        let out = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let copy = out.to_vec();
        out.zeroize();
        LocalFree(output.pbData.cast());
        Ok(copy)
    }
}
