# Mises à jour intégrées — procédure du porteur

Younji sait se mettre à jour depuis **Paramètres › Mises à jour** (ADR-045). Tant que la clé publique
n'était pas renseignée, le bouton répond « Les mises à jour intégrées ne sont pas encore
configurées » et **aucune requête réseau n'est envoyée**.

> Claude Code ne génère pas, ne lit pas et ne manipule pas la clé privée de signature
> (`SECURITE.md` §7). Toutes les étapes avec la clé privée sont faites par le porteur.

## 1. Générer la paire de clés (une seule fois, sur ton poste)

```bash
npx tauri signer generate -w ~/.tauri/younji.key
```

- Choisis une **passphrase solide** (gestionnaire de mots de passe).
- La commande affiche la **clé publique** et écrit `~/.tauri/younji.key` (privée) et
  `~/.tauri/younji.key.pub`.
- Fais une **copie de secours hors ligne** de la clé privée et de sa passphrase. Si elles sont
  perdues, les versions installées ne pourront plus jamais accepter de mise à jour.

## 2. Déclarer la clé publique — fait

La clé publique (minisign, ID `12D3F3E3586D17B3`, fichier `~/.tauri/younji-prod.key.pub`) est renseignée
dans `plugins.updater.pubkey` de `src-tauri/tauri.conf.json` (ADR-047, corrigée par ADR-049). La clé publique n'est pas un secret. En cas de rotation de la
paire, remplace cette valeur par le contenu de la nouvelle `younji.key.pub`.

## 3. Ranger la clé privée dans les secrets GitHub — fait

Dans l'**environnement** `release` (Dépôt › Settings › Environments › release), et non dans les
secrets du dépôt :

- `TAURI_SIGNING_PRIVATE_KEY` : contenu de `~/.tauri/younji.key` ;
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` : sa passphrase.

L'environnement est limité aux tags `v*` et exige ton approbation : un workflow lancé depuis une
branche ou une PR ne peut pas lire la clé.

## 4. Produire les artefacts de mise à jour

- `createUpdaterArtifacts` est activé **uniquement** dans `src-tauri/tauri.updater.conf.json`
  (ADR-047). Ainsi `npm run build:app` et le workflow `build.yml` continuent de fonctionner sans la
  clé privée ; seuls les builds signés produisent les `.sig`.
- Build signé en local (PowerShell) :
  ```powershell
  $env:TAURI_SIGNING_PRIVATE_KEY = Get-Content -Raw "$HOME\.tauri\younji.key"
  $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = "<passphrase>"   # ou laisse la CLI la demander
  npm run build:app:signed
  ```
- En CI, `release.yml` (ADR-048) n'utilise pas `createUpdaterArtifacts` : il compile **sans la
  clé**, puis signe chaque installeur dans un job séparé avec `tauri signer sign --app-version`.
- La release GitHub contient `latest.json` : c'est l'adresse interrogée par Younji
  (`https://github.com/mlft9/younji/releases/latest/download/latest.json`). Le dépôt étant public,
  elle est accessible sans authentification une fois la release publiée.

## 4 bis. Publier une version

1. Sur `main` à jour : `/release 0.x.y` (versions synchronisées, section `## [0.x.y]` du
   `CHANGELOG.md`), puis PR et fusion comme d'habitude.
2. Crée le tag sur le commit fusionné et pousse-le (réservé aux administrateurs) :
   ```bash
   git tag -a v0.x.y -m "Version 0.x.y" && git push origin v0.x.y
   ```
   Pour un premier essai, préfère une pré-version (`v0.2.0-rc.1`) : elle est marquée
   « pre-release », et `releases/latest` l'ignore.
3. Onglet Actions › run « Release » : `verify` puis `build` (≈ 30 min, sans secret). Le job `sign`
   attend ton **approbation** (« Review deployments »). Vérifie que le run vient bien du tag attendu
   avant d'approuver.
4. En parallèle, `sbom` génère les nomenclatures CycloneDX (`*.cdx.json`, ADR-052). `publish`
   revérifie chaque signature avec la clé publique de l'application, écrit `latest.json`, ajoute
   les SBOM, `SHA256SUMS.txt`, l'attestation de provenance, puis crée la release **en brouillon**.
5. Onglet Releases : relis le brouillon (fichiers, notes), puis « Publish release ». C'est seulement
   à ce moment que les applications installées voient la mise à jour.
6. Facultatif, contrôle de provenance d'un installeur téléchargé :
   ```bash
   gh attestation verify Younji_0.x.y_x64-setup.exe --repo mlft9/younji
   ```

En cas d'échec : supprime le brouillon et le tag (`git push origin :refs/tags/v0.x.y`), corrige, et
recommence avec un nouveau numéro si la version a déjà été publiée.

## 5. Vérifier

1. Installe la version N (avec la clé publique).
2. Publie la version N+1 (signée).
3. Dans la version N : Paramètres › Mises à jour › « Rechercher une mise à jour », puis
   « Installer et redémarrer ». Les sessions se ferment, le coffre se verrouille, Younji redémarre
   en version N+1.
4. Contrôle négatif : un `latest.json` qui pointe vers un fichier non signé ou mal signé doit
   afficher « Signature de la mise à jour invalide : installation refusée ».

## Garde-fous en place

- Vérification **uniquement sur clic**, jamais au démarrage.
- Signature vérifiée avant toute écriture ; `requireSignedVersion` empêche de faire passer une
  ancienne version signée pour une nouvelle ; pas de retour en arrière.
- Le plugin n'est accessible que depuis le cœur Rust, pas depuis l'interface.
