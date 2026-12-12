# Plan — Étape 13bis, R5 : terminal et SFTP

> Rédigé le 12/12/2026, après le feu vert du porteur pour R4 à R7. Branche `claude/project-thread-l3zkfm` (imposée par l'environnement), poussée après la fusion de R4.

## Ce qui change
- **Barre d'état sous chaque terminal SSH connecté** :
  - « Clé d'hôte vérifiée » et l'empreinte SHA256 (texte sélectionnable, algorithme en infobulle) ;
  - l'échange de clés **négocié**, avec la mention « post-quantique » ou « classique, non post-quantique » ;
  - le chiffrement négocié ;
  - l'encodage UTF-8.
- **Cœur (`core-ssh`)** : l'événement `Connected` transporte un `SessionSecurity` (clé d'hôte acceptée, noms de l'échange de clés et du chiffrement). Ces valeurs sont relevées par le gestionnaire russh :
  - `check_server_key` retient la clé une fois acceptée (connue, ou acceptée par l'utilisateur) ;
  - `kex_done` retient les noms d'algorithmes, y compris lors d'un renouvellement de clés.
- **IPC** : `SessionEventDto::Connected` gagne un champ `security`. Aucune nouvelle commande, aucune capability modifiée.
- **SFTP en onglet** : deux cartes « Local » et « Distant » avec un en-tête léger. La file de transferts est elle aussi une carte, en bas.

## Décisions prises en autonomie
- **Le secret partagé de l'échange de clés n'est jamais lu.** Le paramètre `shared_secret` de `kex_done` est ignoré (`_shared_secret`), et seuls les noms d'algorithmes sont copiés.
- **Données publiques uniquement** : la clé d'hôte et les algorithmes circulent en clair pendant la poignée de main SSH. Aucune donnée d'authentification n'est exposée.
- **Mention « classique, non post-quantique »** en couleur d'avertissement quand le serveur ne prend pas en charge ML-KEM ni sntrup. C'est informatif : la connexion reste autorisée, comme le prévoit déjà `SECURITE.md`.
- **La taille du terminal n'est pas affichée** : ce n'est pas une information de sécurité, et l'afficher demanderait de remonter chaque redimensionnement dans le store. Ce point est reporté.
- **Le panneau SFTP latéral garde sa forme actuelle**, pour ne pas réduire l'espace du terminal. Seul l'onglet SFTP passe en cartes.

## Dépendances
Aucune.

## Risques de sécurité
- Le gestionnaire russh reçoit le secret partagé : il ne le lit pas, et un commentaire l'interdit explicitement.
- Le champ `security` reste vide tant que la poignée de main n'a pas abouti. L'interface ne l'affiche qu'à l'état « connecté ».

## Tests
- `core-ssh/tests/local_server.rs` : `connected_event_reports_public_security_parameters` vérifie la clé retenue, aussi bien acceptée que déjà connue, et vérifie que l'échange et le chiffrement ne sont pas `none`.
- `src-tauri/src/commands/ssh.rs` : sérialisation JSON de `Connected` avec `security`.
- `SessionStatusBar.test.tsx` et `TerminalSession.test.ts` : affichage et mémorisation dans l'onglet.
