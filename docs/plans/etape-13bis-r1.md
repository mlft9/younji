# Plan — Étape 13bis, R1 : fondations visuelles « Aurore »

> Rédigé le 12/12/2026, après validation par le porteur de la direction **A2 · Aurore** et du découpage R1 à R7 (`plan-refonte-aurore.md`, dossier du projet). Branche de travail : `claude/project-thread-l3zkfm`, imposée par l'environnement d'exécution à la place de `etape/13bis-…`.

Objectif : poser la nouvelle identité visuelle (couleurs, polices, composants de base) **sans réorganiser les écrans**. Les écrans changent d'apparence, mais pas de structure. La coque (Verrouiller déplacé) arrive en R2, les Paramètres en onglets en R3.

## 1. Choix retenus

- **Jetons de couleur** : la palette grise de shadcn/ui (`src/index.css`) est remplacée par les jetons Aurore. Les noms des variables (`--background`, `--primary`…) ne changent pas, donc aucun composant existant n'est cassé.
  - Sombre : fond bleu nuit `#0A0E1F`, cartes `#121936`, texte `#E9ECFB`, accent cyan `#5EC8FA`, second accent violet `#A78BFA`.
  - Clair dérivé (décision du porteur du 12/12) : fond ivoire bleuté `#F5F6FB`, cartes blanches, texte `#12162B`, accent bleu-indigo `#3B4FD8`.
  - Nouveaux jetons : `--success`, `--warning`, `--brand-gradient` (dégradé des actions principales), `--app-backdrop` (halos du fond).
- **Polices embarquées** : Inter (interface), Sora (titres), JetBrains Mono (empreintes, chemins). Ce sont des fichiers `woff2` locaux, servis par l'application, donc **la CSP ne change pas** (`font-src 'self'`).
- **Composants** : `button` (variante principale en dégradé, nouvelle variante `success`), `input`, `native-select`, `modal` (surface « verre », ombre). Quatre composants sont ajoutés pour R2 à R6 : `badge`, `switch`, `tabs`, `card`.
- **Hors périmètre de R1** : la police et les couleurs du terminal passent en R5, pour ne pas toucher au rendu xterm (mesure des cellules) dans la même étape.

## 2. Sous-tâches

| # | Sous-tâche | Fichiers | Commit |
|---|---|---|---|
| 1 | Plan d'étape | `docs/plans/etape-13bis-r1.md` | `docs(plan): …` |
| 2 | Polices locales | `package.json`, `src/main.tsx`, `src/index.css` | `feat(ui): …` |
| 3 | Jetons Aurore sombre et clair, fond à halos, utilitaires | `src/index.css` | `feat(ui): …` |
| 4 | Restylage des composants de base, ajout de badge, switch, tabs, card | `src/components/ui/` | `feat(ui): …` |
| 5 | Tests : contraste des jetons, composants, polices sans réseau | `src/components/ui/*.test.tsx`, `src/theme-tokens.test.ts` | `test(ui): …` |
| 6 | Docs : ADR, CHANGELOG, ROADMAP, ARCHITECTURE | `docs/` | `docs: …` |

## 3. Dépendances

| Paquet | Rôle | Licence | Maintenance |
|---|---|---|---|
| `@fontsource-variable/inter` 5.3.1 | Police d'interface | OFL-1.1 | Fontsource, publications régulières |
| `@fontsource-variable/sora` 5.3.1 | Police des titres | OFL-1.1 | idem |
| `@fontsource-variable/jetbrains-mono` 5.3.1 | Police à chasse fixe | OFL-1.1 | idem |

- Versions **figées** (`--save-exact`). La 5.3.2 d'Inter, publiée le jour même, a été écartée par prudence (chaîne d'approvisionnement).
- L'OFL-1.1 permet d'embarquer les polices dans un logiciel GPL-3.0 : elles sont distribuées comme œuvres séparées (agrégat), avec leur licence.
- Ces paquets ne contiennent que des CSS et des `woff2`, sans aucun script exécuté à l'installation.

## 4. Risques de sécurité

- **Contenu distant** : aucune police ni feuille de style n'est chargée depuis Internet. Un test vérifie que le CSS des polices ne pointe vers aucune URL `http(s)`.
- **CSP** : inchangée. Les dégradés et les halos sont du CSS compilé (`style-src 'self'`). Aucun style en ligne n'est ajouté.
- **Lisibilité des alertes** : les états de sécurité (vérifié, à confirmer, refusé) restent distincts aussi par la luminosité, pas seulement par la teinte, et chaque texte vise un contraste d'au moins 4,5:1 (test automatique).
- Aucun changement côté Rust, IPC ou capabilities.

## 5. Tests prévus

- `theme-tokens.test.ts` : contraste texte / fond ≥ 4,5:1 pour chaque couple de jetons, en sombre et en clair.
- Tests de rendu de `badge`, `switch` (rôle `switch`, `aria-checked`, clavier), `tabs` (`tablist`, flèches) et `card`.
- Test « polices locales » : les `@font-face` importées ne référencent que des fichiers locaux.
- `npm run lint` et `npm run test`. La partie Rust de `npm run check` n'est pas touchée par cette étape.
