# Journal des modifications

Toutes les évolutions notables du projet sont consignées ici.
Format inspiré de [Keep a Changelog](https://keepachangelog.com/fr/1.1.0/), versions selon [SemVer](https://semver.org/lang/fr/).

## [Non publié]

## [0.2.2] - 2026-12-25

### Sécurité
- **RDP intégré, serveur coupé** : une session vers un serveur qui disparaît sans fermer la connexion (arrêt brutal, réseau coupé) se termine désormais en une trentaine de secondes, au lieu de rester ouverte indéfiniment. Le moteur active les keepalives TCP (`socket2`, déjà présent via tokio).
- **Verrouillage** : les fichiers de clé choisis dans la boîte de dialogue sont oubliés au verrouillage, comme les sessions et les dossiers locaux.
- **Interface compromise (test adversarial)** : une dépendance npm piégée pouvait, sans jamais lire de secret, changer l'adresse d'un hôte, accepter elle-même la clé du nouveau serveur et faire envoyer le mot de passe enregistré à ce serveur. Toute clé d'hôte SSH ou certificat RDP inconnu doit désormais être accepté dans une fenêtre native de Younji, hors de l'interface, qui montre le serveur et l'empreinte réellement présentée. Avant de confier le mot de passe du coffre au client RDP du système, Younji demande aussi une confirmation, une fois par serveur et par déverrouillage (ADR-061).
- SSH : échange de clés hybride post-quantique `sntrup761x25519-sha512` ajouté juste après `mlkem768x25519-sha256` (russh 0.66.1). Face à OpenSSH 9.0 à 9.8 (Debian 12, Ubuntu 24.04), la session était négociée en curve25519 classique ; elle est désormais protégée contre l'enregistrement pour un déchiffrement quantique futur (ADR-056).
- RDP intégré : le moteur propose l'échange de clés hybride `X25519MLKEM768` en premier (TLS 1.3), grâce au passage de rustls sur la pile aws-lc-rs (la pile ring n'a aucun algorithme post-quantique). Repli automatique sur X25519 face à un serveur qui ne le gère pas (ADR-056).

