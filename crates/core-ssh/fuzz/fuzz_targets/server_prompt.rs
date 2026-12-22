//! Fuzzing des questions keyboard-interactive d'un serveur (AUTH-03).
//!
//! Propriétés de sécurité vérifiées, quel que soit le texte du serveur : aucune panique ;
//! jamais plus de `MAX_PROMPTS` questions ; chaque texte borné et sans caractère de contrôle,
//! invisible ou bidirectionnel (pas d'échappement vers le terminal, pas d'imitation de
//! l'interface) ; le mot de passe enregistré n'est proposé que pour une question unique, sans
//! écho, qui demande exactement « Password » ou « Mot de passe ».
#![no_main]

use core_ssh::AuthPrompt;
use core_ssh::prompt::{
    MAX_PROMPT_INSTRUCTIONS_LEN, MAX_PROMPT_NAME_LEN, MAX_PROMPT_TEXT_LEN, MAX_PROMPTS,
};
use libfuzzer_sys::fuzz_target;

/// Même liste que `prompt::is_invisible` (non publique), figée ici : elle détecte une
/// régression de la liste du code, pas un caractère oublié des deux côtés.
fn invisible(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{061C}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{2028}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}'
            | '\u{E0000}'..='\u{E007F}'
    )
}

fn check(text: &str, max: usize, multiline: bool) {
    assert!(text.len() <= max, "texte trop long : {}", text.len());
    for c in text.chars() {
        assert!(
            !(c.is_control() && !(multiline && c == '\n')) && !invisible(c),
            "caractère non nettoyé : {c:?}"
        );
    }
}

fuzz_target!(|data: &[u8]| {
    // Champs séparés par un octet nul : nom, consignes, puis questions. Le premier octet de
    // chaque question décide de l'écho.
    let text = String::from_utf8_lossy(data);
    let mut parts = text.split('\0');
    let name = parts.next().unwrap_or_default();
    let instructions = parts.next().unwrap_or_default();
    let prompts: Vec<(String, bool)> = parts
        .map(|p| {
            let echo = p.as_bytes().first().is_some_and(|b| b & 1 == 1);
            (p.to_owned(), echo)
        })
        .collect();
    let count = prompts.len();

    let Ok(prompt) = AuthPrompt::from_server(name, instructions, prompts.clone()) else {
        assert!(count > MAX_PROMPTS, "demande raisonnable refusée");
        return;
    };
    assert_eq!(prompt.fields.len(), count, "question perdue");
    assert!(count <= MAX_PROMPTS);
    check(&prompt.name, MAX_PROMPT_NAME_LEN, false);
    check(&prompt.instructions, MAX_PROMPT_INSTRUCTIONS_LEN, true);
    for (field, (_, echo)) in prompt.fields.iter().zip(&prompts) {
        check(&field.text, MAX_PROMPT_TEXT_LEN, false);
        assert_eq!(field.echo, *echo, "écho modifié");
    }

    if prompt.is_single_password_question() {
        assert_eq!(count, 1);
        assert!(!prompt.fields[0].echo, "mot de passe proposé avec écho");
        let normalized = prompt.fields[0]
            .text
            .trim_end_matches(|c: char| c == ':' || c.is_whitespace())
            .trim_start()
            .to_lowercase();
        assert!(
            normalized == "password" || normalized == "mot de passe",
            "mot de passe proposé pour la question {:?}",
            prompt.fields[0].text
        );
    }
});
