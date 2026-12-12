# Plan — Étape 13bis, R6 : écrans restants

> Rédigé le 12/12/2026, après le feu vert du porteur pour R4 à R7. Uniquement l'apparence : aucune logique, aucun texte de sécurité, aucun comportement modifié.

## Ce qui change
- **Création et déverrouillage du coffre** : logo Younji en grand (le « Y » sur pastille en dégradé, nom en Sora, promesse), formulaire dans une carte « verre » sur fond halo. Nouveau composant `src/components/BrandMark.tsx`.
- **Dialogues de sécurité** :
  - clé d'hôte inconnue : icône en couleur d'avertissement, empreinte dans un bloc plus visible ;
  - clé d'hôte changée : carte arrondie, bordure rouge conservée ;
  - certificats RDP : même bloc d'empreinte ;
  - collage multiligne : bordure et texte en jeton « destructive ».
- **Clés, clés d'hôte connues, certificats RDP, snippets, terminal local, SFTP, Paramètres** : titres en Sora, éléments de liste en cartes arrondies, icônes à l'accent primaire.
- **Couleurs codées en dur → jetons Aurore** (`success`, `warning`, `destructive`) : messages de succès, avertissements, points d'état des onglets, jauge de robustesse du mot de passe. Ces jetons ont un contraste vérifié en clair et en sombre (test de R1).

## Décisions prises en autonomie
- **Le rouge vif de la diffusion (SSH-08) est conservé** (`red-600`) : c'est une alerte volontairement impossible à manquer, distincte du rouge « destructive » de la DA.
- **Le focus reste sur « Refuser »** dans le dialogue de clé inconnue, comme avant : seule l'apparence change.

## Dépendances
Aucune.

## Risques de sécurité
Aucun changement de logique. Les textes de sécurité (TOFU, clé changée, collage) sont inchangés. Le contraste des jetons est vérifié par `tests/ui/aurora-tokens.test.ts`.

## Tests
Les suites existantes passent sans modification (51 fichiers, 495 tests). Elles couvrent le coffre, le TOFU, la clé changée, le collage, les clés et les snippets.
