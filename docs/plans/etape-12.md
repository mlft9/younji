# Plan — Étape 12 : RDP natif (IronRDP) et mises à jour intégrées

Exigences : RDP-03, RDP-04 ; APP-07 avancée à la demande du porteur (« un système de mises à jour
dans les Paramètres pour éviter de réinstaller à chaque fois »).

## 1. Architecture retenue

### RDP natif (`core-rdp::native`)
```
Interface (onglet RDP, <canvas>)                 src-tauri                     core-rdp::native
 ├ rdp_native_open(hostId, taille, clavier) ──► RdpSessions (≤ 8)  ──spawn──► run_session()
 │   ◄── Channel<RdpEventDto> (état, certificat à confirmer, fin)          TCP → X.224 → TLS
 │   ◄── Channel<octets> (régions RGBA modifiées, lots de ~16 ms)          TOFU du certificat
 ├ rdp_native_cert_answer(session, accepter)                              (avant tout envoi
 ├ rdp_native_input(session, événements bornés)                            d'identifiant)
 ├ rdp_native_resize(session, l, h)                                       CredSSP (NLA exigée)
 ├ rdp_native_clipboard_offer(session)   (focus de l'onglet)              ActiveStage : rendu,
 └ rdp_native_close(session)                                              entrées, CLIPRDR, DISP
```
- **Pile IronRDP** (crates individuelles, versions cohérentes entre elles, la méta-crate `ironrdp`
  0.17 étant en retard) : `ironrdp-connector` 0.12, `ironrdp-session` 0.13, `ironrdp-graphics` 0.11,
  `ironrdp-input` 0.9, `ironrdp-pdu` 0.11, `ironrdp-svc` 0.10, `ironrdp-dvc` 0.10,
  `ironrdp-displaycontrol` 0.10, `ironrdp-cliprdr` 0.9, `ironrdp-tokio` 0.12, `ironrdp-tls` 0.3
  (rustls). Toutes MIT OR Apache-2.0, Devolutions, activement maintenues.
- **Certificat (RDP-04)** : TOFU calqué sur SSH (ADR-006, ADR-023, ADR-027). Empreinte SHA-256 du
  certificat feuille (DER) stockée **dans le coffre** (`rdp_certificates`, clé `hôte:port`).
  Inconnu → question à l'utilisateur (empreinte affichée) ; identique → suite ; différent →
  **refus sans option** (`rdp.certificate_changed`), déblocage par suppression explicite dans
  Clés > Certificats RDP. L'identifiant n'est envoyé (CredSSP) **qu'après** la décision ; CredSSP
  lie en plus l'authentification à la clé publique du certificat accepté.
- **NLA exigée** : `enable_credssp = true`, `enable_tls = false`, `enable_standard_rdp_security =
  false` (ni écran de connexion graphique, ni sécurité RDP historique). Mot de passe obligatoire
  dans l'identité (`rdp.password_required`), lu dans le coffre comme à l'étape 8.
- **Aucun accès réseau supplémentaire** : pas de Kerberos/KDC (client réseau factice qui refuse),
  pas de passerelle, pas de multitransport UDP.
- **Canaux** : uniquement DRDYNVC + Display Control (redimensionnement) et CLIPRDR texte. Ni
  disques, ni imprimantes, ni son, ni cartes à puce, ni USB.
- **Rendu** : image RGBA décodée côté Rust ; les rectangles modifiés sont regroupés (~16 ms) et
  envoyés en binaire brut par un `Channel` ; l'interface les dessine avec `putImageData`. Pointeur
  dessiné dans l'image (rendu logiciel d'IronRDP).
- **Entrées** : codes physiques (`KeyboardEvent.code` → scancode) traduits côté interface ; le
  cœur valide (lots ≤ 128 événements, coordonnées bornées à la taille du bureau, scancodes connus)
  et les convertit avec `ironrdp-input`. Disposition clavier transmise au serveur depuis une liste
  fermée (FR, BE, CH, CA, US, UK, DE…) ; AZERTY correct avec les codes physiques.
