<div align="center">

# Younji

**Client SSH, SFTP et RDP de bureau pour Windows et Linux, conçu avec la sécurité comme priorité.**

[![CI](https://github.com/mlft9/younji/actions/workflows/ci.yml/badge.svg)](https://github.com/mlft9/younji/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/mlft9/younji?include_prereleases&label=version)](https://github.com/mlft9/younji/releases)
[![Licence GPL-3.0](https://img.shields.io/badge/licence-GPL--3.0-blue)](LICENSE)

[Site](https://younji.fr/) · [Télécharger](https://github.com/mlft9/younji/releases) · [Fonctionnalités](#fonctionnalités) · [Sécurité](#sécurité) · [Contribuer](CONTRIBUTING.md)

[English](README.md) · **Français**

</div>

![Younji : terminal SSH en écran partagé, deux sessions sur le même serveur](docs/images/terminal.png)

<!-- Capture RDP à ajouter depuis le lab Windows : docs/images/rdp.png -->

Younji réunit dans une seule application tout ce qu'il faut pour administrer des serveurs : terminal SSH en onglets, transfert de fichiers SFTP, bureau à distance RDP et terminal local. L'esprit est celui de MobaXterm ou Termius, avec une différence de taille : **vos mots de passe et vos clés ne quittent jamais un coffre chiffré**, et chaque connexion est vérifiée contre l'homme du milieu.

> **Statut : pré-version.** Younji est un projet personnel en développement actif. Les fonctionnalités ci-dessous sont utilisables, mais attendez-vous à des changements avant la version 1.0. Avancement détaillé dans la [feuille de route](docs/ROADMAP.md).

## Fonctionnalités

### Connexions
- **SSH** par mot de passe, par clé (Ed25519, ECDSA, RSA) ou avec double authentification (code TOTP)
- **Clés matérielles FIDO2** (YubiKey…) via l'agent OpenSSH
- **SFTP** : panneau qui suit le dossier du terminal, ou vue double panneau local / distant
- **Bureau à distance RDP** directement dans un onglet (IronRDP), ou dans le client RDP du système
- **Terminal local** : PowerShell, CMD, WSL, bash, zsh…

### Productivité
- Onglets, **écran partagé** et **diffusion de la saisie** vers plusieurs serveurs à la fois
- **Carnet d'hôtes** avec groupes, étiquettes et recherche instantanée ; double-clic pour se connecter
- **Identités** réutilisables entre plusieurs hôtes
- **Snippets** de commandes avec variables
- **Générateur de clés SSH**, export et déploiement de la clé publique sur un serveur
- **Import** de `~/.ssh/config` et `known_hosts`
- Interface en **français et en anglais**, thème clair ou sombre

### Protection
- **Coffre chiffré** pour tous les secrets, verrouillage manuel ou automatique après inactivité
- Déverrouillage par **Windows Hello** ou le trousseau Linux (en option)
- **Sauvegarde chiffrée** du coffre, à restaurer sur un autre poste
- **Mises à jour signées**, vérifiées avant installation

## Aperçu

| Carnet d'hôtes | Transfert SFTP en double panneau |
|---|---|
| ![Carnet d'hôtes importé depuis ~/.ssh/config](docs/images/hotes.png) | ![Explorateur SFTP : dossier local à gauche, serveur à droite](docs/images/sftp.png) |
| **Clés et clés d'hôte du coffre** | **Première connexion à un serveur** |
| ![Clés SSH générées dans le coffre et clés d'hôte connues](docs/images/cles.png) | ![Empreinte de la clé d'hôte à vérifier avant d'accepter](docs/images/tofu.png) |

## Installation

Téléchargez la dernière version sur la page [Releases](https://github.com/mlft9/younji/releases).

| Système | Fichier | Remarque |
|---|---|---|
| Windows 10 / 11 | `Younji_<version>_x64_en-US.msi` | Installeur recommandé, aussi adapté à un déploiement géré (GPO, Intune…) |
| Windows 10 / 11 | `Younji_<version>_x64-setup.exe` | Peut être bloqué par Microsoft Defender (faux positif très probable, signalé à Microsoft) : préférez le `.msi` |
| Debian, Ubuntu | `Younji_<version>_amd64.deb` | `sudo apt install ./Younji_<version>_amd64.deb` (installe aussi FreeRDP 3 s'il est disponible) |
| Autres Linux | `Younji_<version>_amd64.AppImage` | `chmod +x` puis lancer le fichier. Pour ouvrir un hôte RDP dans le client du système, installer FreeRDP 3 (`freerdp` sous Fedora et Arch) |

> **Windows SmartScreen** : les installeurs ne portent pas de signature de code Microsoft (voir ci-dessous). Windows peut afficher « Windows a protégé votre ordinateur » : cliquez sur *Informations complémentaires*, puis *Exécuter quand même*, après avoir vérifié le fichier comme ci-dessous.

### Signature de code Windows
**Les installeurs Windows ne sont pas signés.** Pour vérifier qu'un fichier vient bien de ce projet, utilisez `SHA256SUMS.txt` et l'attestation de provenance décrites ci-dessous.

Une première demande au programme de signature de code gratuite pour l'open source de [SignPath Foundation](https://signpath.org/) a été refusée, le projet étant encore trop jeune et pas assez visible. Une nouvelle demande est prévue quand le projet sera plus connu ; les installeurs seraient alors signés à partir du code public de ce dépôt, par la CI GitHub.

Les règles de signature (ce qui est signé, rôles, confidentialité) sont décrites dans la [politique de signature de code](docs/CODE_SIGNING_POLICY.md) (*[Code signing policy](docs/CODE_SIGNING_POLICY.md)*).

### Vérifier ce que vous téléchargez
Chaque release publie les empreintes `SHA256SUMS.txt` et une **attestation de provenance** qui prouve que les fichiers ont été compilés par la CI GitHub du dépôt, à partir du code public.

```bash
# Linux : empreinte
sha256sum --check --ignore-missing SHA256SUMS.txt
# Windows (PowerShell) : comparez avec la ligne correspondante de SHA256SUMS.txt
Get-FileHash .\Younji_<version>_x64_en-US.msi -Algorithm SHA256

# Provenance (avec GitHub CLI)
gh attestation verify Younji_<version>_x64_en-US.msi --repo mlft9/younji
```

### Mises à jour
Dans **Paramètres › Mises à jour**, Younji vérifie à la demande s'il existe une nouvelle version. Chaque mise à jour est **signée** et sa signature est vérifiée avant installation : une mise à jour modifiée ou signée par une autre clé est refusée. Aucune vérification n'a lieu en arrière-plan, et Younji n'envoie aucune télémétrie.

## Sécurité

Younji manipule des accès à des serveurs : la sécurité fait partie de la conception, pas de la finition.

- **Coffre chiffré** : mot de passe maître dérivé par **Argon2id** (64 Mio, 3 passes), données chiffrées en **XChaCha20-Poly1305**. Sans le mot de passe maître, le fichier est illisible ; s'il est oublié, il n'existe aucune porte dérobée pour le récupérer.
- **Secrets cloisonnés** : un mot de passe ou une clé est saisi une seule fois puis reste dans le cœur Rust de l'application. L'interface ne les revoit jamais, ils n'apparaissent ni dans les journaux, ni dans les messages d'erreur, ni dans la liste des processus, et sont effacés de la mémoire du cœur au verrouillage. Quelques copies faites par des bibliothèques ou par l'interface ne peuvent pas être effacées : ces limites sont listées dans [SECURITE.md](docs/SECURITE.md) §6.
- **Pas d'homme du milieu** : la clé de chaque serveur SSH et le certificat de chaque serveur RDP sont mémorisés à la première connexion. S'ils changent ensuite, la connexion est **refusée**, sans option pour « ignorer ». C'est le cas en SSH, en RDP dans un onglet (IronRDP) et avec FreeRDP sous Linux ; avec le client système de Windows (mstsc), la vérification du certificat est laissée à mstsc, qui affiche seulement un avertissement que l'utilisateur peut accepter.
- **Serveur malveillant** : noms de fichiers SFTP validés, séquences d'échappement dangereuses filtrées, questions d'authentification du serveur clairement signalées comme telles.
- **Application durcie** : politique de sécurité du contenu stricte, permissions minimales, aucun contenu distant chargé, prototype JavaScript gelé contre une dépendance compromise.
- **Chaîne d'approvisionnement** : dépendances auditées à chaque modification (`cargo deny`, `npm audit`), détection de secrets en CI, installeurs signés dans un environnement isolé avec approbation manuelle.

**Limite assumée** : un logiciel malveillant qui s'exécute sur votre poste *pendant que le coffre est déverrouillé* peut espionner ce que vous faites. Le verrouillage automatique réduit cette fenêtre, mais aucun client ne peut l'éliminer.

Modèle de menace et schéma cryptographique complets : [docs/SECURITE.md](docs/SECURITE.md).
Pour signaler une vulnérabilité, **n'ouvrez pas d'issue publique** : suivez la [politique de sécurité](SECURITY.md).

## Et ensuite ?
La phase 2, « Younji, le client qui protège », ajoutera la traçabilité des sessions, des garde-fous contre les commandes dangereuses, l'audit de sécurité des serveurs et le suivi de leur configuration dans le temps. Le détail est dans la [feuille de route](docs/ROADMAP.md).

## Contribuer
Les retours et signalements de bugs sont les bienvenus dans les [issues](https://github.com/mlft9/younji/issues). Pour compiler Younji, lancer les tests ou comprendre l'organisation du code, voir [CONTRIBUTING.md](CONTRIBUTING.md).

Construit avec Tauri 2, Rust (russh, IronRDP, RustCrypto) et React.

## Licence
Distribué sous licence **GPL-3.0** : voir [LICENSE](LICENSE).

*Développé avec l'assistance de Claude Code ; le processus est décrit dans l'[ADR-013](docs/DECISIONS.md#adr-013--développement-assisté-par-claude-code).*
