# Plan — Étape 13bis, R2 et R3 : coque de l'application, Paramètres en onglets

> Rédigé le 12/12/2026. Le porteur a validé R2 puis R3 le même soir : les deux sous-étapes sont livrées ensemble, dans une seule PR, avec des commits séparés. Branche de travail : `claude/project-thread-l3zkfm`, imposée par l'environnement d'exécution. Base : `main` après la fusion de R1 (PR 73).

## R2 — Coque de l'application

Points traités : 1 (Verrouiller placé trop près de Paramètres) et 3 (apparence).

- **Pastille « Coffre »** (`src/features/vault/VaultPill.tsx`), en haut à droite de la barre d'onglets : un bouclier, « Coffre ouvert », puis le bouton « Verrouiller ».
  - Le bouton reste un **clic unique, sans confirmation**. Verrouiller est l'action de sécurité : elle doit rester immédiate. Une confirmation inciterait à ne pas verrouiller.
  - `Ctrl+Maj+L` ne change pas. Le nom accessible et l'infobulle rappellent le raccourci.
  - Le délai affiché (dans l'infobulle) est **le réglage du coffre, pas un compte à rebours**. Seul le cœur connaît l'instant exact du verrouillage automatique, et l'activité n'est signalée que toutes les 15 s. Un décompte côté interface serait donc approximatif, et pourrait rassurer à tort. Décision prise en autonomie.
- **Barre latérale** : Paramètres est désormais seul en bas. Quand un onglet de session est affiché, la barre se replie en icônes (64 px), chaque icône gardant son nom accessible (`aria-label`) et une infobulle. Pendant une session, aucune section n'est marquée « en cours ».

## R3 — Paramètres en onglets

Point traité : 2 (paramètres plus lisibles et mieux rangés).

- Composant `Tabs` de R1, en orientation verticale. Il y a 7 onglets :
  - **Général** : langue, thème ;
  - **Terminal** : taille de police ;
  - **Bureau distant** : clavier, presse-papiers ;
  - **Sécurité** : verrouillage automatique, déverrouillage par le système, mot de passe maître, et « Verrouiller maintenant » ;
  - **Sauvegarde** ;
  - **Raccourcis** ;
  - **À propos** : version, mises à jour, notes de version.
- **Aucun réglage n'est ajouté ni retiré.** Le délai de verrouillage garde les mêmes valeurs, sans option « jamais ».
- L'onglet ouvert est mémorisé pendant la session, sans persistance, dans `useUi.settingsTab`.
- La clé i18n devenue inutile `settings.appearance` est supprimée en FR et en EN.

## Dépendances

Aucune.

## Risques de sécurité

- **Verrouillage** : le geste reste aussi rapide (un clic, ou le raccourci), et il est en plus accessible depuis l'onglet Sécurité. Le risque de clic accidentel disparaît : le bouton n'est plus voisin de Paramètres.
- **Aucune donnée sensible affichée** : la pastille n'affiche que l'état « ouvert » et le délai configuré.
- Aucun changement côté Rust, IPC, capabilities ni CSP.

## Tests

- `src/components/layout/Shell.test.tsx` :
  - pas de Verrouiller dans la barre latérale ;
  - Paramètres seul en bas ;
  - barre repliée avec des noms accessibles ;
  - la pastille verrouille en un clic, sans dialogue ;
  - l'infobulle donne le délai.
- `src/features/settings/settingsTabs.test.tsx` :
  - 7 onglets verticaux, avec Général par défaut ;
  - chaque réglage dans son onglet ;
  - navigation au clavier et onglet mémorisé ;
  - délais sans « jamais » ;
  - « Verrouiller maintenant ».
- Tests existants adaptés : `App.test.tsx` (la version est dans « À propos ») et `security.test.tsx` (onglet Sécurité).
