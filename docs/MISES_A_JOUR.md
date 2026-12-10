# Mises à jour intégrées — procédure du porteur

Younji sait se mettre à jour depuis **Paramètres › Mises à jour** (ADR-045). Tant que les étapes
ci-dessous ne sont pas faites, le bouton répond « Les mises à jour intégrées ne sont pas encore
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

## 2. Déclarer la clé publique

Dans `src-tauri/tauri.conf.json`, remplace la valeur vide de `plugins.updater.pubkey` par le
**contenu** de `younji.key.pub`, puis commite. La clé publique n'est pas un secret.

## 3. Ranger la clé privée dans les secrets GitHub

Dépôt › Settings › Secrets and variables › Actions :

- `TAURI_SIGNING_PRIVATE_KEY` : contenu de `~/.tauri/younji.key` ;
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` : sa passphrase.

## 4. Produire les artefacts de mise à jour

- Mets `"createUpdaterArtifacts": true` dans `bundle` (`tauri.conf.json`).
- Le workflow de release (étape 13, `/release`) compile avec `--config src-tauri/tauri.bundle.conf.json`
  (moteur RDP inclus), en exposant les deux secrets ci-dessus à `tauri build`. Il produit les
  installeurs, leurs fichiers `.sig` et le fichier `latest.json`.
- La release GitHub doit contenir `latest.json` : c'est l'adresse interrogée par Younji
  (`https://github.com/mlft9/younji/releases/latest/download/latest.json`).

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
