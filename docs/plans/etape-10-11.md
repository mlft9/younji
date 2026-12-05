# Plan — Étapes 10 et 11 : déverrouillage par le système, clés FIDO2

> Rédigé en mode autonome (05/12/2026). Branche `etape/10-11-deverrouillage-fido2`, partie de `main` (étape 9 fusionnée).
> Les deux étapes sont livrées ensemble, à la demande du porteur (`/etape 10-11`), dans une seule PR.

Exigences : **VLT-05** (déverrouillage rapide par Windows Hello ou le trousseau Linux, en option), **AUTH-04** (clés matérielles FIDO2 `sk-ssh-ed25519` / `sk-ecdsa`, plan B : agent OpenSSH).
Références : `SECURITE.md` §2 (modèle de menace), §3.1 (hiérarchie de clés), §3.4 (délai progressif), §3.6 (écriture) ; ADR-012 (point ouvert sur la liaison Windows Hello / DEK), ADR-018 (russh), ADR-030 (identités), ADR-040 (seul `unsafe` du projet).

## 1. Architecture retenue

### Étape 10 — déverrouillage par le système
```
Windows : Windows Hello (clé KeyCredentialManager, TPM) ──signe── défi aléatoire (32 o)
            signature RSA PKCS#1 v1.5 (déterministe) ──HKDF-SHA256──► clé système (32 o)
Linux   : 32 octets aléatoires (OsRng) rangés dans le Secret Service ──HKDF-SHA256──► clé système
clé système ──XChaCha20-Poly1305 (AAD = en-tête du fichier + en-tête du coffre)──► DEK chiffrée
          ──► vault.younji.sys (Windows : fichier entier en plus protégé par DPAPI, portée utilisateur)
```
- **Liaison cryptographique** (et non simple consentement) : sans la signature Windows Hello (clé privée non exportable, dans le TPM quand il existe) ou sans le secret du trousseau, le fichier `.sys` ne donne rien. Le fichier seul, volé, ne suffit pas ; le secret système seul non plus.
- L'AAD inclut l'en-tête du coffre (sel compris) : après un changement de mot de passe (nouveau sel, nouvelle DEK), l'ancien fichier `.sys` devient inutilisable ; il est de toute façon supprimé.
- **Nouvelle crate `core-sysunlock`** (sans Tauri) : protecteurs par plateforme (`windows.rs` : WinRT `KeyCredentialManager` + DPAPI ; `linux.rs` : Secret Service), fichier `.sys` (lecture bornée, écriture atomique 0600), orchestration `enable` / `unlock` / `disable` testée avec un protecteur factice.
- **`core-vault`** : module `sysunlock.rs` (format `YNJS`, dérivation HKDF, enveloppe de la DEK), `Vault::seal_dek_for_system` et `Vault::unlock_with_system_key`.
- **`src-tauri`** : commandes `vault_system_unlock_status`, `vault_system_unlock_enable` (mot de passe maître exigé, compté dans le délai progressif), `vault_system_unlock_disable`, `vault_unlock_system`.
- **Interface** : bouton « Déverrouiller avec Windows Hello / le trousseau du système » sur l'écran de déverrouillage (jamais automatique) ; section « Déverrouillage par le système » dans les paramètres.

