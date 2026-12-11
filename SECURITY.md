# Politique de sécurité / Security policy

*English below.*

## Français

Younji est un client SSH / SFTP / RDP qui manipule des identifiants : la sécurité est une exigence de premier rang. Merci de nous aider à le garder sûr.

### Versions prises en charge
Younji est en pré-version (0.x) : les versions sont publiées sur la page [Releases](https://github.com/mlft9/younji/releases), signées pour les mises à jour intégrées.

| Version | Correctifs de sécurité |
|---|---|
| Dernière version publiée | ✅ |
| Branche `main` | ✅ |
| Versions antérieures | ❌ : mettez à jour (Paramètres › Mises à jour) |

Les correctifs ne sont pas rétroportés : ils arrivent dans la version suivante.

### Signaler une vulnérabilité
**N'ouvrez pas d'issue publique.** Utilisez le signalement privé de GitHub :
[Security > Report a vulnerability](https://github.com/mlft9/younji/security/advisories/new).

Indiquez si possible :
- la version ou le commit concerné, et le système (Windows / Linux) ;
- les étapes pour reproduire, et l'impact estimé ;
- une preuve de concept, **sans données réelles** (aucun vrai mot de passe, aucune vraie clé).

### Délais
Younji est un projet personnel, maintenu sur le temps libre :
- accusé de réception sous **7 jours** ;
- première évaluation sous **14 jours** ;
- correctif et publication coordonnée avec vous dès que possible. Vous serez crédité si vous le souhaitez.

### Périmètre
Le modèle de menace est décrit dans [`docs/SECURITE.md`](docs/SECURITE.md). Sont notamment **hors périmètre** : un logiciel malveillant qui s'exécute avec les droits de l'utilisateur pendant que le coffre est déverrouillé, et les vulnérabilités des dépendances déjà connues et suivies (signalez-les plutôt en amont).

## English

Younji is an SSH / SFTP / RDP client that handles credentials: security is a first-class requirement. Thank you for helping keep it safe.

### Supported versions
Younji is in pre-release (0.x): versions are published on the [Releases](https://github.com/mlft9/younji/releases) page and signed for in-app updates.

| Version | Security fixes |
|---|---|
| Latest published release | ✅ |
| `main` branch | ✅ |
| Older releases | ❌: please update (Settings › Updates) |

Fixes are not backported: they ship in the next release.

### Reporting a vulnerability
**Do not open a public issue.** Please use GitHub private vulnerability reporting:
[Security > Report a vulnerability](https://github.com/mlft9/younji/security/advisories/new).

Please include, if possible:
- the affected version or commit, and the OS (Windows / Linux);
- steps to reproduce and the estimated impact;
- a proof of concept **without real data** (no real password or key).

### Timeline
Younji is a personal project maintained in spare time:
- acknowledgement within **7 days**;
- initial assessment within **14 days**;
- fix and coordinated disclosure with you as soon as possible. You will be credited if you wish.

### Scope
The threat model is described in [`docs/SECURITE.md`](docs/SECURITE.md) (in French). Notably **out of scope**: malware running with the user's privileges while the vault is unlocked, and already known and tracked dependency vulnerabilities (please report those upstream).