- **Presse-papiers texte (deux sens)** : format `CF_UNICODETEXT` seulement, 1 Mio au plus.
  Serveur → poste : écrit dans le presse-papiers du système. Poste → serveur : le texte local est
  proposé au serveur **seulement quand l'onglet RDP reçoit le focus** (action de l'utilisateur).
  Accès au presse-papiers par `tauri-plugin-clipboard-manager` **côté Rust uniquement** (aucune
  permission JS), derrière un trait de `core-rdp` pour rester testable sans Tauri.
- **Cycle de vie** : 8 sessions natives au plus ; fermées au verrouillage (ADR-026), à la fermeture
  de l'onglet et de l'application. Mot de passe en `Zeroizing`/`SecretString` jusqu'à la
  construction de la configuration IronRDP (qui exige un `String` : limite documentée).
- Le lancement du client du système (étape 8) reste disponible en second choix.

### Mises à jour (APP-07, avancée)
- `tauri-plugin-updater` 2.14 (officiel Tauri, MIT OR Apache-2.0), utilisé **seulement côté Rust**
  par deux commandes : `app_update_check`, `app_update_install` (progression par `Channel`).
  Aucune permission JS du plugin n'est accordée.
- Vérification **uniquement à la demande** (bouton dans Paramètres) : aucun appel réseau
  automatique (règle 9). HTTPS obligatoire, signature minisign/ed25519 vérifiée par le plugin,
  pas de retour à une version antérieure.
- Point de terminaison : `https://github.com/mlft9/younji/releases/latest/download/latest.json`.
- **Clé publique non fournie par Claude** : la paire de clés est générée par le porteur
  (`npx tauri signer generate`), la clé privée va dans les secrets GitHub (SECURITE.md §7). Tant que
  `pubkey` est vide, les commandes renvoient `update.not_configured` et l'interface l'explique.
- Avant l'installation : verrouillage du coffre et fermeture des sessions, puis redémarrage.
- Le workflow de publication signée (secrets) reste au porteur : procédure fournie dans
  `docs/MISES_A_JOUR.md`.

## 2. Sous-tâches
1. Plan + ROADMAP 🟨 (ce commit).
2. `core-vault` : `rdp_certificates` (modèle, validation, bornes, sauvegarde/fusion), tests.
3. `core-rdp::native` : config, TOFU, entrées, presse-papiers, boucle de session, tests unitaires.
4. `src-tauri` : état `RdpSessions`, commandes, verrouillage, capabilities, tests.
5. Interface : onglet RDP (canvas, clavier/souris, redimensionnement, dialogue de certificat,
   Ctrl+Alt+Suppr), gestion des certificats RDP, FR/EN, tests.
6. Mises à jour : plugin, commandes, section Paramètres, FR/EN, tests, `docs/MISES_A_JOUR.md`.
7. Contrôles : security-reviewer, qa-validator, docs-keeper.

## 3. Fichiers touchés
`crates/core-rdp/` (nouveau module `native/`), `crates/core-vault/src/model.rs` (+ backup),
`src-tauri/src/commands/{rdp_native,update}.rs`, `src-tauri/src/lib.rs`, `build.rs`,
`capabilities/main.json`, `isolation/index.js`, `tauri.conf.json` (section `plugins.updater`),
`src/features/rdp/*`, `src/features/settings/*`, `src/features/keys/*`, `src/lib/{ipc,types}.ts`,
`src/stores/sessions.ts`, locales, tests.

## 4. Dépendances
| Crate | Rôle | Licence |
|---|---|---|
| ironrdp-* (11 crates ci-dessus) | Protocole RDP, NLA, rendu, entrées, canaux | MIT OR Apache-2.0 |
| tauri-plugin-updater 2.14 | Téléchargement + vérification de signature des mises à jour | MIT OR Apache-2.0 |
| tauri-plugin-clipboard-manager 2.x | Presse-papiers du système (côté Rust) | MIT OR Apache-2.0 |
Vérification : `cargo deny check` après ajout.

