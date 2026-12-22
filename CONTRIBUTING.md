# Contribuer à Younji

Merci de l'intérêt que vous portez au projet. Ce guide explique comment compiler Younji, vérifier une modification et comment le projet est organisé.

> **Vulnérabilité ?** N'ouvrez pas d'issue publique : suivez la [politique de sécurité](SECURITY.md).

En participant, vous acceptez le [code de conduite](CODE_OF_CONDUCT.md). Les issues passent par les modèles proposés (bug ou demande de fonctionnalité) et chaque PR par la liste de vérifications de son modèle.

## Prérequis
Sous Windows, développez **nativement** (pas dans WSL) : c'est indispensable pour produire les binaires Windows.

- [Git](https://git-scm.com/)
- [Node.js](https://nodejs.org/) 22 ou plus récent
- [Rust](https://rustup.rs/) : la version et les composants `rustfmt` / `clippy` sont fixés par `rust-toolchain.toml` (sous Windows, toolchain `stable-x86_64-pc-windows-msvc`)
- Windows : [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/), charge « Développement Desktop en C++ » ; WebView2 (déjà présent sur Windows 11 et les Windows 10 à jour)
- [cargo-deny](https://github.com/EmbarkStudios/cargo-deny) pour l'audit : `cargo install --locked cargo-deny`
- Liste officielle à jour : [prérequis Tauri](https://v2.tauri.app/start/prerequisites/)

## Lancer l'application
```bash
npm ci --ignore-scripts
npm run tauri dev
```
`--ignore-scripts` : aucun script d'installation npm n'est exécuté, comme en CI. Le premier lancement compile aussi le moteur RDP `younji-rdp` (workspace Rust séparé, ADR-044) : comptez quelques minutes de plus.

## Commandes
| Commande | Rôle |
|---|---|
| `npm run tauri dev` | Lancer l'application en développement |
| `npm run check` | **À lancer avant chaque PR** : lint, types, tests front, fmt, clippy et tests Rust |
| `npm run test` | Tests de l'interface (Vitest) |
| `npm run test:rust` | Tests Rust (`cargo test --workspace`) |
| `npm run test:integration` | Tests contre un vrai serveur SSH (voir [environnement de test](docs/ENVIRONNEMENT_DE_TEST.md)) |
| `npm run audit` | `cargo deny check` + `npm audit` |
| `npm run build:app` | Installeurs locaux, moteur RDP inclus (`npm run tauri build` seul ne l'embarque pas) |

### Fuzzing de l'import et des données serveur SSH
Les parseurs de `~/.ssh/config` et de `known_hosts` (fichiers non fiables) ont deux cibles de fuzzing dans `crates/core-import/fuzz/` (ADR-053). Les données envoyées par un serveur SSH en ont deux autres dans `crates/core-ssh/fuzz/` : `server_prompt` (questions keyboard-interactive) et `remote_names` (chemins et noms SFTP). Le protocole du moteur RDP en a une dans `crates/rdp-protocol/fuzz/` : `messages`. La CI lance chaque cible 60 s à chaque push ; pour une séance plus longue, sous **Linux ou WSL** (libFuzzer n'est pas pris en charge par la toolchain MSVC) :
```bash
rustup toolchain install nightly-2026-12-11 --profile minimal
cargo install --locked cargo-fuzz
cd crates/core-import
cargo +nightly-2026-12-11 fuzz run known_hosts fuzz/corpus/known_hosts fuzz/seeds/known_hosts -- -max_total_time=600
```
Une entrée qui fait échouer une cible est écrite dans `fuzz/artifacts/<cible>/` (en CI : artefact `fuzz-artifacts` du run). Pour la rejouer : `cargo +nightly-2026-12-11 fuzz run <cible> <fichier>`.

## Organisation du code
```
src/            Interface React + TypeScript
src-tauri/      Application Tauri : commandes IPC, capabilities, configuration
crates/         Logique métier, testable sans Tauri (SSH, coffre, terminal, import, RDP)
docs/           Documentation du projet
```
La logique métier vit dans `crates/` ; `src-tauri` ne fait que relier les commandes IPC aux crates. Détails dans [ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Règles à respecter
Les conventions complètes sont dans [AGENTS.md](AGENTS.md). Les essentielles :
- **Sécurité** : aucun secret dans les journaux, les erreurs ou le disque en clair ; les secrets restent dans le cœur Rust ; toute entrée de l'IPC ou du réseau est validée côté Rust. Toute modification touchant aux secrets, au réseau, à l'IPC ou à la config Tauri doit respecter [SECURITE.md](docs/SECURITE.md).
- **Code** : identifiants en anglais, commentaires et documentation en français ; pas de `unwrap()` hors tests ; TypeScript strict sans `any`.
- **Interface** : aucune chaîne en dur, tout passe par i18n avec les clés FR et EN.
- **Commits** : [Conventional Commits](https://www.conventionalcommits.org/fr/), type en anglais, description en français (`feat(ssh): ajoute …`).
- **Dépendances** : justifier chaque ajout (utilité, maintenance, licence compatible GPL-3.0).

## Documentation du projet
| Document | Contenu |
|---|---|
| [Cahier des charges](docs/CAHIER_DES_CHARGES.md) | Exigences, périmètre, contraintes |
| [Feuille de route](docs/ROADMAP.md) | Étapes et critères d'acceptation |
| [Architecture](docs/ARCHITECTURE.md) | Découpage, IPC, stockage |
| [Sécurité](docs/SECURITE.md) | Modèle de menace, cryptographie, durcissement |
| [Décisions](docs/DECISIONS.md) | Journal des choix d'architecture (ADR) |
| [Environnement de test](docs/ENVIRONNEMENT_DE_TEST.md) | Lab Proxmox |
| [Mises à jour](docs/MISES_A_JOUR.md) | Clés de signature et publication d'une version |

## Développement assisté par Claude Code
Le projet est développé avec Claude Code (ADR-013). La configuration est dans le dépôt : `CLAUDE.md`, `AGENTS.md`, les agents `security-reviewer`, `qa-validator` et `docs-keeper`, et les commandes `/etape`, `/retour`, `/release` et `/revue-securite`.

Cycle de travail du porteur :
```
/etape N   →  plan, code, tests, revue de sécurité, documentation, PR
           →  plan de test manuel, testé sur le lab
/retour "1 ok, 2 ko : …"   →  corrections et tests de non-régression
/retour "tout est validé"  →  l'étape passe à ✅, fusion par le porteur
```
Personnalisation locale (non commitée) : copier `CLAUDE.local.example.md` en `CLAUDE.local.md`.

Garde-fous de `.claude/settings.json` : confirmation demandée pour `git push`, fusion, tags, ajout de dépendances, modification de `SECURITE.md`, des capabilities et des workflows CI ; lecture de `~/.ssh/`, des `.env` et des `*.key` interdite, comme `push --force`.
