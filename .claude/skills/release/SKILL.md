---
name: release
description: Prépare une version de Younji (numéro de version synchronisé, CHANGELOG, tag) pour déclencher la compilation des installeurs en CI.
argument-hint: [version, ex. 0.2.0]
disable-model-invocation: true
---

# Préparer la version $0

1. Vérifie qu'on est sur `main`, à jour, avec un arbre de travail propre, et que `npm run check` passe.
2. Vérifie que `$0` respecte SemVer et qu'elle est supérieure à la version actuelle. Tant qu'on n'a pas publié de 1.0, on reste en `0.x`.
3. Mets le même numéro de version dans :
   - `package.json` (et `package-lock.json` via `npm version $0 --no-git-tag-version`)
   - `src-tauri/Cargo.toml`
   - `src-tauri/tauri.conf.json`
   - les `Cargo.toml` des crates internes, si elles sont versionnées
   - les lockfiles des workspaces séparés qui dépendent des crates internes : `crates/rdp-engine/Cargo.lock` (rdp-protocol) et `crates/core-import/fuzz/Cargo.lock` (core-import). Les régénérer avec `cargo metadata --manifest-path <dossier>/Cargo.toml --format-version 1 > /dev/null`, puis vérifier avec `--locked`, sinon la CI échoue.
4. Dans `CHANGELOG.md`, renomme `[Non publié]` en `[$0] - <date du jour AAAA-MM-JJ>` et ajoute une nouvelle section `[Non publié]` vide au-dessus.
5. Commite : `chore(release): version $0`.
6. Montre le résumé : versions modifiées, extrait du CHANGELOG.
7. `main` est protégée (PR obligatoire) et la création des tags `v*` est réservée aux administrateurs : pousse ce commit sur une branche et ouvre une PR. Ne crée **pas** le tag toi-même.
8. Rappelle au porteur la suite (`docs/MISES_A_JOUR.md` §4 bis) : après la fusion, il crée et pousse `v$0` ; le tag déclenche `release.yml` (ADR-048), qui attend son approbation avant de signer, puis crée une release **en brouillon** qu'il relit et publie.

Ne touche jamais aux clés de signature : elles vivent uniquement dans les secrets GitHub.