## 5. Risques et parades
| Risque | Parade |
|---|---|
| Homme du milieu RDP | TOFU strict, identifiant envoyé après validation, CredSSP lié à la clé |
| Rétrogradation vers TLS seul / RDP standard | NLA seule proposée par le client |
| Serveur malveillant (PDU forgés) | Analyse par IronRDP (Rust sûr), tailles bornées, canaux réduits |
| Fuite par le presse-papiers | Texte seulement, borné, envoi au serveur sur focus de l'onglet |
| Entrées IPC forgées | Validation stricte côté Rust (types, bornes, taille des lots) |
| Mise à jour piégée | Signature ed25519 obligatoire, HTTPS, pas de rétrogradation, clé privée hors dépôt |
| Appel réseau non demandé | Vérification des mises à jour uniquement sur clic |
| Mot de passe en `String` dans IronRDP | Durée de vie minimale, `Config` jamais journalisée |

## 6. Tests
- Unitaires : TOFU (inconnu/identique/différent), validation des entrées, traduction
  scancodes/souris, découpage des régions, presse-papiers (UTF-16, bornes), modèle du coffre
  (certificats, sauvegarde), états de l'updater (non configuré).
- Interface : traduction des touches (AZERTY), dialogue de certificat, section Mises à jour.
- Manuel : VM Windows du lab (`younji-win`), AZERTY, copier-coller, changement de certificat.

## 7. Choix tranchés en autonomie
1. **Mises à jour intégrées dès l'étape 12** (demande du porteur) mais **sans clé** : la clé de
   signature reste à générer par le porteur (règle « jamais de clé privée côté Claude »).
2. **Vérification manuelle seulement** (pas de vérification automatique au démarrage) : règle 9.
3. **NLA obligatoire**, pas de repli TLS/RDP standard.
4. **TOFU dans le coffre** (comme les clés SSH, ADR-027) plutôt que dans un fichier.
5. **Presse-papiers** texte seul, envoi au serveur au focus de l'onglet ; **désactivé par défaut** après revue de sécurité (voir 12).
6. **Pas de Kerberos** (NTLM via CredSSP) : aucune requête réseau vers un KDC.
7. RDP natif par défaut, client du système conservé en second choix.
8. **Moteur IronRDP dans un processus séparé** (`younji-rdp`, workspace et `Cargo.lock` propres,
   ADR-044), décidé en cours d'étape : IronRDP 0.12 fige `pkcs1 =0.8.0-rc.4` (via picky), en
   conflit avec russh 0.65 ; les dépendances Git restent interdites. Bénéfice : isolation du code
   exposé au serveur. Exception cargo-deny limitée au moteur (RUSTSEC-2023-0071, aucune
   opération à clé privée RSA).
9. **Disposition du clavier** : paramètre (automatique d'après la langue du système, ou liste
   fermée de 14 dispositions) ; touches envoyées par position physique.
10. **Presse-papiers lu et écrit par le cœur** (plugin officiel sans permission côté interface),
    activable dans les Paramètres (désactivé par défaut, voir 12).
11. **Licence BSL-1.0** admise par exception pour `clipboard-win` et `error-code` (dépendances du
    plugin presse-papiers), pas dans la liste globale.
12. **Corrections après la revue de sécurité** : TLS propre au moteur (signatures du handshake
    vérifiées, sans `SSLKEYLOGFILE`) au lieu d'`ironrdp_tls::upgrade` ; environnement du moteur
    vidé ; contrôle de flux des images (64 Mio non acquittés) ; presse-papiers désactivé par
    défaut (ADR-046) ; paquet de mise à jour borné à 512 Mio. Dépendance de test `rcgen`
    (MIT/Apache-2.0) pour générer les certificats à l'exécution.
