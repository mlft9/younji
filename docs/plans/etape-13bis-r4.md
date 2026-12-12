# Plan — Étape 13bis, R4 : écran Hôtes

> Rédigé le 12/12/2026, après le feu vert du porteur pour R4 à R7. Une PR par sous-étape. Branche `claude/project-thread-l3zkfm` (imposée par l'environnement), base `main` après la fusion de R2 et R3 (PR 74).

## Ce qui change
- **Cartes d'hôtes** en grille : avatar (initiales, ou écran pour un hôte RDP), `user@hôte:port`, étiquettes, état de l'empreinte et bouton Connecter / Ouvrir. Le double-clic et Entrée connectent toujours.
- **État de l'empreinte** :
  - SSH : « Empreinte vérifiée » (la clé et l'empreinte SHA256 apparaissent en infobulle), « Empreinte inconnue » ou « Clé révoquée ».
  - RDP : « Certificat épinglé » ou « Certificat inconnu ».
- **Bandeau de sécurité** : nombre d'empreintes confirmées, chiffrement du coffre (XChaCha20-Poly1305), échange de clés post-quantique (ML-KEM-768 + X25519, proposé en premier), sessions ouvertes.
- **Groupes en pastilles** au-dessus de la grille, à la place de la colonne de gauche. L'écran gagne ainsi une colonne de cartes.
- **Imports** regroupés dans une ligne discrète en bas de l'écran.

## Décisions prises en autonomie
- **Aucune nouvelle commande IPC.** Le plan d'ensemble envisageait une commande en lecture seule. Elle n'est pas nécessaire : `known_host_list` et `rdp_certificate_list` exposent déjà les empreintes publiques. Le motif est recalculé côté interface, exactement comme le cœur (`host_pattern`, `rdp_endpoint`), et des tests le vérifient. Cette option est la plus sûre, puisque la surface IPC ne change pas.
- **Affichage informatif seulement.** La décision de confiance reste dans le cœur, qui vérifie à chaque connexion. Si une liste ne peut pas être lue, la carte n'affiche aucun état plutôt qu'un état deviné.
- **Le bandeau n'affiche que des faits fixes et publics.** Le chiffrement du coffre est imposé par `SECURITE.md`. Pour l'échange de clés, le bandeau indique la préférence de Younji, pas ce que chaque serveur a négocié : c'est R5 qui montrera la valeur négociée, session par session.
- **Initiales du nom plutôt qu'un logo de système.** Le carnet ne connaît pas le système d'exploitation de l'hôte, et le détecter demanderait une connexion.

## Dépendances
Aucune.

## Risques de sécurité
- Seules des données publiques sont affichées (empreintes, compteurs). Aucun secret ne passe à l'interface.
- Une erreur dans le calcul du motif côté interface aurait un seul effet : un badge faux. La vérification TOFU du cœur ne change pas.

## Tests
`src/features/hosts/hostsCards.test.tsx` :
- motif `known_hosts` et point d'accès RDP identiques au cœur ;
- empreinte vérifiée, inconnue (même nom sur un autre port) et révoquée ;
- liste illisible : aucun état ;
- certificat épinglé ;
- initiales ;
- bandeau ;
- badges sur les cartes ;
- groupes en pastilles.

Les tests existants de `hosts.test.tsx` passent sans modification.