### Étape 11 — clés FIDO2
- **Étude de faisabilité** (ADR) : russh 0.65 connaît `sk-ssh-ed25519@openssh.com` et `sk-ecdsa-sha2-nistp256@openssh.com`, et sait faire signer l'authentification par un tiers (`authenticate_publickey_with` + trait `Signer`, implémenté par `AgentClient`). En revanche, parler directement à la clé (CTAP2) imposerait : sous Windows, l'API `webauthn.dll` (accès HID réservé aux administrateurs depuis Windows 10 1903), donc beaucoup de FFI `unsafe` ; sous Linux, `hidapi` (C) et des règles udev. → **Plan B retenu : l'agent OpenSSH** (`ssh-agent` via `SSH_AUTH_SOCK` sous Linux, service « OpenSSH Authentication Agent » via `\\.\pipe\openssh-ssh-agent` sous Windows). C'est l'agent (et `ssh-sk-helper` / Windows Hello) qui demande le toucher.
- **Usage de l'agent strictement limité** (le cahier des charges exclut l'agent hors FIDO2) : seules les clés `sk-*` sont listées et utilisables ; l'identité enregistre la **clé publique** choisie ; à la connexion, le cœur vérifie que l'agent détient exactement cette clé avant de demander une signature. Jamais de transfert d'agent.
- **Modèle** : champ `agentKey` (ligne de clé publique OpenSSH `sk-*`) dans l'identité, exclusif avec une clé du coffre.
- **Connexion** : clé du coffre, puis clé FIDO2 via l'agent, puis mot de passe, puis keyboard-interactive. Avant la signature, un événement `securityKeyTouch` affiche « Touchez votre clé de sécurité ». Le temps de toucher (60 s au plus) ne compte pas dans le budget réseau de l'authentification.
- **Génération** : par `ssh-keygen -t ed25519-sk` (documenté, avec `ssh-add`), pas dans Younji (critère : « ou utilisation d'une clé existante »).

## 2. Sous-tâches

| # | Sous-tâche | Fichiers | Commit |
|---|---|---|---|
| 1 | Format `YNJS`, HKDF, enveloppe de la DEK, déverrouillage par clé système | `crates/core-vault/src/{sysunlock,crypto,store,error}.rs` | `feat(vault): …` |
| 2 | Crate `core-sysunlock` : fichier `.sys`, orchestration, protecteur factice, protecteurs Windows (Hello + DPAPI) et Linux (Secret Service) | `crates/core-sysunlock/` | `feat(sysunlock): …` |
| 3 | IPC du déverrouillage par le système, suppression au changement de mot de passe, capability, isolation | `src-tauri/` | `feat(ipc): …` |
| 4 | Interface : bouton de déverrouillage, section des paramètres, FR/EN, tests | `src/` | `feat(ui): …` |
| 5 | Identité `agentKey` (modèle, validation, sauvegarde) | `crates/core-vault/src/model.rs` | `feat(vault): …` |
| 6 | Agent OpenSSH : liste des clés `sk-*`, signature avec événement de toucher, intégration à l'authentification | `crates/core-ssh/src/{agent,auth,session}.rs` | `feat(ssh): …` |
| 7 | IPC et interface FIDO2 (choix de la clé dans l'identité, message « touchez la clé ») | `src-tauri/`, `src/` | `feat(ui): …` |
| 8 | Revue de sécurité, QA, documentation (ADR-042, ADR-043, SECURITE.md, ARCHITECTURE.md, CHANGELOG, ROADMAP) | — | `docs: …` |

## 3. Dépendances

| Dépendance | Rôle | Licence | Version | Remarque |
|---|---|---|---|---|
| `hkdf` + `sha2` | Dériver la clé système de la signature Hello / du secret du trousseau | MIT OR Apache-2.0 (RustCrypto) | 0.13.0 / 0.11.1 | Déjà dans l'arbre (russh) |
| `windows` (Windows seulement) | WinRT `KeyCredentialManager`, `CryptographicBuffer` | MIT OR Apache-2.0 | 0.62.2 | Déjà dans l'arbre (Tauri) |
| `windows-sys` (Windows seulement) | DPAPI (`CryptProtectData`), mise au premier plan de la fenêtre Hello | MIT OR Apache-2.0 | 0.61 | Déjà utilisé par `core-rdp` |
| `keyring-core` (Linux seulement) | API du trousseau (écosystème `keyring` v4) | MIT OR Apache-2.0 | 1.1.0 | Nouvelle |
| `dbus-secret-service-keyring-store` (Linux seulement) | Magasin Secret Service, session chiffrée (`crypto-rust`) | MIT OR Apache-2.0 | 1.1.0 | Nouvelle ; `dbus` / `libdbus` déjà dans l'arbre (tao) |

## 4. Risques de sécurité et parades

| Risque | Parade |
|---|---|
| Consentement Windows Hello contourné (simple barrière d'interface) | Clé dérivée d'une **signature** par une clé non exportable : sans geste Hello, pas de clé |
| Vol du fichier `.sys` | Inutile seul : clé système absente ; sous Windows, DPAPI en plus (compte utilisateur) |
| Programme de la session qui lit le trousseau Linux | Secret Service sans contrôle par application : documenté comme limite (hors modèle, §2) ; option désactivée par défaut |
| Activation à l'insu de l'utilisateur sur un poste laissé ouvert | Mot de passe maître exigé pour activer, compté dans le délai progressif |
| Fichier `.sys` ou en-tête falsifiés | AEAD avec AAD (en-tête `.sys` + en-tête du coffre), taille bornée avant lecture, version et méthode vérifiées |
| Ancienne DEK restée protégée après changement de mot de passe | Fichier `.sys` et secret système supprimés au changement de mot de passe et à la désactivation |
| Déverrouillage silencieux au démarrage | Jamais automatique : bouton explicite |
| Agent OpenSSH utilisé pour d'autres clés (hors périmètre) | Seules les clés `sk-*` sont listées et acceptées ; clé exacte de l'identité exigée |
| Commentaire de clé piégé renvoyé par l'agent | Nettoyé (caractères de contrôle / invisibles), borné à 256 octets |
| `SSH_AUTH_SOCK` détourné | Chemin absolu exigé ; l'agent ne reçoit que des données à signer, jamais de secret |
| Signature en attente indéfiniment | 60 s pour toucher la clé, annulable par la fermeture de l'onglet ou le verrouillage |
| Code `unsafe` supplémentaire | Limité au module Windows de `core-sysunlock` (même règle que `core-rdp` : `deny` + `SAFETY:` obligatoire) |

## 5. Tests prévus
- `core-vault` : aller-retour `YNJS`, refus d'un octet modifié, d'une autre clé, d'un autre coffre (AAD), d'une version ou méthode inconnue ; HKDF déterministe et séparé par méthode ; `agentKey` validée, exclusive avec `keyId`, revalidée à l'import d'une sauvegarde.
- `core-sysunlock` : activation / déverrouillage / désactivation avec un protecteur factice ; fichier supprimé ; refus d'un fichier trop gros ; fichier périmé après changement de mot de passe ; 0600 sous Linux.
- `core-ssh` : filtre des clés `sk-*`, nettoyage des commentaires, validation de `SSH_AUTH_SOCK`, test d'intégration (`#[ignore]`) avec un agent factice qui signe avec une clé Ed25519 ordinaire pour vérifier que seule une clé `sk-*` passe.
- Interface : bouton visible seulement si l'option est active, section des paramètres, sélection de la clé FIDO2 (Vitest + Testing Library).
- Manuel (porteur, lab Proxmox) : Windows Hello (PIN, empreinte), GNOME Keyring, YubiKey via l'agent sous Windows et Linux.

## 6. Choix tranchés en autonomie
1. **Liaison Windows Hello / DEK** (point ouvert d'ADR-012) : signature `KeyCredentialManager` → HKDF → clé d'enveloppe, plus DPAPI. Option la plus sûre (vraie liaison cryptographique) plutôt que `UserConsentVerifier` + DPAPI. → ADR-042.
2. **Mot de passe maître exigé pour activer** l'option (plus sûr, peu coûteux).
3. **Aucun déverrouillage automatique** au lancement : bouton explicite.
4. **Sous Linux, Secret Service seulement** (pas `keyutils`, qui ne survit pas à la fermeture de session) ; si aucun service n'est disponible, l'option est refusée avec `sysunlock.unavailable`.
5. **FIDO2 par l'agent OpenSSH (plan B)**, limité aux clés `sk-*`, sans génération dans Younji. → ADR-043.
6. **Une seule PR** pour les deux étapes.