### Tests
- **Moteur RDP hostile ou en panne** : un moteur qui plante, se bloque, coupe un message, annonce une longueur énorme ou envoie ses messages dans le désordre (second certificat, image ou presse-papiers avant la session, image qui déborde après un redimensionnement) termine la session proprement ; un moteur bloqué est tué à la fermeture. Une cible de fuzzing (`crates/rdp-protocol/fuzz/`) couvre le décodage des messages, et `ENVIRONNEMENT_DE_TEST.md` §9 décrit le test d'un serveur RDP coupé sur le lab.
- **Serveur SSH malveillant** : un serveur qui se tait à chaque phase (poignée de main, authentification, canal, shell) est coupé par les délais ; un serveur qui repose des questions sans fin, envoie des textes géants pleins d'échappements ou redemande « Password: » est arrêté ou nettoyé, et le mot de passe enregistré ne part qu'une fois. Deux nouvelles cibles de fuzzing (`crates/core-ssh/fuzz/`) couvrent les questions du serveur et les noms SFTP. Dans le vrai xterm.js, OSC 52 ne touche pas au presse-papiers et le titre de la fenêtre n'est jamais renvoyé au serveur.
- **Accès à un secret après verrouillage** : un coffre verrouillé ne rend plus rien, même par des objets obtenus avant le verrouillage, et une connexion qui démarre pendant le verrouillage est fermée aussitôt. Chaque commande de l'interface est inventoriée et classée selon ce qu'elle peut faire coffre verrouillé. Des scripts pour le lab (`tests/lab/memory-canary.sh` et `.ps1`) cherchent des mots de passe « canaris » dans la mémoire de Younji et de sa WebView après verrouillage.
- **Tests adversariaux du coffre** : chaque bit modifié, chaque troncature, chaque octet d'en-tête et l'échange de parties entre deux coffres sont refusés. Une écriture impossible laisse le fichier précédent intact. Une limite connue est documentée et testée : le retour à une ancienne version intacte du coffre n'est pas détecté.
- **Banc de coupure électrique** pour le lab Proxmox (`tests/lab/power-cut.sh` et l'exemple `power_cut` de `core-vault`) : vérifie qu'aucune sauvegarde confirmée n'est perdue après un arrêt brutal de la VM.

### Corrigé
- **Connexion à un hôte enregistré** : l'application se fermait dès l'ouverture d'une session SSH vers un hôte du carnet, par clé comme par mot de passe (version 0.2.1 comprise). Le déploiement d'une clé sur un serveur, qui avait le même défaut, est corrigé aussi. Un test appelle désormais ces commandes dans les mêmes conditions que l'interface.
- **Compilation Windows** : une entrée de fuzzing s'appelait `nul`, nom réservé par Windows, et empêchait de récupérer le dépôt sur ce système. Elle devient `nul_byte`, contenu inchangé. La CI refuse désormais tout nom de fichier interdit sous Windows.
- **Compilation Windows** : `releaseNotes.ts` et `ReleaseNotes.tsx` ne différaient que par la casse et étaient confondus par TypeScript sous Windows. Le premier devient `parseReleaseNotes.ts`, et la CI refuse désormais ce cas aussi.
- **Site younji.fr sur mobile** : en-tête sur une ligne avec menu dépliant (sans JavaScript), accroche plus compacte, téléchargements en cartes au lieu d'un tableau coupé, commandes de vérification qui reviennent à la ligne. Vérifié à 375, 768 et 1280 px sans débordement horizontal.
- Écran de déverrouillage : après plusieurs mots de passe faux, un compte à rebours indique quand un nouvel essai est possible, et les boutons « Déverrouiller » et « Windows Hello » (ou trousseau) restent grisés pendant l'attente. Auparavant, un clic sur Windows Hello attendait en silence jusqu'à 30 s avant que la fenêtre du PIN s'ouvre. Le délai progressif est inchangé : il court désormais à partir du dernier échec, ce qui garde le même écart minimal entre deux essais.
- Activation de Windows Hello (Paramètres › Sécurité) : un texte prévient que Windows demande le PIN (ou le geste) deux fois de suite, pour la vérification de la signature (ADR-042).
- Interface : défiler au pavé tactile jusqu'en haut (ou en bas) d'un panneau, par exemple Paramètres, ne fait plus glisser toute la fenêtre avec une bande vide (effet élastique de WebView2 sous Windows). Le document ne défile plus du tout : seuls les panneaux internes défilent.

### Ajouté
- **FreeRDP installé avec le paquet `.deb`** : `sudo apt install ./Younji_….deb` installe aussi `freerdp3-x11`, utile au bouton « Ouvrir avec le client du système ». C'est un paquet recommandé, pas obligatoire : Younji s'installe quand même là où il n'existe pas (Ubuntu 22.04). L'AppImage ne peut pas installer de paquet : FreeRDP y reste à installer à la main (ADR-062).
- **Client RDP du système sous Fedora** : la commande `xfreerdp` est reconnue si elle annonce FreeRDP 3 ; la version 2 reste refusée, car elle ne sait pas refuser sans question un certificat modifié. Le message « Aucun client RDP trouvé » indique le nom du paquet selon la distribution.
- **Avis de tiers** (`THIRD_PARTY_NOTICES.md`) : copyright et licence SIL OFL-1.1 des polices embarquées (Inter, Sora, JetBrains Mono), à la racine du dépôt et dans l'application. Un test vérifie que chaque police `@fontsource-variable` y figure.
- Nouvelle identité visuelle « Aurore » (première partie de la refonte de l'interface) : bleu nuit, halos cyan et violet, actions principales en dégradé. Un thème clair dérivé reste disponible ; le réglage « système » suit toujours celui de Windows ou de Linux (ADR-057).
- Polices Inter (interface), Sora (titres) et JetBrains Mono (empreintes, chemins), livrées avec l'application : aucune police n'est téléchargée depuis Internet, et la politique de sécurité du contenu (CSP) ne change pas.
- Composants d'interface prêts pour la suite de la refonte : pastilles d'état, interrupteurs, onglets accessibles au clavier et cartes.
- Pastille « Coffre » en haut à droite de la barre d'onglets : elle indique que le coffre est ouvert et verrouille en un clic, sans confirmation (Ctrl+Maj+L fonctionne toujours). L'infobulle rappelle le délai de verrouillage automatique choisi ; aucun compte à rebours n'est affiché, car seul le cœur de l'application connaît l'instant exact (ADR-058).
- Paramètres › Sécurité : carte « Verrouiller maintenant ».
- Écran Hôtes en cartes : chaque hôte affiche ses initiales (ou un écran pour un hôte RDP), `utilisateur@hôte:port`, ses étiquettes et un bouton Connecter (Ouvrir pour un hôte RDP). Le double-clic et Entrée connectent toujours.
- État de l'empreinte sur chaque carte : « Empreinte vérifiée » (algorithme et empreinte SHA256 en infobulle), « Empreinte inconnue » ou « Clé révoquée » pour SSH ; « Certificat épinglé » ou « Certificat inconnu » pour RDP. Cet affichage est indicatif : la clé ou le certificat est toujours vérifié à chaque connexion, et aucun état n'est affiché si la liste ne peut pas être lue (ADR-059).
- Bandeau de sécurité en haut de l'écran Hôtes : nombre d'empreintes confirmées, chiffrement du coffre (XChaCha20-Poly1305), échange de clés post-quantique proposé en premier (ML-KEM-768 + X25519) et nombre de sessions ouvertes. L'échange de clés indiqué est la préférence de Younji, pas celui négocié avec chaque serveur.
- Barre d'état sous chaque terminal SSH connecté : « Clé d'hôte vérifiée » avec l'empreinte SHA256 (sélectionnable, algorithme en infobulle), l'échange de clés réellement négocié avec ce serveur, signalé « post-quantique » ou « classique, non post-quantique » (en orange, à titre informatif : la connexion reste autorisée), le chiffrement négocié et l'encodage UTF-8. Ces valeurs sont publiques et proviennent de l'échange de clés initial ; aucun secret n'est lu ni affiché (ADR-060).
- Écrans de création et de déverrouillage du coffre : grand logo Younji et formulaire dans une carte sur fond de halo.
- Nouvelle icône de l'application : le « Y » et son point en dégradé cyan vers violet sur fond nuit, dans toutes les tailles (barre des tâches, raccourcis, installeurs).
- Site de présentation (`site/`, FR et EN) publié sur GitHub Pages à l'adresse `younji.fr` par le workflow `pages.yml`. Site 100 % statique : aucun script, aucune ressource externe, CSP stricte, ni cookie ni traceur. Le workflow est en lecture seule, seul le job de déploiement (sur `main`) reçoit les droits Pages, et ses actions sont épinglées par SHA. Garde-fou : `tests/security/site.test.ts`. L'application ne dépend pas de ce site.

### Modifié
- Écran Hôtes : les groupes passent en pastilles au-dessus des cartes (renommer et supprimer restent proposés pour le groupe choisi), ce qui libère la colonne de gauche ; les imports `~/.ssh/config` sont regroupés dans une ligne discrète en bas de l'écran.
- Onglet SFTP : les dossiers « Local » et « Distant » sont présentés dans deux cartes avec un titre, et la file de transferts dans une carte en bas. Le panneau SFTP latéral du terminal ne change pas.
- Barre latérale : le bouton « Verrouiller » la quitte, pour ne plus risquer de fermer le coffre et toutes les sessions en visant « Paramètres », désormais seul en bas. Pendant une session, la barre se replie en icônes, avec leur nom en infobulle.
- Paramètres rangés en 7 onglets verticaux : Général, Terminal, Bureau distant, Sécurité, Sauvegarde, Raccourcis et À propos (version et mises à jour). Aucun réglage n'est ajouté ni retiré. L'onglet ouvert est retrouvé en revenant dans les Paramètres, jusqu'à la fermeture de l'application.
- Interface : boutons, champs, listes déroulantes et fenêtres de dialogue aux couleurs Aurore, sans changement d'organisation des écrans. Les textes visent un contraste d'au moins 4,5:1 dans les deux thèmes, et les états de sécurité (vérifié, à confirmer, refusé) se distinguent aussi par leur luminosité, pas seulement par leur couleur. Le terminal garde pour l'instant sa police et ses couleurs.
- Dialogues de sécurité aux couleurs Aurore : empreinte mieux mise en valeur pour une clé d'hôte inconnue et pour un certificat RDP, carte à bordure rouge pour une clé d'hôte changée, bordure rouge pour le collage multiligne. Les textes, le bouton par défaut (« Refuser ») et le comportement sont inchangés.
- Clés, clés d'hôte connues, certificats RDP, snippets, terminaux locaux, SFTP et Paramètres : titres en Sora et éléments de liste en cartes. Les messages de succès, les avertissements, les points d'état des onglets et la jauge de robustesse du mot de passe prennent les couleurs Aurore, au contraste vérifié dans les deux thèmes. L'alerte de diffusion garde son rouge vif, pour rester impossible à manquer.
- Site younji.fr aux couleurs Aurore (thèmes clair et sombre, bouton principal en dégradé). Les polices Sora, Inter et JetBrains Mono sont utilisées si elles sont installées sur l'ordinateur ; sinon, celles du système. Le site ne charge toujours aucune ressource externe.
- Captures du README (hôtes, clés, terminal, SFTP et vérification de clé d'hôte) refaites dans le nouveau style, avec des données fictives. La capture du terminal montre la barre d'état de sécurité.
- Installeurs Windows : le bootstrapper WebView2 de Microsoft est intégré à l'installeur (`embedBootstrapper`) au lieu d'être téléchargé pendant l'installation. L'installeur NSIS n'embarque plus de module de téléchargement, l'un des traits qui ont fait classer `Younji_0.2.1_x64-setup.exe` comme `Trojan:Win32/Bearfoos.B!ml` par Defender (faux positif signalé à Microsoft). Environ 1,8 Mo de plus (ADR-055).
- README (FR et EN) : lien vers le site ; deux promesses de sécurité nuancées pour coller à `docs/SECURITE.md`. Avec le client RDP système de Windows (mstsc), un certificat changé déclenche un avertissement de mstsc et non un refus ; l'effacement des secrets au verrouillage concerne la mémoire du cœur, avec les limites listées au §6.
- Paramètres > Mises à jour : les notes de version sont affichées formatées (titres, listes, `code`, gras, liens) au lieu du Markdown brut. Le rendu est fait par un petit analyseur sans dépendance qui produit des éléments React : aucun HTML venant du serveur n'est interprété, seuls les liens `https` sont cliquables et ils passent par la confirmation native du cœur (ADR-051). Visible à partir de la mise à jour qui suit la version qui contient ce changement.

## [0.2.1] - 2026-12-12

### Corrigé
- Terminal : après « Coller » ou « Copier » dans le menu du clic droit (ou Échap), le focus revient au terminal ; il n'est plus nécessaire de recliquer pour taper Entrée. Si l'accès au presse-papiers a été bloqué dans WebView2, « Coller » indique d'utiliser Ctrl+Maj+V au lieu de ne rien faire.

### Sécurité
- Import de `~/.ssh/config` : l'analyse ne coûte plus « alias × lignes ». Un fichier piégé de 400 Ko (10 000 alias, 30 000 options) prenait environ 9 s, il prend désormais environ 20 ms. Les comparaisons de motifs à jokers sont plafonnées : au-delà, les alias restants sont signalés comme « limite atteinte » (constat du fuzzing, ADR-054).
- Ouverture des liens externes : la confirmation est désormais affichée par le cœur Rust, dans une fenêtre native qui montre le site et l'adresse complète, pour tous les liens (et plus seulement OSC 8). Une dépendance npm compromise ne peut plus ouvrir une adresse (et y faire fuiter des données) sans l'accord de l'utilisateur. Le bouton par défaut refuse, un « Ouvrir » moins de 2 s après l'affichage vaut refus, une seule confirmation à la fois, pause croissante après chaque refus (ADR-051).

### Modifié
- La fenêtre de confirmation des liens de l'interface est supprimée au profit de la confirmation native.
- README traduit en anglais (`README.md`, page d'accueil du dépôt) ; la version française devient `README.fr.md`, liée depuis l'anglais et inversement.
- README et notes des releases GitHub : les installeurs Windows sont indiqués comme non signés, avec la vérification par `SHA256SUMS.txt` et l'attestation de provenance. La première demande de signature à SignPath Foundation a été refusée (projet pas encore assez visible) ; une nouvelle demande est prévue plus tard (les notes de `latest.json` affichées dans l'application ne changent pas).

### Ajouté
- Releases : nomenclatures logicielles (SBOM) au format CycloneDX jointes à chaque version, pour les dépendances Rust (application et moteur RDP, Windows et Linux) et npm embarquées. Elles sont couvertes par `SHA256SUMS.txt` et l'attestation de provenance (ADR-052).
- Fuzzing des parseurs d'import `~/.ssh/config` et `known_hosts` (cargo-fuzz), lancé en CI à chaque push. La cible `known_hosts` vérifie qu'aucun fichier importé ne peut ajouter une autre clé à un hôte déjà connu (ADR-053).
- Standards communautaires GitHub : code de conduite (Contributor Covenant 2.1, FR/EN, signalement par le canal privé de GitHub), modèles d'issue (bug, demande de fonctionnalité ; issues vierges désactivées, failles redirigées vers le signalement privé) et modèle de PR reprenant les règles de `CONTRIBUTING.md`.
- `docs/CODE_SIGNING_POLICY.md` : politique de signature de code demandée par SignPath Foundation (ce qui est signé, rôles, confidentialité), en anglais, liée depuis le README. Elle précise que les installeurs ne sont pas signés pour l'instant.

## [0.2.0] - 2026-12-11

### Ajouté
- Bureau à distance intégré : quand aucun mot de passe n'est enregistré pour l'hôte, l'onglet le demande à la connexion (envoyé une seule fois au cœur, jamais enregistré). Auparavant, la connexion échouait avec un message parlant à tort de Linux et de FreeRDP, y compris sous Windows.
- « Nouvel hôte » : choix d'une clé du coffre et/ou d'un mot de passe directement pour l'hôte, sans créer d'identité ; import d'une clé depuis le formulaire. Les identités restent proposées pour partager des accès entre plusieurs hôtes (ADR-050).

### Modifié
- README illustré : captures d'écran du terminal, du carnet d'hôtes, du SFTP, des clés et de la vérification de clé d'hôte (`docs/images/`).
- `SECURITY.md` : versions prises en charge mises à jour (dernière version publiée et `main`), la mention « pas de version publiée » n'étant plus vraie depuis 0.2.0-2.
- README réécrit comme page de présentation pour les utilisateurs (fonctionnalités, installation et vérification des téléchargements, sécurité) ; les instructions de développement passent dans un nouveau `CONTRIBUTING.md`.
- Textes d'aide RDP du formulaire d'hôte et message `rdp.password_required` mis à jour : la session s'ouvre dans un onglet de Younji, seul le client FreeRDP (Linux) exige un mot de passe enregistré.
- Mises à jour : messages d'erreur précis à la place de « La mise à jour a échoué » : aucune version publiée (manifeste `latest.json` introuvable, par exemple quand la seule release est une pré-version), aucune mise à jour pour ce système, échec du téléchargement, échec ou annulation de l'installation. Le détail technique reste dans le journal local et n'est jamais affiché.

### Sécurité
- Une signature sans version, ou signée pour une autre version que celle annoncée par le manifeste, est désormais signalée comme « signature invalide » au lieu d'un échec générique.

### Notes
- Un coffre ou une sauvegarde dont un hôte porte une clé ou un mot de passe propres ne peut plus être ouvert par une version antérieure de Younji.

## [0.2.0-2] - 2026-12-11

### Corrigé
- Clé publique de mise à jour remplacée par celle de la paire de production (`12D3F3E3586D17B3`) : la pré-version 0.2.0-1, signée avec cette clé mais compilée avec l'ancienne, n'a pas été publiée (ADR-049).

### Sécurité
- Passage à Tauri 2.13 (gtk-rs 0.19, glib 0.22) : corrige l'avis RUSTSEC-2024-0429 / GHSA-wrw7-89jp-8q8g (comportement indéfini dans `glib::VariantStrIter`, code jamais appelé par Younji) et supprime `proc-macro-error`, non maintenue, dont l'exception cargo-deny (RUSTSEC-2024-0370) est retirée. Version minimale de Rust relevée à 1.94, exigée par les nouvelles versions de Tauri.

### Ajouté
- Publication signée des versions : un tag `v*` compile les installeurs sans secret, les signe dans un job isolé après approbation du porteur, vérifie chaque signature, produit `latest.json`, les empreintes SHA-256 et une attestation de provenance, puis crée une release GitHub en brouillon (ADR-048).
- Mises à jour intégrées configurées : clé publique de signature renseignée, et commande `npm run build:app:signed` pour produire des installeurs signés avec leurs fichiers `.sig` (ADR-047).
- Cadrage du projet : cahier des charges, feuille de route, architecture, règles de sécurité, journal des décisions, environnement de test.
- Configuration de Claude Code : instructions du projet, agents (sécurité, QA, documentation), commandes `/etape`, `/retour`, `/release` et `/revue-securite`.
- Choix du nom définitif du projet : **Vigie** (ADR-014), puis changement pour **Younji** (ADR-017), « Vigie » étant déjà une marque déposée pour des logiciels.
- Première version de l'application de bureau (Tauri 2 + React) pour Windows et Linux.
- Mise en page de base : barre latérale (Hôtes, Clés, Snippets, Tunnels, SFTP, Paramètres) et zone d'onglets. Seuls les Paramètres sont fonctionnels pour l'instant.
- Interface en français et en anglais : langue du système détectée au démarrage, changement de langue à chaud depuis les Paramètres.
- Thème clair ou sombre, qui suit le système par défaut et peut être forcé.
- Affichage du nom et de la version de l'application dans les Paramètres.
- Journaux de diagnostic dans le dossier de l'application, conservés 7 jours, sans aucune donnée sensible. Leur niveau de détail se règle avec la variable `YOUNJI_LOG`.
- Outillage de développement : une seule commande (`npm run check`) vérifie le formatage, le lint, les types et les tests ; `npm run audit` contrôle les vulnérabilités et les licences des dépendances.
- Intégration continue : vérifications à chaque push (tests, audit des dépendances, détection de secrets) et compilation à la demande des installeurs Windows (NSIS, MSI) et Linux (deb, AppImage), téléchargeables directement depuis la page du run, sans archive .zip.
- Mises à jour hebdomadaires des dépendances par Dependabot, avec un délai de 7 jours avant d'adopter une nouvelle version.
- Feuille de route : phase 2 « Younji, le client qui protège » (étapes 14 à 22), issue du tri de 36 idées d'audit, de durcissement et de confort (28 retenues).
- Dépôt public sous licence GPL-3.0 (fichier `LICENSE`), avec une politique de signalement des vulnérabilités (`SECURITY.md`) (ADR-016).
- Connexion SSH rapide : hôte, port, utilisateur, puis mot de passe ou clé privée (Ed25519, ECDSA, RSA, avec ou sans passphrase). La clé se choisit dans la boîte de dialogue de fichiers du système.
- Terminal complet dans chaque onglet (couleurs, Unicode, vim, htop, tmux), avec redimensionnement répercuté sur le serveur et historique de 10 000 lignes.
- Plusieurs sessions en onglets : ouvrir, fermer, renommer (double-clic ou F2), réordonner par glisser-déposer ou au clavier. Un onglet masqué garde son contenu.
- Recherche dans le terminal, copier/coller (Ctrl+Maj+C / Ctrl+Maj+V, Maj+Inser, menu du clic droit) et liens web ouverts par Ctrl+clic dans le navigateur.
- Raccourcis clavier en Ctrl+Maj, pour laisser au shell les siens (Ctrl+C, Ctrl+R, Ctrl+W…). Leur liste est affichée dans les Paramètres.
- Détection des coupures réseau : l'onglet passe à « déconnecté » et propose de se reconnecter, avec le formulaire pré-rempli (le mot de passe ou la passphrase est redemandé).
- L'interface reste réactive même quand le serveur envoie un très gros volume de texte (`cat` d'un gros fichier, `yes`).
- Terminal basé sur xterm.js 5.5 : la version 6 empêchait l'application de démarrer avec le durcissement `freezePrototype` (fenêtre blanche) ; un test le vérifie désormais (ADR-025).
- Tests d'intégration contre un vrai serveur OpenSSH, lancés en conteneur à chaque push et utilisables en local (`npm run test:integration`).
- Coffre chiffré : au premier lancement, création avec un mot de passe maître (12 caractères au moins), un indicateur de robustesse en direct et un avertissement clair : un mot de passe oublié ne peut pas être récupéré. Aux lancements suivants, l'application s'ouvre verrouillée.
- Verrouillage manuel (bouton de la barre latérale ou Ctrl+Maj+L) et automatique après une période d'inactivité réglable (1, 5, 10, 15, 30 ou 60 minutes ; 15 par défaut). La mise en veille de l'ordinateur compte comme de l'inactivité.
- Changement du mot de passe maître depuis les Paramètres.
- Carnet d'hôtes : nom, adresse, port, utilisateur, identité, groupe, étiquettes et notes. Classement par groupes, recherche instantanée, double-clic pour se connecter.
- Identités réutilisables (utilisateur, avec mot de passe, clé ou les deux), partagées entre plusieurs hôtes. Une connexion ou une reconnexion depuis le carnet ne redemande rien. Si l'identité a une clé et un mot de passe, la clé est essayée d'abord.
- Section Clés : import d'une clé privée existante dans le coffre (sa passphrase n'est demandée qu'une fois), renommage, copie de la clé publique.
- Gestion des clés d'hôte connues : liste et suppression après un avertissement. L'alerte de clé modifiée y mène directement.
- Taille de police du terminal réglable dans les Paramètres.
- Double authentification (2FA) : quand le serveur pose des questions (code de vérification TOTP, mot de passe PAM…), elles s'affichent dans une fenêtre dédiée de l'onglet. Les serveurs qui exigent plusieurs méthodes à la suite (clé puis code, mot de passe puis code) sont pris en charge. Pour un hôte du carnet « mot de passe + code », le mot de passe enregistré est envoyé automatiquement et seul le code est demandé (ADR-031).
- Connexion rapide : nouveau mode « Questions du serveur (2FA) », où rien n'est saisi d'avance.
- Générateur de clés SSH : Ed25519 (par défaut), ECDSA P-256, P-384 ou P-521, RSA 4096. La clé est créée directement dans le coffre (ADR-032).
- Export de la clé publique dans un fichier `.pub`, à l'emplacement choisi dans la boîte de dialogue du système.
- Déploiement d'une clé sur un hôte du carnet : la clé publique est ajoutée à `~/.ssh/authorized_keys`, sans doublon si on recommence, avec des permissions restrictives (700 pour `~/.ssh`, 600 pour le fichier). Serveurs Unix uniquement (ADR-033).
- Explorateur SFTP sur la connexion d'une session de terminal ouverte, sans nouvelle authentification (ADR-034) :
  - panneau latéral à côté du terminal (bouton ou Ctrl+Maj+E), qui suit les `cd` du shell. Si le shell n'annonce pas son dossier, le bouton « Activer le suivi » insère dans le terminal une courte commande pour bash ou zsh, à relire puis valider par Entrée ;
  - onglet double panneau, dossier local à gauche et serveur à droite, avec glisser-déposer entre les deux ;
  - opérations sur le serveur : naviguer, créer un dossier, renommer, supprimer (avec confirmation), modifier les droits (chmod), envoyer et télécharger des fichiers ou des dossiers entiers ;
  - file de transferts avec progression, annulation et bilan ; quand un élément existe déjà, Younji demande s'il faut écraser, ignorer ou garder les deux, avec « appliquer aux suivants » ;
  - ouverture d'un fichier distant dans un éditeur de texte local (Bloc-notes sous Windows), renvoyé automatiquement au serveur à chaque enregistrement. Si le fichier a été modifié sur le serveur entre-temps, rien n'est écrasé sans votre accord.
- Écran partagé : un onglet de terminal se découpe à droite (Ctrl+Maj+D) ou en bas (Ctrl+Maj+O), jusqu'à 8 panneaux, chacun avec sa propre connexion (ADR-035) :
  - séparateurs redimensionnables à la souris ou au clavier ;
  - passage au panneau voisin par Ctrl+Maj+flèches, fermeture d'un panneau par Ctrl+Maj+X ou son bouton ✕ ;
  - le nom du serveur s'affiche en tête de chaque panneau ;
  - un nouveau panneau ouvert depuis un hôte du carnet se connecte seul ; depuis une connexion rapide, le mot de passe est redemandé.
- Diffusion de la saisie : ce que vous tapez part en même temps vers plusieurs sessions choisies, dans n'importe quel onglet (Ctrl+Maj+I ou l'icône antenne). Bandeau rouge en haut de la fenêtre, bordure rouge sur chaque session concernée, arrêt en un clic ou par Ctrl+Maj+I (ADR-036).
- Snippets : bibliothèque de commandes réutilisables enregistrée dans le coffre, avec recherche, création, modification et suppression. Les variables `{{nom}}` sont demandées au moment de l'envoi, avec un aperçu de la commande finale. Envoi vers la session active ou plusieurs sessions cochées, par Ctrl+Maj+S ou la barre d'outils du terminal, en « Insérer » (sans Entrée) ou « Exécuter » (ADR-037).
- Terminal local : nouvelle section « Terminal local » de la barre latérale, qui liste les shells installés sur le poste et les ouvre dans un onglet, dans votre dossier personnel (ADR-039) :
  - sous Windows : Windows PowerShell, PowerShell 7, Invite de commandes et chaque distribution WSL, détectées automatiquement ;
  - sous Linux : les shells de `/etc/shells` (bash, zsh, fish…), votre shell par défaut en premier ;
  - couleurs, redimensionnement, applications plein écran (vim, htop), recherche, copier/coller et écran partagé fonctionnent comme dans un terminal SSH ; quand le shell se termine, « Relancer » le rouvre.
- Bureau à distance (RDP) : un hôte du carnet peut être de type RDP, avec son domaine Windows et sa résolution (plein écran ou largeur × hauteur). Double-clic ou « Ouvrir en RDP » le lance dans le client du système avec l'identité de l'hôte, sans ressaisir le mot de passe (ADR-040) :
  - sous Windows : Connexion Bureau à distance (mstsc). Si vous avez déjà enregistré un identifiant Windows pour ce serveur, il est utilisé tel quel et Younji vous le signale ;
  - sous Linux : FreeRDP 3 (`xfreerdp3`, paquet `freerdp3-x11`), qui doit être installé ; l'identité de l'hôte doit alors contenir un mot de passe.
- Import de `~/.ssh/config` depuis le carnet (« Importer ~/.ssh/config » ou « Autre fichier… ») : les fichiers inclus (`Include`, avec jokers) sont suivis et les réglages communs (`Host *`, `Host lab-*`) appliqués comme le fait OpenSSH. Un aperçu liste les hôtes à cocher, avec un avertissement quand un réglage n'est pas repris (rebond `ProxyJump`, redirections, clé à importer à part), et les entrées ignorées avec leur raison. Les hôtes déjà présents dans le carnet sont décochés. Les hôtes importés rejoignent le groupe « Import OpenSSH » (ADR-041).
- Import d'un fichier `known_hosts` depuis Clés > Clés d'hôte connues : aperçu des clés ajoutées, des doublons et des lignes refusées avec leur raison. Les lignes à nom haché (`|1|…`) sont refusées : Younji ne s'en sert pas pour reconnaître un serveur.
- Sauvegarde chiffrée du coffre (Paramètres > Sauvegarde) : export protégé par une phrase de passe distincte du mot de passe maître, puis import sur le même poste ou sur un autre, en « Fusionner » (ajoute ce qui manque, sans rien écraser) ou « Remplacer » (restauration complète, après confirmation) (ADR-041).
- Déverrouillage par le système, en option (Paramètres > Sécurité) : une fois activé avec le mot de passe maître, un bouton de l'écran de déverrouillage ouvre le coffre avec Windows Hello (PIN, empreinte, visage) sous Windows, ou le trousseau du système (GNOME Keyring, KWallet) sous Linux. Le mot de passe maître reste toujours utilisable, et changer de mot de passe désactive l'option (ADR-042).
- Clés de sécurité FIDO2 (YubiKey…) : une identité peut utiliser une clé `sk-ssh-ed25519` ou `sk-ecdsa` détenue par l'agent OpenSSH (service « OpenSSH Authentication Agent » sous Windows, `ssh-agent` sous Linux). La clé se crée avec `ssh-keygen -t ed25519-sk`, s'ajoute à l'agent avec `ssh-add`, puis se choisit dans l'identité. À la connexion, l'onglet affiche « Touchez votre clé de sécurité » ; un mot de passe enregistré dans l'identité sert de repli (ADR-043).
- Bureau à distance intégré (RDP, moteur IronRDP) : un double-clic sur un hôte RDP ouvre le bureau Windows dans un onglet de Younji, avec le mot de passe de l'identité de l'hôte, sans ressaisie (ADR-044) :
  - clavier envoyé par position des touches, pour que l'AZERTY (ou toute autre disposition) se comporte comme un clavier branché au serveur ; disposition choisie dans Paramètres › RDP (automatique d'après la langue du système, ou l'une des 14 proposées) ;
  - souris, molette, bouton « Ctrl+Alt+Suppr », bureau redimensionné avec l'onglet ;
  - copier-coller de texte dans les deux sens, à activer dans Paramètres › RDP (désactivé par défaut, ADR-046) ;
  - l'identité de l'hôte doit contenir un mot de passe ; le client RDP du système (mstsc, FreeRDP) reste disponible par le bouton « Ouvrir avec le client du système » du carnet.
- Liste des certificats RDP acceptés dans Clés › Certificats RDP acceptés, avec suppression après avertissement.
- Mises à jour intégrées (Paramètres › Mises à jour) : « Rechercher une mise à jour » vérifie si une nouvelle version est publiée, affiche ses notes, puis la télécharge, l'installe et redémarre Younji (ADR-045). La vérification n'a lieu que sur clic, jamais au démarrage. Tant que la clé de signature du projet n'est pas générée, la section indique que les mises à jour ne sont pas encore configurées et aucune requête n'est envoyée.

### Retiré
- Tunnels SSH (étape 6, TUN-01 à TUN-03) : fonction retirée du périmètre, jugée non nécessaire pour le début du projet (ADR-038). La section « Tunnels » de la barre latérale, qui n'affichait qu'un emplacement réservé, est supprimée.

### Modifié
- Toute l'application, connexion rapide comprise, n'est accessible qu'après le déverrouillage du coffre.
- Verrouiller l'application, ou recharger l'interface, ferme toutes les sessions SSH et efface le contenu des terminaux (ADR-026).
- Les clés d'hôte acceptées sont désormais conservées dans le coffre, et non plus dans un fichier `known_hosts` en clair. Celles déjà acceptées sont reprises automatiquement à la création du coffre (ADR-027).
- Les préférences (langue, thème, police) sont enregistrées par l'application dans un fichier `settings.json` ; les réglages déjà faits sont repris automatiquement.
- Une identité avec une clé seule, refusée par le serveur, peut désormais aboutir aux questions du serveur (mot de passe, code), comme avec OpenSSH.
- Le temps passé à répondre aux questions du serveur n'est plus compté dans le délai réseau de la connexion ; chaque demande laisse 2 minutes pour répondre.
- Fermer un onglet de terminal ferme aussi les onglets SFTP qui utilisent sa connexion ; verrouiller l'application arrête aussi les transferts et les éditions en cours.
- Un coffre enregistré par cette version ne peut plus être ouvert par une version plus ancienne de Younji, qui le refuse sans rien perdre (ADR-037).
- Verrouiller l'application, ou recharger l'interface, ferme aussi les terminaux locaux et arrête les programmes qui y tournent.
- Verrouiller l'application, la recharger ou la fermer ferme aussi les fenêtres RDP ouvertes depuis Younji.
- Changer le mot de passe maître désactive le déverrouillage par le système, qu'il faut réactiver.
- Un hôte RDP s'ouvre désormais dans un onglet de Younji (RDP intégré) au lieu du client du système.
- Verrouiller l'application, la recharger ou la fermer ferme aussi les sessions RDP intégrées.
- Une sauvegarde chiffrée du coffre contient aussi les certificats RDP acceptés ; « Fusionner » n'en remplace aucun.

### Corrigé
- Un coffre enregistré par une version de test de l'étape 6 (tunnels, retirée) était refusé à l'ouverture avec « Mot de passe incorrect ou coffre endommagé ». Le champ `tunnels` est désormais accepté puis oublié ; il disparaît à la prochaine sauvegarde du coffre. Tout autre champ inconnu reste refusé.
- Les lettres accentuées tapées au clavier n'apparaissaient pas sur un serveur sans locale (bash en locale « C ») : Younji propose désormais `LANG=C.UTF-8` et `LC_CTYPE=C.UTF-8` à l'ouverture du shell, comme OpenSSH envoie `LANG LC_*` ; `LC_CTYPE` reste efficace quand le serveur réécrit `LANG=C` (conteneurs Proxmox).
- Un panneau non connecté peut être fermé (bouton ✕ toujours visible sur un onglet découpé).
- Le menu contextuel natif de la WebView (dont « Recharger », qui fermait toutes les sessions) est bloqué hors des champs de saisie.

### Sécurité
- Le client SSH refuse tout canal que le serveur tente d'ouvrir vers le poste (redirections, X11, transfert d'agent, nouveau shell) ; la bibliothèque SSH les acceptait par défaut.
- Configuration Tauri durcie : politique de sécurité du contenu (CSP) stricte, aucun contenu distant, pas d'API Tauri globale exposée à l'interface, prototypes JavaScript gelés.
- Chaque commande du cœur doit être autorisée explicitement pour la fenêtre (capabilities) ; les appels de l'interface passent en plus par une iframe d'isolation qui filtre les commandes (ADR-015).
- La fenêtre ne peut afficher que le contenu de l'application : la navigation vers une autre adresse et l'ouverture de nouvelles fenêtres sont refusées.
- Tests automatiques qui échouent si la configuration de sécurité est affaiblie.
- L'inspecteur web (clic droit → Inspecter) n'existe qu'en mode développement ; un test garantit que la version publiée ne l'embarque pas.
- Vérification des clés d'hôte SSH : à la première connexion, l'empreinte `SHA256:…` est affichée et doit être acceptée. Si la clé d'un serveur connu change, même pour un autre type de clé, la connexion est bloquée avec une alerte, sans moyen de passer outre. Les clés acceptées sont conservées dans un fichier `known_hosts` propre à Younji (ADR-023).
- Algorithmes SSH modernes uniquement : échange de clés hybride post-quantique en priorité, ni SHA-1, ni CBC, ni compression (ADR-019).
- Les mots de passe et passphrases ne sont transmis qu'une fois au cœur de l'application, détruits dès la fin de l'authentification (une copie interne à la bibliothèque SSH ne peut pas être effacée, limite documentée), et jamais renvoyés à l'interface ni écrits dans les journaux. L'interface ne connaît jamais le chemin ni le contenu de la clé privée (ADR-020, ADR-021).
- Collage protégé : un texte de plusieurs lignes ou contenant des caractères invisibles demande une confirmation avec aperçu, et ne peut pas sortir du mode « collage » du shell.
- Le serveur ne peut pas lire le presse-papiers par une séquence d'échappement. Un lien dont le texte affiché peut différer de l'adresse réelle demande une confirmation qui montre cette adresse ; seuls les liens `http` et `https` s'ouvrent (ADR-022).
- Les messages d'accueil du serveur sont affichés comme du texte simple, sans séquences d'échappement, et leur taille est limitée.
- La CSP admet désormais les balises de style intégrées dont le terminal a besoin, sans autoriser les attributs de style ni aucune source distante (ADR-018).
- Recharger l'interface ferme proprement les sessions ouvertes ; F5 et Ctrl+R sont désactivés hors du terminal pour éviter une fermeture accidentelle.
- Coffre chiffré par Argon2id et XChaCha20-Poly1305 : le fichier ne contient aucune donnée lisible et toute modification est détectée. Un mauvais mot de passe et un fichier abîmé donnent le même message, sans indice sur la cause (ADR-005).
- Après 3 mots de passe maître erronés, chaque nouvel essai est ralenti, jusqu'à 30 secondes, y compris la vérification du mot de passe actuel lors d'un changement (ADR-028).
- Le verrouillage automatique est décidé par le cœur de l'application, pas par l'interface. Son délai est stocké dans le coffre : il ne peut pas être modifié en dehors de l'application (ADR-028).
- La robustesse du mot de passe maître est vérifiée par le cœur de l'application, pas seulement par l'indicateur affiché (ADR-029).
- Les mots de passe des identités et les clés privées ne sont jamais renvoyés à l'interface : seules la présence d'un mot de passe, la clé publique et l'empreinte sont affichées (ADR-030).
- Les clés d'hôte, chiffrées et authentifiées dans le coffre, ne peuvent plus être lues ni falsifiées par un autre logiciel (ADR-027).
- Après un changement de mot de passe maître, la copie de sauvegarde du coffre est remplacée par une copie du nouveau coffre, ou supprimée : l'ancien mot de passe n'ouvre plus aucune copie gérée par Younji.
- Le coffre est écrit de façon à ne jamais être laissé à moitié écrit, avec une copie de sauvegarde de la version précédente ; sa création n'écrase jamais un coffre existant ni une copie de sauvegarde restée seule.
- Questions du serveur affichées comme du texte simple, débarrassées des caractères de contrôle et invisibles, et limitées en taille et en nombre. La fenêtre rappelle quel serveur les pose et que Younji ne demande jamais le mot de passe maître à cet endroit (protection contre l'hameçonnage).
- Le mot de passe enregistré n'est envoyé automatiquement qu'à une question « Password » / « Mot de passe » exacte et masquée, une seule fois : jamais à une question comme « New password ». Les codes saisis ne sont ni conservés, ni journalisés, ni renvoyés à l'interface.
- Les clés générées utilisent l'aléa du système et ne quittent jamais le coffre : aucun export de la clé privée. L'export de la clé publique impose l'extension `.pub` et n'écrase jamais un fichier sans confirmation, pour ne pas remplacer par erreur une clé privée voisine.
- Le déploiement de clé n'insère jamais la clé dans une commande exécutée sur le serveur : elle est transmise séparément, ce qui empêche toute injection. Il passe par les mêmes vérifications qu'une connexion (clé d'hôte, 2FA) et s'interrompt au verrouillage.
- Un serveur SFTP malveillant ne peut pas écrire en dehors du dossier local choisi : les noms dangereux (`../`, `C:\…`, `CON`, `nul.txt`, `fichier:flux`, caractères invisibles ou qui inversent le sens du texte…) sont refusés, jamais corrigés, et comptés dans le bilan du transfert. Ces noms sont signalés dans la liste des fichiers.
- Les liens symboliques ne sont pas suivis lors d'un transfert de dossier, et un lien piégé déposé dans le dossier de destination ne peut pas détourner l'écriture.
- Un fichier n'est jamais écrasé sans que vous l'ayez demandé, et un transfert annulé ne laisse pas de fichier à moitié copié sur votre ordinateur.
- Younji ne peut lire et écrire que dans les dossiers locaux que vous avez choisis dans la boîte de dialogue du système, et l'interface ne connaît jamais leur chemin. La racine d'un disque, le dossier personnel entier, `~/.ssh` et les dossiers de Younji sont refusés. Le panneau local ne permet ni de supprimer ni de renommer des fichiers (ADR-034).
- Un fichier distant ouvert pour être modifié s'ouvre toujours dans un éditeur de texte, jamais dans le programme associé à son extension : un `.bat` ou un `.js` n'est pas exécuté. Sa copie locale n'est lisible que par vous et elle est supprimée à la fin de l'édition, de la session ou au verrouillage.
- Sous Windows, les fichiers téléchargés sont marqués comme venant d'Internet : SmartScreen et le mode protégé d'Office s'appliquent. Sous Linux, ils ne sont lisibles que par vous.
- Un serveur qui renvoie des listes de fichiers démesurées ou des arborescences trop profondes ne peut pas saturer la mémoire ni figer l'application.
- Les fichiers glissés depuis le bureau ou l'explorateur du système dans la fenêtre sont ignorés.
- Les journaux ne contiennent aucun nom ni contenu de fichier transféré.
- La diffusion de la saisie ne s'active qu'après avoir coché les sessions visées dans une liste qui montre le nom et l'adresse de chaque serveur (seule la session active est cochée d'office). Elle n'est jamais mémorisée, s'arrête au verrouillage, et une session déconnectée en sort définitivement, même après reconnexion.
- Pendant la diffusion, un collage demande toujours confirmation, même sur une seule ligne, et rappelle les serveurs visés. Seules vos frappes sont diffusées : un serveur ne peut pas faire écrire son terminal dans les autres sessions.
- Les snippets restent chiffrés dans le coffre. Leur contenu (hormis retours à la ligne et tabulations) et les valeurs des variables ne peuvent contenir ni caractère de contrôle ni caractère invisible (par exemple ceux qui inversent le sens du texte), pour qu'aucune commande cachée ne parte vers le serveur. Un snippet n'est exécuté que sur demande explicite, après aperçu, et seulement dans les sessions cochées.
- Le terminal local ne peut lancer que les shells détectés par Younji : aucun champ ne permet de choisir un autre programme, et une variable `SHELL` modifiée ne fait pas lancer un programme absent de `/etc/shells`. Il n'est accessible qu'avec le coffre déverrouillé ; fermer un onglet ou verrouiller arrête le shell, même s'il ignore le signal de fin habituel. Rien de ce qui s'y tape ou s'y affiche n'est écrit dans les journaux. Un programme que vous laissez tourner en arrière-plan (`commande &`) peut survivre à la fermeture du shell, comme dans un terminal classique.
- RDP : le mot de passe n'apparaît jamais dans la liste des processus ni dans un fichier. Sous Windows, il passe par un identifiant temporaire du gestionnaire d'identifiants, que les autres programmes ne peuvent pas relire, jamais écrit sur disque, et supprimé dès la fermeture de la fenêtre RDP ou au plus tard 60 secondes après son ouverture (puis à nouveau au démarrage suivant si Younji a été arrêté brutalement). Sous Linux, il est transmis à FreeRDP par un canal privé, jamais en argument. Si vous mettez plus de 60 secondes à accepter le certificat d'un nouveau serveur, mstsc vous redemandera le mot de passe.
- RDP sous Linux : le certificat d'un serveur est mémorisé à la première connexion ; s'il change ensuite, la connexion est refusée sans question, comme pour les clés d'hôte SSH.
- Les réglages d'un hôte RDP (adresse, utilisateur, domaine) sont contrôlés pour qu'aucune option ou instruction cachée ne puisse être glissée au client RDP. Seul le presse-papiers est partagé avec le serveur : ni disques, ni imprimantes, ni cartes à puce.
- Un hôte RDP ne peut jamais être utilisé pour une connexion SSH ni pour déployer une clé.
- L'import de `~/.ssh/config` ne lit jamais vos clés privées : les fichiers `IdentityFile` sont seulement signalés, à importer vous-même dans Clés. Les blocs `Match` ne sont pas interprétés. Chaque hôte importé est contrôlé comme une saisie manuelle, et des fichiers inclus trop nombreux, trop gros ou en boucle sont ignorés et signalés.
- L'import d'un `known_hosts` n'ajoute jamais une autre clé pour un serveur déjà connu : la ligne est refusée et signalée comme conflit. Les lignes `@cert-authority` et les motifs (`*.lab`) sont ignorés.
- La phrase de passe d'une sauvegarde doit être aussi robuste que le mot de passe maître et différente de lui. Chaque export compte comme un essai de mot de passe : plusieurs exports d'affilée sont ralentis, comme le déverrouillage.
- Une sauvegarde est chiffrée et authentifiée comme le coffre, avec sa propre clé : un seul octet modifié la fait refuser, et une mauvaise phrase de passe donne le même message qu'un fichier abîmé. Son contenu est revérifié entièrement à l'import, empreintes des clés comprises ; un fichier invalide est refusé en bloc, sans rien modifier.
- « Remplacer » restaure aussi les clés d'hôte de la sauvegarde telles quelles : à réserver à vos propres sauvegardes. « Fusionner » applique la même règle de conflit que l'import de `known_hosts`.
- Le délai de verrouillage automatique enregistré dans le coffre ou dans une sauvegarde est revérifié à l'ouverture : un fichier qui tenterait de désactiver le verrouillage est refusé.
- Younji ne lit que des fichiers ordinaires lors d'un import (ni périphérique ni tube), et toujours en quantité limitée.
- Déverrouillage par le système : la clé du coffre n'est jamais confiée telle quelle au système. Elle est chiffrée par une clé que seul le système sait reconstituer (signature Windows Hello, liée au TPM, ou secret du trousseau) : le fichier de déverrouillage copié seul, ou vers un autre compte ou un autre ordinateur, ne sert à rien. L'option est désactivée par défaut, ne se déclenche jamais seule et exige le mot de passe maître pour être activée. Un fichier de déverrouillage périmé ou modifié est supprimé, et un déverrouillage par le système n'efface pas le ralentissement dû aux mots de passe erronés.
- Sous Linux, tout programme de votre session peut lire le trousseau une fois celui-ci ouvert : n'activez le déverrouillage par le système que si ce compromis vous convient. Sous Windows, chaque déverrouillage demande votre geste Windows Hello.
- L'agent OpenSSH n'est utilisé que pour les clés de sécurité FIDO2 : ses autres clés ne sont ni affichées ni utilisées, et Younji exige la clé exacte choisie dans l'identité. Aucun transfert d'agent vers le serveur. Sous Linux, l'agent doit vous appartenir ; les noms de clés renvoyés par l'agent sont nettoyés avant affichage.
- RDP intégré : le certificat d'un serveur est vérifié comme une clé d'hôte SSH. À la première connexion, son empreinte SHA-256 s'affiche et doit être acceptée ; s'il change ensuite, la connexion est refusée sans moyen de passer outre, jusqu'à ce que vous supprimiez l'ancien certificat dans Clés. Les certificats acceptés sont gardés dans le coffre chiffré. Le mot de passe n'est envoyé au serveur qu'après cette vérification.
- RDP intégré : le serveur doit prouver qu'il détient la clé du certificat présenté (signatures TLS vérifiées) ; un attaquant qui rejouerait le vrai certificat sans sa clé est refusé. Aucune clé de session TLS n'est jamais écrite dans un fichier, même si la variable `SSLKEYLOGFILE` est définie.
- RDP intégré : l'authentification au niveau du réseau (NLA) est obligatoire ; un serveur qui ne la propose pas est refusé. Aucune autre connexion n'est ouverte (pas de Kerberos, de passerelle ni d'UDP), et une redirection vers un autre serveur est refusée.
- RDP intégré : le décodage des données du serveur tourne dans un programme séparé (`younji-rdp`), qui n'a accès ni au coffre ni aux variables d'environnement de votre session ; une faille dans ce décodage y reste confinée. Le mot de passe lui est transmis par un canal privé, jamais en argument. Un serveur qui envoie des images en rafale ne peut pas faire grossir la mémoire de Younji sans limite.
- RDP intégré : seul le texte du presse-papiers peut être partagé (1 Mio au plus), aucun disque, imprimante, carte à puce ni son. Le partage est désactivé par défaut, car un serveur pourrait sinon écrire dans votre presse-papiers une commande piégée que vous colleriez ensuite ailleurs ; une fois activé, votre texte n'est proposé au serveur que lorsque vous revenez sur l'onglet RDP (ADR-046).
- Mises à jour : un paquet n'est installé que s'il est signé par la clé du projet ; une signature absente ou invalide, ou une version plus ancienne, est refusée. Le téléchargement passe uniquement par HTTPS depuis les publications GitHub du projet et sa taille est limitée. Avant l'installation, les sessions sont fermées et le coffre verrouillé.
