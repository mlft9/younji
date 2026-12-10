# Plan — Étape 13 (premier lot) : workflow de publication signée

Exigence : APP-07 (mises à jour signées). Mécanisme côté application livré à l'étape 12 (ADR-045),
clé publique et secrets en place (ADR-047). Plan validé par le porteur le 10/12/2026.

## Sous-tâches
1. `.github/workflows/release.yml`, sur tag `v*` uniquement :
   - `verify` (sans secret) : tag = version du projet, clé publique présente, section du CHANGELOG ;
   - `build` (matrice Windows / Linux, sans secret ni cache) : mêmes installeurs que `build.yml` ;
   - `sign` (environnement `release`, approbation du porteur) : `tauri signer sign --app-version`
     sur chaque installeur, la clé n'étant visible que de cette étape ;
   - `publish` (sans la clé) : vérification des signatures, `latest.json`, `SHA256SUMS.txt`,
     attestation de provenance SLSA, release en brouillon via `gh`.
2. `scripts/release.ts` (sans dépendance, exécuté par Node) et ses tests Vitest.
3. `build.yml` : retrait du déclencheur sur tag (manuel uniquement).
4. Garde-fou `tests/security/release-workflow.test.ts`.
5. Documentation : ADR-048, `MISES_A_JOUR.md`, `SECURITE.md` §7, `ARCHITECTURE.md`, `CHANGELOG.md`,
   `ROADMAP.md`, skill `/release`, règles CI.

## Écart par rapport au plan présenté
Le plan prévoyait `tauri build --no-bundle` sans la clé, puis `tauri bundle` avec la clé. Pendant la
réalisation, il est apparu que `tauri bundle` télécharge et exécute des outils de packaging
(linuxdeploy, NSIS, WiX), qui auraient vu la clé. La signature est donc faite dans un **job séparé**
avec `tauri signer sign`, seule commande exécutée avec la clé (ADR-048). Ce choix est plus sûr et
regroupe aussi l'approbation en une seule fois au lieu d'une par plateforme.

## Dépendances
Aucune nouvelle dépendance npm ou Rust. Actions officielles ajoutées, épinglées par SHA :
`actions/download-artifact` v8.0.2, `actions/attest` v4.2.2.

## Risques
- Le workflow ne peut être exécuté qu'avec un vrai tag : premier essai par une pré-version.
- Paquet `.deb` : mis à jour par le plugin via sa propre clé `linux-x86_64-deb`.

## Tests
- `tests/release/release.test.ts` : vecteurs officiels de tauri-plugin-updater, clés générées à
  l'exécution, cas de refus (autre clé, identifiant usurpé, fichier ou version modifiés, noms de
  fichiers dangereux).
- `tests/security/release-workflow.test.ts` : structure et verrous du workflow.

## Hors de ce lot (reste de l'étape 13)
Version portable (APP-06), README illustré, `ARCHITECTURE.md` final, SignPath, vérification INPI/EUIPO.
