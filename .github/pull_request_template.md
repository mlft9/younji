<!--
Merci pour votre contribution ! Voir CONTRIBUTING.md.
Vulnérabilité ? N'ouvrez pas de PR publique : suivez SECURITY.md.
Thanks for contributing! See CONTRIBUTING.md. Security fix? Follow SECURITY.md instead of opening a public PR.
-->

## Description

<!-- Quoi et pourquoi. Lien vers l'issue : « Closes #… ». / What and why. Link the issue: "Closes #…". -->

## Type de changement / Type of change

- [ ] Correctif / Bug fix (`fix`)
- [ ] Fonctionnalité / Feature (`feat`)
- [ ] Documentation (`docs`)
- [ ] Refactorisation, CI, dépendances / Refactor, CI, dependencies (`refactor`, `ci`, `chore`)

## Vérifications / Checklist

- [ ] `npm run check` passe en local / passes locally
- [ ] Tests ajoutés ou mis à jour / Tests added or updated
- [ ] Chaînes d'interface ajoutées en FR **et** EN (i18n), aucune chaîne en dur / UI strings added in FR **and** EN, none hard-coded
- [ ] Commits au format Conventional Commits (type en anglais, description en français)
- [ ] Documentation mise à jour si besoin (`CHANGELOG.md`, `docs/`) / Docs updated if needed

## Sécurité / Security

- [ ] Aucun secret (mot de passe, clé, passphrase) dans les journaux, les erreurs, le disque en clair ou les commits / No secret in logs, errors, plaintext disk or commits
- [ ] Les entrées venant de l'IPC ou du réseau sont validées côté Rust / IPC and network inputs are validated in Rust
- [ ] Nouvelle dépendance justifiée (utilité, maintenance, licence compatible GPL-3.0) ou aucune / New dependency justified (purpose, maintenance, GPL-3.0-compatible license) or none
- [ ] Si la PR touche aux secrets, au réseau, à l'IPC, aux capabilities ou à la CSP : conforme à [`docs/SECURITE.md`](https://github.com/mlft9/younji/blob/main/docs/SECURITE.md) / If it touches secrets, network, IPC, capabilities or CSP: compliant with `docs/SECURITE.md`

## Tests manuels / Manual testing

<!-- Système et scénario testés. / OS and scenario tested. -->
