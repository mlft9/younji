# Plan — Étape 13bis, R7 : identité et site

> Rédigé le 12/12/2026, après le feu vert du porteur pour R4 à R7.

## Ce qui change
- **Icône de l'application** : le « Y » (mât et hune) avec son point (le guetteur), en dégradé cyan → violet sur fond nuit avec un halo. La source est `src-tauri/icons/app-icon.svg`. Toutes les tailles ont été régénérées avec `npx tauri icon` (PNG, ICO, ICNS, logos Windows Store), sans les dossiers Android et iOS, hors périmètre.
- **Site younji.fr** (`site/style.css`) :
  - jetons Aurore en clair et en sombre ;
  - titres en Sora, texte en Inter, code en JetBrains Mono, **si la police est installée**, sinon les polices du système ;
  - bouton principal en dégradé ;
  - halo CSS dans l'en-tête.
  
  Le logo et l'icône du site viennent déjà de `src-tauri/icons` (`scripts/build-site.mjs`) : ils suivent automatiquement.
- **Captures du README** : `docs/images/hotes.png` et `docs/images/cles.png` sont refaites dans le nouveau style, en 1200 × 780 comme avant, avec des données fictives.

## Décisions prises en autonomie
- **Le site n'embarque pas de fichiers de police** : il ne fait que les nommer dans la pile de polices. Les embarquer imposerait de publier la licence OFL-1.1 avec le site. Ce point fait partie du fichier THIRD_PARTY_NOTICES déjà attendu avant la 0.2.2. Le site reste sans aucune ressource externe (CSP « 'self' »).
- **Les captures `terminal.png`, `sftp.png` et `tofu.png` ne sont pas refaites** : elles montrent de vraies sessions du lab, qu'une maquette ne remplace pas honnêtement. Elles sont à refaire par le porteur depuis le lab Proxmox, ou lors d'une prochaine session avec l'application réelle.

## Dépendances
Aucune.

## Risques de sécurité
Aucun : seuls des fichiers statiques changent (images et CSS). La CSP du site et celle de l'application ne bougent pas.

## Tests
`node scripts/build-site.mjs` assemble le site. Je l'ai vérifié visuellement en clair et en sombre.
