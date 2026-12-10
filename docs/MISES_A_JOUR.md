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

La clé publique (minisign, ID `F3C4AA0D8A83B02C`) est renseignée dans `plugins.updater.pubkey` de
`src-tauri/tauri.conf.json` (ADR-047). La clé publique n'est pas un secret. En cas de rotation de la
paire, remplace cette valeur par le contenu de la nouvelle `younji.key.pub`.

## 3. Ranger la clé privée dans les secrets GitHub

Dépôt › Settings › Secrets and variables › Actions :

- `TAURI_SIGNING_PRIVATE_KEY` : contenu de `~/.tauri/younji.key` ;
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` : sa passphrase.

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
- Le workflow de release (étape 13, `/release`) compilera avec
  `--config src-tauri/tauri.bundle.conf.json --config src-tauri/tauri.updater.conf.json`, en exposant
  les deux secrets ci-dessus à `tauri build`. Il produit les installeurs, leurs fichiers `.sig` et
  le fichier `latest.json`.
- La release GitHub doit contenir `latest.json` : c'est l'adresse interrogée par Younji
  (`https://github.com/mlft9/younji/releases/latest/download/latest.json`). **Tant que le dépôt est
  privé, cette adresse répond 404 sans authentification** : la vérification échouera avec une
  erreur réseau. Il faut un dépôt public ou un autre point d'accès HTTPS public (nouvel ADR).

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
