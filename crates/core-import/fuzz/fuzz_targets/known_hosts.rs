//! Fuzzing de la fusion d'un `known_hosts` importé avec les clés d'hôte du coffre (IMP-02).
//!
//! Propriété de sécurité vérifiée (TOFU strict, ADR-023) : quel que soit le fichier importé,
//! la fusion ne modifie ni ne retire aucune ligne existante, et **n'ajoute jamais une autre clé
//! à un hôte déjà connu** (seules les lignes `@revoked` peuvent nommer un hôte connu, car elles
//! ne font que restreindre). Aucune ligne `@cert-authority`, hachée, à joker ou contenant des
//! caractères de contrôle n'est ajoutée, et la taille maximale est respectée.
#![no_main]

use std::collections::HashSet;

use core_import::merge_known_hosts;
use libfuzzer_sys::fuzz_target;

/// Découpe une ligne comme `known_hosts::parse` : (marqueur, noms, algorithme, clé).
fn fields(line: &str) -> Option<(Option<&str>, &str, &str, &str)> {
    let mut it = line.split_whitespace();
    let first = it.next()?;
    let (marker, hosts) = if first.starts_with('@') {
        (Some(first), it.next()?)
    } else {
        (None, first)
    };
    Some((marker, hosts, it.next()?, it.next()?))
}

/// Vérificateur de clé de test : algorithmes connus, base64 non vide. Le vrai vérificateur
/// (décodage de la clé) est plus strict ; la propriété TOFU ne doit pas en dépendre.
fn valid_key(algorithm: &str, key: &str) -> bool {
    matches!(
        algorithm,
        "ssh-ed25519" | "ecdsa-sha2-nistp256" | "ssh-rsa" | "rsa-sha2-512"
    ) && !key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=')
}

fuzz_target!(|data: &[u8]| {
    let Some((&selector, rest)) = data.split_first() else {
        return;
    };
    let Ok(text) = std::str::from_utf8(rest) else {
        return;
    };
    // Contenu actuel du coffre, puis fichier importé, séparés par un octet nul.
    let (current, imported) = text.split_once('\0').unwrap_or(("", text));
    // Taille maximale : petite (pour atteindre la limite) ou confortable.
    let max_len = if selector & 1 == 0 {
        usize::from(selector) * 16
    } else {
        1 << 20
    };

    let merge = merge_known_hosts(current, imported, &valid_key, max_len);

    // 1. L'existant est conservé à l'identique, en tête.
    assert!(
        merge.content.starts_with(current),
        "contenu existant modifié"
    );
    let mut prefix_len = current.len();
    if !current.is_empty() && !current.ends_with('\n') {
        assert_eq!(merge.content.as_bytes()[prefix_len], b'\n');
        prefix_len += 1;
    }

    // Noms en clair déjà connus (lignes sans marqueur), comme le fait la fusion.
    let known: HashSet<String> = current
        .lines()
        .filter_map(|l| fields(l.trim()))
        .filter(|(marker, ..)| marker.is_none())
        .flat_map(|(_, hosts, ..)| {
            hosts
                .split(',')
                .filter(|h| !h.starts_with('|'))
                .map(str::to_ascii_lowercase)
                .collect::<Vec<_>>()
        })
        .collect();

    // 2. Chaque ligne ajoutée respecte les règles de sécurité.
    let added = &merge.content[prefix_len..];
    let mut count = 0;
    for line in added.lines() {
        count += 1;
        let (marker, hosts, algorithm, key) =
            fields(line).unwrap_or_else(|| panic!("ligne ajoutée illisible : {line:?}"));
        assert!(valid_key(algorithm, key), "clé non vérifiée ajoutée");
        assert!(
            marker.is_none() || marker == Some("@revoked"),
            "marqueur interdit ajouté : {marker:?}"
        );
        assert!(
            !hosts.chars().any(char::is_control),
            "caractère de contrôle"
        );
        assert!(!hosts.contains(['*', '?', '!']), "motif ajouté");
        assert!(
            !hosts.split(',').any(|h| h.starts_with('|')),
            "nom haché ajouté"
        );
        if marker.is_none() {
            for name in hosts.split(',') {
                assert!(
                    !known.contains(&name.to_ascii_lowercase()),
                    "TOFU violé : nouvelle clé pour l'hôte connu {name:?}"
                );
            }
        }
    }
    assert_eq!(count, merge.added_count, "compte des ajouts incohérent");

    // 3. Taille bornée (l'existant seul peut déjà la dépasser : il n'est jamais tronqué).
    if merge.added_count > 0 {
        assert!(merge.content.len() <= max_len, "taille maximale dépassée");
    }
});
