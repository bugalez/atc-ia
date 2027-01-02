# Contrôleur aérien IA pour X-Plane (Rust)

Version **3.7.1**. Pour savoir ce qui a changé entre les versions, lis `HISTORIQUE.md`. La version s'affiche aussi au démarrage et en haut de la page.

**Ubuntu (Linux)** : `bash installer_ubuntu.sh` dans le dossier atc-ia, puis `./lancer_ubuntu.sh`. Les voix sont des voix d'IA Piper, installées au premier lancement (≈ 150 Mo). Détails dans le guide PDF, section 17.

**La page (3.6.0)** : quatre onglets en icônes, Radio, Roulage, Instructeur et la roue crantée de la Configuration. La **Configuration** commence par l'essentiel (vol, langue du contrôle, prénoms du copilote et du chef de cabine, « Qui est avec moi dans le cockpit ») ; tout le reste est dans **Réglages avancés**, en sections repliables (« Configuration → Micro » veut dire : Réglages avancés, section Micro). Dans l'onglet **Radio**, choisis à qui tu écris (Radio, Marcel, Instructeur) : les réponses prêtes s'adaptent, et le bouton **Interphone** te fait parler au copilote seul. Le bouton **Cabine** (3.6.8) te fait parler directement aux PNC. Dès l'autorisation de roulage, le **GPS de roulage** prend le centre de l'onglet Radio (messages en bandeau) ; il repart une fois aligné ou au poste, et le bouton **Messages / Au centre** bascule à la main. Le panneau **Fréquences** ne montre que ce qu'on aurait en vrai (aéroport où tu es, fréquence en cours et suivante, destination à l'approche) ; coche **Toutes** pour tout voir. Si l'avion n'est pas à l'aéroport de départ du plan, un avertissement te propose d'inverser le plan ou d'importer SimBrief.

Un contrôleur aérien qui suit ton avion dans X-Plane 11/12 et te répond à la radio grâce à une IA.

- **Liaison X-Plane sans plugin** : lecture de la position, de la vitesse, de COM1, du transpondeur… par le réseau UDP natif de X-Plane.
- **Données réelles** : pistes et fréquences lues dans les fichiers `apt.dat` de ton X-Plane, METAR réel, plan de vol SimBrief en option.
- **Positions ATC** : Prévol, Sol, Tour, Départ, Approche, Contrôle et ATIS, choisies d'après la fréquence réglée sur COM1.
- **Incidents** : chaque faute est mémorisée et transmise à tous les contrôleurs, qui doivent la régulariser avant toute autre chose (dégager la piste, revenir au point d'arrêt…) et donner la suite (compte rendu). L'instructeur t'explique la faute sur le moment.
- **Surveillance par règles** (sans IA) : roulage sans autorisation, incursion de piste, décollage non autorisé, écart ou dépassement d'altitude, mauvais code transpondeur, transferts de fréquence après le décollage et à l'arrivée, atterrissage sans autorisation.
- **IA** : vérifie tes collationnements et parle en phraséologie française (ou anglaise OACI). Fonctionne avec Claude, DeepSeek (ou toute API au format OpenAI), Ollama (local, gratuit), ou en mode `mock` pour tester sans IA.
- **Voix** : **voix VoiceStudio** (voix clonées, générées sur ton PC, 3.6.3), voix Windows (Paul, Julie, Hortense, David, Mark…) ou **voix Piper** (gratuites, sur ton PC). L'ATC parle avec un **effet radio**, avec une voix différente par position (Prévol, Sol, Tour…). L'instructeur parle avec une voix claire, distincte de celle de l'ATC.
- **Instructeur** : corrige ta phraséologie, répond à tes questions en vol avec les données réelles de l'avion, contrôle la stabilisation de l'approche à 1000 et 500 ft, juge le toucher et fait un débriefing après l'atterrissage.
- **Consommation** : environ 6 Mo de mémoire.

### Parler au micro

Dans **Configuration → Micro** :
1. Coche **Parler au micro**.
2. Choisis la **reconnaissance vocale** :
   - **DeepSeek, en ligne** (conseillé) : utilise ta clé DeepSeek (fournisseur DeepSeek dans « Intelligence artificielle »). Rien à installer, rapide, ne charge pas ton PC. Coût : environ 0,1 $ par heure de parole ;
   - **Whisper local** : tout se passe sur ton PC, sans Internet. Clique sur **Installer Whisper** (moteur ≈ 8 Mo + modèle). Il demande un processeur récent (avec AVX2) : sur un ancien processeur, il est trop lent pendant que X-Plane tourne.
3. Choisis une **touche d'alternat** et/ou clique sur **Détecter** puis appuie sur le bouton de ton joystick.
4. **Enregistrer et appliquer**.

En vol, **maintiens l'alternat pendant que tu parles**, puis relâche : la phrase reconnue s'affiche dans l'onglet Radio et part à l'ATC. Commence par « **Instructeur, …** » pour parler à l'instructeur. Il y a aussi un bouton « Maintenir pour parler » sur la page. Le micro utilisé est celui du PC où tourne le programme.

Le **deuxième alternat** (« Touche pour parler à l'instructeur » et « Bouton du joystick pour l'instructeur », ou le bouton **🎓 Instructeur**) est l'**interphone de bord** : ce que tu dis avec ne part jamais au contrôle. Il trie tout seul :
- au **copilote** : les ordres et les annonces (« occupe-toi de la radio », « appelle le Départ », « stop », « gear up », « AP activé », « trois vertes »), même sans dire « Copilote » ;
- à l'**instructeur** : les questions et demandes d'explication (« on fait quoi ? », « pourquoi… », « qu'est-ce que je réponds ? ») ;
- « Copilote, … » ou « Instructeur, … » au début choisit le destinataire.

**Interphone (3.7.0)** : tout ce que tu dis à l'interphone va au copilote, questions comprises (« est-ce que tu peux t'occuper de la radio ? »). Pour parler à l'instructeur, commence par « **Instructeur,** … », quelle que soit la touche ; « Cabine, … » reste pour les PNC et « ? » écrit sur la page pour l'instructeur.

**X-Plane 12 (3.7.0)** : ATC IA marche avec X-Plane 11 et X-Plane 12. Dans Configuration, la carte **Simulateur** liste les X-Plane trouvés sur l'ordinateur : choisis-en un, « Enregistrer et appliquer », puis relance X-Plane. Il faut **FlyWithLua pour X-Plane 12** dans `X-Plane 12/Resources/plugins` (ATC IA y dépose ses scripts), les **données Navigraph pour X-Plane 12** (Navigraph Hub) et des plugins en version X-Plane 12. Baisse le volume de l'ATC de X-Plane 12 (Réglages → Son) pour ne pas avoir deux contrôleurs. Les aéroports de X-Plane 12 ont leur propre cache.

**Voix de l'instructeur (3.7.1)** : si tu ne l'entends pas, regarde la console au démarrage (ligne « [Voix] ») : elle dit si Piper ou sa voix manque. Tu peux aussi lui donner une voix VoiceStudio : dans `config.yaml` (dossier de données), section `voice` → `voicestudio`, ajoute `instructor: ATC_FR_Approche` (ou une autre voix de VoiceStudio), puis relance ATC IA.

**Réglages avancés (3.7.0)** : une case **« Chercher un réglage »** en haut n'affiche que les parties qui contiennent le mot (micro, dossier, SimBrief…) ; une seule partie s'ouvre à la fois.

Sur l'alternat radio, une phrase de bord dite par erreur (« appelle le contrôle pour la montée », « occupe-toi des feux ») n'est pas transmise : elle est redirigée vers l'interphone.

Pendant que tu parles, **Émettre s'entoure d'un halo vert** (violet quand tu parles à l'instructeur) qui grossit avec ta voix : s'il ne bouge pas, le micro ne capte rien (vérifie le micro par défaut de Windows).

La reconnaissance déforme parfois les mots : l'indicatif, les codes OACI (« Clax » → KLAX), « IFR », « Prévol » et « clairance » sont corrigés automatiquement, et le journal affiche « entendu … » quand c'est le cas. Pour les mots qu'elle comprend mal chez toi, ajoute tes corrections dans **Mes corrections** (une par ligne : `Taichi = Tahiti`). Avec **Vérifier avant d'émettre**, la phrase comprise s'affiche dans la zone de saisie : tu la corriges si besoin puis tu appuies sur Émettre.

Confidentialité : le son n'est enregistré que pendant l'appui sur l'alternat, et il n'est jamais écrit sur le disque. Avec DeepSeek, chaque phrase est envoyée en https à DeepSeek pour être transcrite ; avec Whisper local, elle ne quitte pas ton PC (le serveur Whisper n'écoute que sur 127.0.0.1, inaccessible depuis le réseau).

---

## Le deuxième écran (page de contrôle)

Au lancement, le programme ouvre une page dans ton navigateur, à l'adresse `http://127.0.0.1:8080`. Si ce port est déjà pris (par Docker, par exemple), le programme prend automatiquement le suivant (8081, 8082…) et l'indique dans la console. Tu peux aussi l'ouvrir sur une **tablette ou un téléphone** connecté au même Wi-Fi : l'adresse s'affiche dans la console, sous la forme `http://192.168.x.x:8080/?t=code`.

- **Radio** : les messages ATC, les tiens, les alertes radar et les remarques de l'instructeur. Tu y trouves des boutons de fréquences (un clic règle COM1 dans X-Plane), tes autorisations en cours, ton transpondeur (en rouge s'il ne correspond pas au code assigné) et des **phrases rapides** adaptées à la position appelée. Elles se placent dans la zone de saisie : à toi de les vérifier avant d'émettre.
- **Instructeur** : tes questions, des questions rapides, ta Vapp, le débriefing.
- **Configuration** : indicatif, plan de vol, import SimBrief en un clic, choix de l'IA et de la clé, langue, voix, instructeur, dossier X-Plane. **Enregistrer et appliquer** redémarre la session avec les nouveaux réglages : plus besoin de toucher au fichier YAML.

### Sécurité

- **Code d'accès** : la page est protégée par un code (8 caractères), créé au premier lancement et affiché **seulement dans la console**. Il est retenu par ton navigateur, donc à taper une seule fois par appareil. Sans lui, la page et toutes ses fonctions sont refusées.
- **Protection contre les sites malveillants** : un site web ouvert dans ton navigateur ne peut pas piloter le programme à ta place. Le cookie est réservé à la page (SameSite=Strict), les requêtes venant d'un autre nom de domaine sont refusées (protection DNS rebinding), et la page interdit les scripts extérieurs (Content-Security-Policy).
- **Ta clé API n'est jamais renvoyée à la page.** Elle n'est envoyée qu'en **https** : le programme refuse toute adresse d'API non chiffrée, sauf sur ton propre PC (Ollama, LM Studio).
- **Le code d'accès et les réglages réseau** ne se modifient pas depuis la page, seulement dans `config.yaml`.
- **Les données reçues** (réponses de l'IA, METAR, SimBrief) sont affichées comme du texte brut : elles ne peuvent pas injecter de code dans la page.
- **Seul X-Plane peut envoyer des données de vol** : les paquets réseau qui viennent d'une autre machine sont ignorés.
- **Téléchargements Piper** : https uniquement, vers une liste fermée de sites (GitHub, Hugging Face), avec une taille maximale. Les archives sont décompressées en refusant tout chemin qui sortirait du dossier prévu et tout lien symbolique (protection « zip slip »). Seules les voix du catalogue peuvent être demandées.
- **Voix** : le texte est transmis à PowerShell et à Piper par leur entrée standard, jamais sur une ligne de commande, donc aucune injection de commande n'est possible.
- **Fichiers .fms** : seul un nom de fichier du dossier `Output/FMS plans` est accepté, sans chemin.
- **Bibliothèques** : vérifiées avec `cargo audit` contre la base RustSec : aucune faille connue.

À savoir :
- La clé API est enregistrée **en clair** dans `config.yaml`. Ne partage pas ce fichier.
- Sur le Wi-Fi, la page circule en http, sans chiffrement : c'est acceptable chez toi, mais évite les réseaux publics. Pour couper l'accès depuis le réseau, mets `lan: false` dans `config.yaml`.
- Au premier lancement, le pare-feu Windows te demande une autorisation. Accepte uniquement pour les **réseaux privés**.
- Pour changer le code d'accès, efface la ligne `token:` dans `config.yaml` : un nouveau code sera créé au prochain lancement.

## 1. Installation (une seule fois)

1. **Outils de compilation Microsoft** : installe *Visual Studio Build Tools* et coche **« Développement Desktop en C++ »**. Rust en a besoin pour créer le `.exe`.
2. **Rust** : télécharge et lance `rustup-init.exe` depuis https://rustup.rs, puis garde les choix par défaut.
3. Décompresse ce dossier, par exemple dans `C:\atc-ia`.
4. Ouvre un terminal dans ce dossier et lance :
   ```
   cargo build --release
   ```
   Le programme est créé dans `target\release\atc-ia.exe`.

### Tes données, à part du programme

Ta configuration (`config.yaml`, avec ta clé et ton code d'accès), les voix Piper, la reconnaissance vocale Whisper, le cache des aéroports, l'historique des vols (`vols.json`) et les check-lists (`checklists.yaml`) sont rangés dans un dossier **à côté** du programme : `ATC-IA-donnees`. Par exemple, si le programme est dans `D:\Jeux\x-plane11\atc-ia`, tes données sont dans `D:\Jeux\x-plane11\ATC-IA-donnees`. Le chemin est affiché au démarrage (ligne `[Données]`).

Au premier lancement de la 3.0, ce qui se trouvait encore dans le dossier du programme y est **déplacé automatiquement**.

**Mettre à jour** : remplace simplement tout le dossier du programme par la nouvelle version, puis `cargo build --release`. Tes données ne sont jamais touchées, même avec `robocopy … /MIR`.

Pour mettre les données ailleurs : lance `atc-ia.exe --donnees D:\autre\dossier`, ou définis la variable d'environnement `ATC_IA_DONNEES`.

## 2. Clé d'IA

**Avec Claude** (le meilleur résultat) : crée une clé sur https://console.anthropic.com. L'utilisation est payante à l'usage. Ensuite, dans un terminal :
```
setx ANTHROPIC_API_KEY "ta-clé-ici"
```
Ferme le terminal et rouvre-le pour que la clé soit prise en compte.

**Avec DeepSeek** (moins cher) : crée une clé sur https://platform.deepseek.com, puis :
```
setx DEEPSEEK_API_KEY "ta-clé-ici"
```
Dans `config.yaml`, mets `provider: openai`, `model: deepseek-flash`, `api_key_env: DEEPSEEK_API_KEY` et `base_url: https://api.deepseek.com`. Le même réglage fonctionne avec Mistral, OpenAI ou LM Studio en changeant `base_url`, `model` et la clé.

**Gratuit, en local** : installe Ollama (https://ollama.com), lance `ollama pull llama3.1:8b`, puis mets `provider: ollama` dans `config.yaml`. C'est moins fiable sur la phraséologie et ça utilise ta carte graphique en même temps que X-Plane.

## 3. Configuration

Le plus simple : lance le programme, puis remplis l'onglet **Configuration** de la page. Tu peux aussi éditer `config.yaml` à la main et y régler :
- `xplane.path` : le dossier de ton X-Plane ;
- `xplane.link` : la liaison avec X-Plane, `auto` (par défaut), `flywithlua` ou `udp` (voir « Liaison avec X-Plane » plus bas) ;
- ton plan de vol (`origin`, `destination`, indicatif), ou ton nom d'utilisateur SimBrief.

## 4. Utilisation

1. Lance X-Plane et charge ton vol.
2. Dans un terminal, depuis le dossier du projet :
   ```
   target\release\atc-ia.exe
   ```
3. Le programme affiche les fréquences des aéroports. Règle COM1 dans le cockpit sur la bonne fréquence, puis tape tes messages :
   ```
   Tahiti 42, demande clairance IFR pour Los Angeles
   Tahiti 42, autorisé KLAX, piste 27L, montée 5000 pieds, transpondeur 4521
   Tahiti 42, demande repoussage et mise en route
   ```

### Les voix

Dans **Configuration → Voix** :
- choisis une voix pour l'ATC en français, une pour l'ATC en anglais et une pour l'instructeur. Le bouton **▶ Tester** te fait écouter chacune. Avec « Automatique », c'est Paul pour l'ATC et Julie pour l'instructeur ;
- **Effet radio** : bande étroite (300–3200 Hz), compression, saturation douce et léger souffle sur la voix de l'ATC, avec un court silence avant et après. Le souffle se règle avec `voice.radio_noise` (0,04 par défaut, 0 pour aucun) ;
- **Une voix différente par position** : la Prévol, le Sol et la Tour n'ont pas la même voix. Avec peu de voix installées, le programme varie aussi la hauteur et le débit ;
- **Voix Piper** : elles ne sont plus choisies d'office, seulement si tu les sélectionnes. Si Piper plante, le programme passe en voix Windows pour le reste de la session. Coche les voix voulues, puis clique sur **Télécharger les voix cochées**. Le moteur (≈ 22 Mo) et les voix (≈ 60 Mo chacune) viennent uniquement des sources officielles (GitHub de Piper, Hugging Face), en https. Une fois installées, elles apparaissent dans les listes. Le bouton **Supprimer** retire une voix installée. `fr_FR-mls-medium` contient 125 voix, mais de qualité inégale (livres audio d'amateurs) : préfère **fr_FR-upmc-medium** (Jessica, Pierre) ou **fr_FR-siwis-medium**, plus propres ;
- **Chiffres** : à l'écran, les nombres restent en chiffres (121.650, FL120, 27L, 4521). Juste avant la voix, ils sont transformés en mots à la façon radio (« un deux un décimal six cinq », « niveau un deux zéro », « deux sept gauche »), et les indicatifs codés sont épelés (TN7 → « Tango November sept »). Un court silence au début évite que la première syllabe soit coupée.

#### Voix VoiceStudio (3.6.3)

VoiceStudio fait parler le contrôle, le copilote et les pilotes du trafic avec tes voix clonées, sur le PC (`http://localhost:3900`).

- **Lancement automatique (3.6.5)** : si VoiceStudio est fermé, ATC IA le lance au démarrage (commande `voicestudio`) et attend qu'il soit prêt, jusqu'à 2 minutes (console : « VoiceStudio fermé : je le lance… », puis « VoiceStudio démarré en … s »). En quittant ATC IA (Ctrl+C, `/q`), il le referme, seulement s'il l'a lancé lui-même. Réglages : `autostart`, `start_command`, `start_wait_s`, `close_on_exit` dans `voice.voicestudio`. Ce que VoiceStudio affiche pendant son démarrage est noté dans `voicestudio-demarrage.log` (dossier de données).

- **Au démarrage**, la console indique `[Voix] VoiceStudio OK (19 voix) : Prévol …, Tour …, copilote …`, ou `VoiceStudio absent → Piper` s'il est fermé. Puis `VoiceStudio prêt (… s pour charger le modèle)` : ATC IA lui fait générer une courte phrase dès le démarrage (sans la jouer), pour que le premier vrai message ne soit pas retardé. La première phrase a droit à 60 s, les suivantes à `timeout_s`. ATC IA lit la liste des profils de VoiceStudio à chaque démarrage : une voix ajoutée dans VoiceStudio est utilisable sans recompiler.
- **Choix des voix** : dans `config.yaml`, section `voice` → `voicestudio` (modèle dans `config.example.yaml`), par le **nom** des profils :
  - `controllers` : une voix par position (`prevol`, `sol`, `tour`, `depart`, `approche`, `controle`, `atis`) ;
  - `us_controller` : le contrôleur aux États-Unis, quand le contrôle parle anglais ;
  - `copilot` : la voix du copilote ;
  - `pilots_by_airline` : les voix des pilotes selon le préfixe OACI de leur compagnie (`BAW: [Pilote_UK_1, Pilote_UK_2_f]`) ; `pilots_reserve` pour les autres compagnies. Un même avion garde toujours la même voix.
- **Langue** : la voix parle la langue du contrôle (Configuration → langue de l'ATC) ; le copilote parle français.
- **Secours** : si VoiceStudio est fermé, se trompe ou met plus de 10 s (`timeout_s`), la phrase est dite par Piper, et le journal l'indique. VoiceStudio est réessayé une minute plus tard. Un profil absent de VoiceStudio est signalé au démarrage, et ce rôle parle avec Piper.
- **Moteur** : Configuration → Voix → **Moteur des voix** (VoiceStudio ou Piper) et **Adresse de VoiceStudio**.
- **PNC (3.6.7)** : Hina, chef de cabine (`PNC_FR_f`), et Moana, au fond de la cabine (`PNC_FR2_f`, « cabine parée… »), sans effet radio. L'instructeur garde sa voix Piper.
- Licence : le modèle OmniVoice et ses sons sont réservés à un usage non commercial.

La voix ne bloque plus le programme. **Relief et guidage radar (3.6.9)** : le script FlyWithLua sonde le relief d'X-Plane autour de l'avion ; sans procédure publiée, le contrôleur ne te fait jamais descendre sous le sommet le plus haut des 25 NM + 1000 ft (+ 2000 ft en montagne). Dis « demande vecteurs pour l'ILS 27L » ou « je suis perdu » : l'Approche te guide au cap jusqu'à l'interception. Avec le plugin **TerrainRadar** (DrGluck), ses alertes relief (60 s, 30 s) font réagir le copilote, le contrôleur et l'instructeur. Les aéroports sans fréquence Sol ou Prévol (Brest) utilisent celle de la Tour, et SimBrief ajoute la SID et la STAR à la route. **COM2 pour l'ATIS (3.6.8)** : dis « Copilote, mets l'ATIS sur COM2 » ; COM1 reste sur le contrôle et l'ATIS est diffusé dès que COM2 est sur sa fréquence. En croisière, loin des aéroports, tu es au **Contrôle** (fréquence fictive), puis à l'Approche près de la destination. Le copilote crie « Bank angle » au-delà de 35° d'inclinaison et « Sink rate » en descente extrême. Quand **COM1 est sur l'ATIS**, le contrôleur et l'instructeur se taisent : leurs messages restent affichés en texte. Par défaut, l'ATIS est celui de X-Plane (laisse sa radio au-dessus de 0). Pour que l'IA le diffuse à la place, coche l'option dans Configuration et mets la radio de X-Plane à 0.

### L'ordre des communications radio

Comme dans un vrai vol IFR : **ATIS** (écoute) → **Prévol** (clairance) → **Sol** (repoussage et mise en route) → **Sol** (roulage) → **Tour** (au point d'arrêt, prêt au départ) → **Départ** → **Approche** → **Tour** (atterrissage) → **Sol** (roulage au parking). On ne demande jamais l'étape suivante sans avoir obtenu la précédente : le contrôleur te renvoie vers la bonne position, et l'instructeur te le rappelle en une phrase.

### Instructeur : bref, et en pause quand tu veux

L'instructeur répond en une ou deux phrases, seulement à ce que tu demandes. Pour le faire taire : « **Instructeur, pause** » (ou « tais-toi »), ou le bouton **⏸ Pause** de l'onglet Radio ; « **Instructeur, reprends** » ou **▶ Reprendre** pour le réveiller. En pause, il garde ses remarques pour le débriefing ; seule une approche non stabilisée s'affiche. Le bouton **🔊 Voix / ✍ Écrit** choisit s'il parle ou s'il écrit seulement.

### Confier une tâche au copilote

Pour te décharger : « **Copilote, occupe-toi des feux** », « **… des volets** », « **… de la radio** » (ou les trois). Il s'en occupe ensuite seul, selon la phase du vol, et l'encadré « Instructeur et copilote » de l'onglet Radio rappelle ce qu'il gère. « **Copilote, je reprends les feux** » pour reprendre la main.
- **Feux** : anticollision, roulage, atterrissage et strobes au bon moment.
- **Ses propres appels (3.6.6)** : même sans la tâche « radio », quand tu lui fais appeler le contrôle (« demande le roulage », « relance la Tour »), il gère la suite de l'échange : il collationne la réponse, passe sur la nouvelle fréquence au transfert (« contactez le Départ 125.200 ») et s'annonce. Dès que tu parles toi-même au contrôle, c'est toi qui reprends. Il n'annonce « établi » qu'une fois le LOC capté ; avant, il te dit « Pas encore établi » et appelle tout seul à la capture.
- **Volets** : rentrée en montée, sortie en approche selon la vitesse. Le Magknight refuse ses commandes de volets : il t'annonce alors « Vitesse vérifiée : volets 5 », et c'est toi qui les sors.
- **Radio** : quand tu parles toi-même au contrôleur, c'est toi qui collationnes : il n'appelle pas à ta place pendant une minute. Il ne collationne pas un ordre absurde (remonter de plusieurs milliers de pieds en approche) et te le signale. Un « contactez le Départ » reçu au sol, ou « rappelez la Tour au point d'arrêt » au parking, est noté et fait au bon moment. « on attend » suspend ses appels (il répond toujours au contrôle), « vas-y » les reprend. Il n'appelle que ce qui correspond à la position réelle de l'avion (la Tour au point d'arrêt, le Départ en vol). Quand tu règles toi-même une fréquence (l'ATIS), il te laisse une minute et demie. « Copilote, écoute l'ATIS » : il te donne la lettre, le QNH, le vent et la piste. Il appelle lui-même dans l'ordre et te dit seulement ce qu'il fait. Il demande la clairance au Prévol, collationne et affiche le transpondeur, demande le repoussage, puis le roulage une fois le repoussage terminé. Il appelle la Tour une fois arrêté au point d'arrêt, change lui-même de fréquence quand le contrôleur le demande (« Je passe sur le Sol, 121.650 »), et appelle le Sol après l'atterrissage. Sa voix est toujours différente de celle du contrôleur.

### Le commandant décide

Le copilote suit tes consignes, même quand le contrôle demande autre chose.
- **Accord avant chaque appel** (par défaut) : quand il a la radio, le copilote te pose la question avant tout appel qu'il fait de lui-même : « J'appelle le Prévol pour la clairance ? », « Je demande le roulage ? », « On est au point d'arrêt. J'annonce prêt au départ à la Tour ? », « Transfert vers la Tour, 133.900. Je passe dessus et je l'appelle ? ». « **Oui** », « vas-y », « d'accord » : il appelle. « **Non** », « attends » : il attend et te reposera la question une minute plus tard ; « vas-y » plus tard fait l'appel. Sans réponse, il ne fait rien ; en vol, une question de transfert est reposée au bout de 20 s. Il ne pose pas de question pendant une check-list, un « oui » ne vaut que pour l'appel proposé, et une question de ta part (« qui demande le repoussage ? ») reçoit une réponse et une proposition, pas un appel. Les **collationnements restent automatiques**. « Appelle sans me demander » le rend autonome, « demande-moi avant » revient au mode accord ; la case est aussi dans Configuration → ATC.
- Une phrase qui s'adresse visiblement au copilote sans le nommer (« tu vas trop vite », « demande-moi avant ») va au copilote, plus au contrôle.
- Les check-lists ne sont jamais lancées sans ton accord : il les propose et attend.
- **Consigne** : « Copilote, on garde 6000 jusqu'à WAKER », « on ne remonte pas à 10000 ». Il la retient dix minutes (journal : `[Consigne]`). « On fait ce que dit le contrôle » ou « oublie » l'annule.
- **Conflit** : si le contrôle donne une autre altitude ou un autre cap, il ne collationne pas tout seul. Il te répète l'ordre et ta consigne, puis demande « Je collationne, ou je négocie ? ». « **Collationne** » (ou « oui ») : il collationne. « **Négocie** » (ou « non ») : il fait ta demande au contrôle, puis collationne sa réponse. En attendant ta décision, il n'appelle personne.
- **Il répond toujours** : chaque phrase reçoit une réponse. S'il ne peut pas faire ce que tu demandes, il le dit (jamais un « Check » dans le vide). Une demande radio trop courte ou ambiguë : il te demande de préciser au lieu d'appeler.
- « **Négatif** » juste après une annonce : il annule le collationnement prévu.
- « **Tais-toi** », « silence », « stop » : il se tait et n'appelle plus. « **Vas-y** » lui rend la parole.
- « **Copilote, préviens la cabine…** », « contacte PNC », « demande à Hina… » : il appelle le chef de cabine à l'interphone (jamais à la radio), qui répond.
- « Copilote, traduis », « j'ai rien compris », « c'est quoi … » : c'est l'instructeur qui explique.
- Une autorisation de décollage ou d'atterrissage est toujours collationnée, même si le contrôle dit « correct » tout de suite. De même pour « alignez-vous et attendez » et « maintenez position » (« alignons-nous piste 06R et attendons, TN7 »).
- **Tour (3.6.6)** : elle ne te fait plus attendre pour un trafic qui n'existe pas. Au point d'arrêt elle t'aligne ; aligné et arrêté 20 s sans trafic, elle t'autorise au décollage d'elle-même.

### Copilote, chef de cabine et trafic

Dis « **Copilote, …** » (sur l'alternat radio ou celui de l'instructeur) : « Copilote, rentre le train », « volets un cran », « COM1 sur 121.65 », « transpondeur 4521 », « altitude 5000 », « cap 270 », « allume les phares d'atterrissage ». Il répond à voix haute, refuse ce qui est dangereux, et te prévient si l'avion n'a pas réagi.

Le Magknight remplace certaines commandes standard d'X-Plane par les siennes. Avant ton premier vol, avec X-Plane lancé et l'avion au parking (moteurs et pompes hydrauliques en marche pour les volets), va dans **Configuration → Copilote et équipage** et clique sur **Tester** pour chaque action : ✓ elle marche, ✗ fais-la toi-même ou donne la bonne commande dans **Commandes propres à l'avion** (une ligne par action, « volets_plus = commande » ou « action = dataref=valeur »). Pour trouver la commande d'un interrupteur du Magknight : plugin DataRefTool, menu Plugins → DataRefTool → Commands, puis actionne l'interrupteur dans le cockpit.

**Repoussage** : dans le même encadré, choisis BetterPushback (gratuit, à installer dans `Resources/plugins`), le repoussage intégré d'X-Plane ou une autre commande. Quand le Sol approuve le repoussage, le copilote le lance ; desserre alors le frein de parking. « Copilote, stop repoussage » l'arrête. Le bouton **Tester le repoussage** permet de vérifier au parking.

### Check-lists du 787

Le copilote lit les dix check-lists normales du 787-9, celles de l'écran NORMAL CHECKLISTS du Magknight, en anglais : PREFLIGHT, BEFORE START, BEFORE TAKEOFF, AFTER TAKEOFF, DESCENT, APPROACH, LANDING, AFTER LANDING, PARKING, SECURING.

- **Lancer** : « Copilote, before takeoff checklist » (ou « check-list avant décollage »), ou un bouton de la carte **Check-lists** de l'onglet Radio.
- **Flow** : avant de lire, le copilote règle ce qui est à lui (anticollision et transpondeur avant la mise en route, phares et strobes avant le décollage, feux après l'atterrissage…).
- **Lecture** : il lit chaque élément (« Flaps ? »), tu réponds à la voix sur l'un ou l'autre alternat, en quelques mots (« fifteen », « ON », « checked »). Ce que X-Plane confirme déjà (volets, train, aérofreins, feux, transpondeur, frein de parking, altimètre, autofrein) est coché sans être lu, en vert sur la page, comme l'ECL du vrai avion.
- **Écart** : si X-Plane montre autre chose (« Flaps : je lis 5, attendu TAKEOFF »), il te le dit une fois ; corrige, ou confirme, et il passe à la suite. Rien ne bloque le vol.
- **Relance** : sans réponse en 30 s, il relit l'élément avec la réponse attendue (« PFD ? Réponse : V2, LNAV VNAV, altitude. »). Une réponse reprend aussi une liste en attente.
- **Commandes** : « reprends la checklist », « checklist en attente », « stop checklist ». Boutons ✓ Coché, ▶ Reprendre, ✕ Arrêter sur la page.
- **Pas de check-lists** : « Copilote, pas de check-lists pour ce vol », ou décoche « Check-lists » dans Configuration → Copilote et équipage : plus de rappels ni de points en moins.
- **Oubli** : si tu n'as pas lancé une liste quand c'est le moment, le copilote la propose une fois (« On fait la Before takeoff checklist ? »). Réponds « oui » ou « c'est parti » pour la lancer, « pas tout de suite » ou « on attend » pour la reporter. Une liste oubliée enlève un point à la note du débriefing ; une liste d'avant le décollage ne se fait plus en vol.
- **Demandes pendant une liste** : « Copilote, donne-moi le code transpondeur » n'est pas pris pour une réponse ; la liste attend.
- **Modifier les listes** : fichier `checklists.yaml` de ton dossier de données.

Le **chef de cabine** fait ses annonces aux moments clés, et du **trafic fictif** parle sur la fréquence (désactivables au même endroit).

Nouveau en 3.5 :
- « Copilote, **préviens-moi** quand il sera temps de faire la descent checklist » : elle n'est pas lancée, il te la proposera au bon moment.
- « **La checklist suivante** », « continue la checklist » : la prochaine de la phase en cours (en vol, jamais une liste d'avant le décollage).
- Une longue phrase qui parle d'une check-list sans dire « on fait », « lance », « commence »… ne la lance pas.
- Après « pas tout de suite », « **on l'annule** » ou « on la fait pas » dans les cinq minutes : la liste est annulée (comptée comme non faite au débriefing).

Nouveau en 3.5.4 :
- « Appelle-moi / avertis-moi quand on devra faire la landing checklist » : proposée le moment venu. « Je t'ai pas demandé de la lancer » arrête la liste et la reporte.
- Au sol avant le vol, jamais une liste d'après le décollage ; « take off » est compris comme « takeoff ».
- « Affirmatif », « roger » acceptés pour lancer une liste proposée.
- Pendant une check-list, la voix du contrôle et du trafic est plus basse (50 % par défaut, Configuration → Équipage).

Nouveau en 3.5.5 :
- La réponse attendue est remplie avec les vraies valeurs quand X-Plane les donne (« HEADING 063, ALTIMETER 30.12 », « 19700 KILOS, ON BOARD », V1/VR/V2 que tu as annoncées). Sous l'élément en cours, une ligne en français dit quoi vérifier et où.
- Le bandeau X-Plane affiche aussi l'élément en cours, sa réponse et l'explication (réinstalle le bandeau).
- « La before takeoff, on la fera au point d'arrêt » : le copilote te la propose au point d'arrêt.
- En fin de liste, il annonce les éléments vérifiés tout seuls (« Flaps UP : vérifié »).

### Roulage : itinéraire, plan et annonces

Le programme lit les taxiways de l'aéroport dans X-Plane. Le Sol te donne l'itinéraire réel (« via E17, E, DD ») et, **au moment de l'autorisation, cet itinéraire est figé** : le guidage suit exactement ce que le Sol a annoncé et ne change plus en route. Il n'est recalculé que si tu t'en écartes de plus de 60 m (« itinéraire recalculé »). Après l'atterrissage, même principe vers ton poste de départ.

Dans la carte **Guidage au sol** de l'onglet Radio :
- une **consigne en clair** : « Tu es sur E · Continue pendant 300 m, puis à gauche sur DD », « Piste 06L à traverser dans 150 m », « Arrivé : point d'arrêt piste 06R » ;
- une **flèche** stable : elle vise un point de l'itinéraire devant toi (plus loin quand tu roules vite), ses mouvements sont adoucis, elle ne bouge plus à l'arrêt, et elle disparaît pendant le repoussage ;
- un **plan** autour de l'avion : taxiways avec leurs noms en gros, itinéraire en jaune, pistes en rouge, point d'arrivée, avion au centre. Nez en haut par défaut, ou « Nord en haut ».

Dans **X-Plane** (script FlyWithLua du bandeau) : la consigne s'affiche en haut du bandeau (« ROULAGE : … »), et un **plan de roulage** se dessine en bas à droite de l'écran pendant le roulage (macro « ATC IA : plan de roulage » ou commande `FlyWithLua/ATC_IA/plan_roulage` pour le masquer). En haut du plan, le prochain virage s'affiche en gros (« DROITE sur D dans 120 m »), avec la consigne en dessous ; le zoom se resserre à l'arrêt et avant un virage. Ton avion est le triangle jaune au centre, le triangle blanc « N » au bord indique le nord. **Pour le déplacer**, attrape son bandeau du haut à la souris ; **−** et **+** changent sa taille, **x** le masque (position, taille et masquage sont retenus). Pour le faire réapparaître : bouton « Plan dans X-Plane » de la page (Guidage au sol), la commande `FlyWithLua/ATC_IA/plan_roulage`, ou tout seul au roulage suivant. Pour le remettre dans un coin : macro « ATC IA : plan de roulage, coin suivant » ou commande `FlyWithLua/ATC_IA/plan_roulage_coin`. Le plan n'apparaît pas dans le casque VR ; le bandeau, si. Réinstalle le script après la mise à jour (Configuration → X-Plane → Installer le bandeau).

**Annonces du copilote** (à cocher dans Configuration → ATC) : « Prochaine à gauche sur DD » à environ 100 m de chaque virage, « Piste 06L à traverser dans 150 mètres », « Point d'arrêt piste 06R dans 100 mètres ».

**Poste de stationnement** : au retour, le Sol t'attribue un poste (celui du départ, sinon un poste au contact pour gros porteur) : « roulez au poste 52A via … ». Le guidage va jusqu'au poste lui-même (entrée dans l'axe). À moins de 70 m, un **guide d'accostage** s'affiche en haut de l'écran X-Plane et sur la page : numéro du poste, distance restante et barre, flèche ◄ ► pour revenir dans l'axe, **STOP** à la bonne place (±1 m), TROP LOIN si tu l'as dépassée ; le copilote dit « Stop ». Il disparaît une fois le frein de parc serré. La bonne place est **le marquage au sol** : elle est mesurée automatiquement quand tu démarres un vol garé au poste (moteurs allumés ou non, avant de bouger) ; tu peux aussi t'arrêter sur la marque et dire « on est sur le marquage » (ou taper `/marquage`) pour la régler. C'est un affichage par-dessus l'écran, pas un panneau 3D sur le terminal (réinstaller le bandeau .lua).

**Sans décalage** : dans X-Plane, le plan suit l'avion à chaque image (position et cap lus directement dans le simulateur) ; sur la page, la position est estimée d'après la vitesse et le cap entre deux mises à jour, trois fois par seconde pendant le roulage.

Au démarrage, la console indique `[Roulage] réseau de taxiways : KLAX : … segments`. « aucun » signifie que la scène de l'aéroport ne décrit pas ses taxiways : le Sol donne alors seulement la piste. Le journal note `[Roulage] itinéraire figé : via … vers …`.

La clairance propose la **SID** qui correspond à ta route (fichiers CIFP d'X-Plane) ; la console indique `[Procédures] KLAX : … SID, … STAR`.

### Approche et contraintes

**Carte stricte** (par défaut, Configuration → ATC) : chaque point de l'arrivée se passe à l'altitude de la carte, ni plus haut ni plus bas (WAKER 6000, KILIE 5600, OTTES 3600, GUPPI 1800). Le contrôleur fait descendre point par point ou « via l'arrivée », sans annulation ni cap radar avant le dernier point ; une autre altitude est corrigée par le programme (journal `[radar] (carte stricte …)`), et l'instructeur contrôle ces valeurs au passage. Règle à assouplir quand il y aura du trafic.

**Route et procédures** : écris dans le champ Route ce que tu voles vraiment, par exemple `FIM ZUUMA WAKER KILIE` (sans SID ni STAR pour un vol d'entraînement raccourci). Sans nom de SID, le Prévol n'impose aucun départ (« après décollage, direct FIM »). Sans nom de STAR, le programme prend sur la carte seulement l'altitude de tes points (WAKER, KILIE), puis ceux de l'approche (OTTES, GUPPI), et le contrôle dit « descendez 6000 pieds pour WAKER ». Avec un nom de STAR (`… DOWNE4`), il suit sa branche : ta transition et ta piste, jamais les autres branches. Les noms d'aéroport et de piste écrits dans la route sont ignorés.

**Altitudes de la carte** (si la carte stricte est décochée) : par défaut, l'Approche fait descendre « via l'arrivée ». Elle ne peut donner une altitude plus basse qu'une contrainte (6000 ft à WAKER) qu'en le disant clairement, pour une raison de trafic (« contrainte annulée », caps radar) ; l'instructeur t'explique alors le changement. Le programme garde un **plancher** tiré de la carte : sans annulation, jamais sous la contrainte du prochain point ; avec annulation, jamais sous celle du point suivant. Une altitude plus basse est remontée à ce plancher (journal : `[radar] (altitude … sous le profil de la carte …)`). X-Plane ne fournit pas les altitudes minimales radar : ce plancher vient uniquement des contraintes publiées.

À l'arrivée, si tu suis une STAR, l'Approche te donne « descendez via l'arrivée » et ne te guide au cap qu'à la fin de la STAR ; elle ne te fait jamais remonter de plusieurs milliers de pieds en approche. Ensuite : cap d'interception, altitude, « autorisé approche ILS », puis la Tour. En cas de remise de gaz, le contrôleur donne les consignes et le copilote l'annonce.

**Lignes `[Finale]`** : en approche, à moins de 20 NM, le journal note toutes les 5 s la distance et les écarts d'axe et de plan (par rapport à la piste prévue), les modes du pilote automatique (LOC, G/S), la fréquence et le cap de NAV1, l'**indicatif de la station reçue**, la **distance DME**, le relèvement et la position de l'aiguille. Si NAV1 reçoit un autre ILS que celui de la piste prévue (même fréquence, autre piste), l'instructeur te prévient dès l'approche, avant même l'armement de APP. Si le LOC est capté mais que l'avion s'écarte de l'axe, l'instructeur te prévient : NAV1 suit sans doute le localizer de la piste opposée, sur la même fréquence (à KLAX, 06R et 24L sur 111.70). Déconnecte alors le pilote automatique, ou remets les gaz et fais l'approche RNAV. Les contraintes publiées des SID, STAR et approches (altitude, vitesse par point) sont connues du contrôleur et de l'instructeur. L'instructeur te prévient avant un point si tu es trop haut ou trop vite, chaque point est contrôlé au passage, et le débriefing donne le résultat. La prochaine contrainte s'affiche dans le bandeau X-Plane.

### Décollage et toucher

- **Décollage** : à 400 ft, l'instructeur annonce la vitesse au début de la rotation (comparée à ta VR), son rythme en °/s (vise 2 à 3), l'assiette à l'envol (au-delà de 10° au sol, risque de toucher la queue), l'assiette maximale (15° environ), la vitesse et le vario à 400 ft (comparés à ta V2). Annonce tes vitesses dans la check-list (« V1 132, VR 151, V2 160 ») pour qu'il les compare.
- **Fin de finale** : sous 500 ft, il note la déconnexion du pilote automatique, l'assiette, la vitesse, le vario, la réduction des gaz et l'arrondi. Après un toucher ferme ou dur, il dit en une phrase ce qui l'a causé (« le nez a baissé de 2° sous 300 ft, vitesse +20 kt, pas d'arrondi ») ; le détail est au débriefing.
- Les mesures sont prises deux fois par seconde : les chiffres sont précis à environ ½ seconde près.

### Nouveau vol

Le bouton **🆕 Nouveau vol** (onglet Radio, à côté de 🔁) efface la conversation de la page et du bandeau, et remet le vol à zéro : autorisations, check-lists, consignes, instructeur. Le bilan du vol précédent est enregistré et le `journal.txt` garde tout. C'est fait aussi automatiquement au lancement d'ATC IA, et quand l'avion est déplacé au sol dans X-Plane (plus de 2 NM, par exemple remis au parking). Une page restée ouverte pendant un redémarrage d'ATC IA efface d'elle-même l'ancienne conversation.

### Journal

Chaque session est enregistrée dans `ATC-IA-donnees\journal.txt` (la précédente dans `journal-precedent.txt`), en UTF-8 : c'est ce fichier qu'il faut m'envoyer. Plus besoin de `Tee-Object` : lance simplement `.\target\release\atc-ia.exe`.

### Liaison avec X-Plane : FlyWithLua ou réseau UDP

ATC IA lit la position de l'avion et règle le cockpit (feux, COM1, transpondeur…) de deux façons, au choix dans **Configuration → X-Plane → Liaison avec X-Plane** :

- **FlyWithLua** : un petit script, `atc_ia_liaison.lua`, lit les valeurs dans X-Plane et les échange avec ATC IA par trois fichiers du dossier `Output` d'X-Plane (`atc_ia_abonnement.txt`, `atc_ia_donnees.txt`, `atc_ia_ordres.txt`). Le réseau d'X-Plane n'est pas utilisé. ATC IA installe et met à jour le script lui-même au démarrage ; il faut seulement **FlyWithLua NG** dans X-Plane. Si X-Plane était déjà lancé : **Plugins → FlyWithLua → Reload all Lua script files**.
- **Réseau UDP** (port 49000) : le protocole d'X-Plane, sans plugin.
- **Automatique** (par défaut) : FlyWithLua sous Linux, réseau UDP sous Windows.

Choisis FlyWithLua si X-Plane affiche « Échec de l'initialisation de la connectivité réseau UDP (RAKNET) » ou se ferme quand ATC IA démarre. C'est le cas d'X-Plane 11 lancé par Proton sous Linux : son réseau tombe en panne et il n'écoute plus ATC IA.

Au démarrage, la console indique la liaison choisie (`[X-Plane] liaison par FlyWithLua…`), puis `[X-Plane] connecté` dès que le script répond. Dans le journal de FlyWithLua (`X-Plane 11/Log.txt`), le script écrit `ATC IA liaison : abonnement …, N valeurs`.

### Bandeau ATC dans X-Plane

Avec FlyWithLua NG installé dans X-Plane, va dans **Configuration → X-Plane** et clique sur **Installer le bandeau dans X-Plane**. Puis, dans X-Plane : **Plugins → FlyWithLua → Reload all Lua script files**, et **FlyWithLua Macros → « ATC IA : bandeau »**. Une petite fenêtre affiche les 3 derniers messages du contrôleur (en orange : à collationner), la fréquence suivante et, si le souffleur est actif, la phrase à transmettre. En VR, elle s'affiche dans le casque. La commande `FlyWithLua/ATC_IA/bandeau` peut être associée à une touche ou un bouton du joystick. Les accents sont retirés dans le bandeau (la police de FlyWithLua ne les affiche pas toujours).

### Plans de vol .fms

Dans **Configuration → Vol**, la liste propose les fichiers `.fms` du dossier `Output/FMS plans` de X-Plane, du plus récent au plus ancien. **Importer** remplit le départ, la destination, la route et le niveau de croisière. SimBrief sait exporter dans ce format.

### L'instructeur

- **Couleur des messages ATC** : 🟠 **À COLLATIONNER** (il faut répéter les éléments en gras), 🔵 **INFO** (une réponse brève avec l'indicatif suffit), 🔴 **CORRECTION** (ton message était faux ou incompris), 🟢 **✓ CORRECT** (collationnement accepté).
- **Note radio** : l'onglet Instructeur affiche le pourcentage de collationnements justes du premier coup et l'historique de tes derniers vols. Le débriefing la commente.
- **🔁** à côté d'Émettre : réentendre le dernier message du contrôleur.
- **Souffleur** : sous les messages, la carte « À répondre » donne la phrase exacte à transmettre, puis ton prochain appel. Clique dessus pour la mettre dans la zone de saisie. Dans Configuration → Instructeur, choisis quand elle s'affiche : tout de suite, après 10 secondes sans réponse, ou seulement après une erreur ; ou décoche « Souffleur » pour t'entraîner sans aide.
- **Phraséologie** : après chaque message radio, si ta formulation n'est pas celle d'un vrai pilote, une ligne `[INSTRUCTEUR]` t'explique ce qui manque et te donne la bonne phrase.
- **Questions** : commence ta ligne par `?`. Par exemple :
  ```
  ? pourquoi l'avion quitte l'ILS
  ? mon taux de descente est bon ?
  ? quelle vitesse pour les volets 30
  ```
  Il répond avec ce qu'il mesure : écart par rapport à l'axe (en mètres) et au plan de descente (en pieds), calculés à partir des coordonnées réelles de la piste ; fréquence NAV1 comparée à celle de l'ILS de la piste ; modes du pilote automatique ; vent ; évolution des deux dernières minutes.
- **Portes de stabilisation** : à 1000 ft et 500 ft au-dessus de la piste, il vérifie la vitesse (par rapport à ta Vapp), le taux de descente (≤ 1000 ft/min et règle « vitesse sol × 5 »), l'axe, le plan de descente, le train et les volets. Si l'approche n'est pas stabilisée, il te le dit et recommande une remise de gaz.
- **Toucher** : taux de descente au toucher, vitesse, distance après le seuil, écart par rapport à l'axe.
- **Débriefing** automatique une fois l'avion ralenti, avec les points à travailler et une note.

Pense à donner ta **Vapp** (lue au FMC, page APPROACH REF, Vref + 5 kt) avec `/vapp 150`. Sans elle, la vitesse n'est pas vérifiée aux portes.

Les données du pilote automatique et des instruments NAV1 viennent des instruments standard de X-Plane. Le Magknight peut en utiliser d'autres : l'instructeur le sait et s'appuie d'abord sur la géométrie réelle de la piste.

### Commandes


| Commande | Effet |
|---|---|
| `? ta question` | question à l'instructeur |
| `/vapp 150` | indique ta vitesse d'approche |
| `/debrief` | débriefing de la dernière approche (il se fait aussi automatiquement) |
| `/freq 121.800` | règle COM1 dans X-Plane |
| `/etat` | affiche ce que l'ATC sait de ton vol |
| `/q` | quitter |

Si ton COM1 n'est sur aucune fréquence connue, l'ATC ne répond pas, comme en vrai. Le programme t'indique alors les fréquences disponibles. Pour couper ce comportement : `strict_frequency: false`.

## 5. Tester sans X-Plane

`faux-xplane.exe` simule un avion qui roule, décolle sans autorisation puis monte au-dessus de 5000 ft, pour vérifier les alertes :
```
target\release\faux-xplane.exe --lat 49.0 --lon 2.52 --hdg 270 --elev 392 --com1 121.800 --vitesse 3
```
Pour tester l'instructeur, il y a aussi une approche ILS simulée : trop à droite de l'axe à 1000 ft, stabilisée à 500 ft, puis toucher et débriefing.
```
target\release\faux-xplane.exe --scenario approche --lat 49.0 --lon 2.52 --hdg 270 --elev 392 --com1 119.250 --vitesse 4
```
`--lat` et `--lon` sont la position du seuil de piste, et `--hdg` le cap vrai de la piste. Lance ensuite `atc-ia.exe` dans un second terminal, avec `provider: mock` pour ne rien dépenser. Ferme X-Plane avant : les deux utilisent le port 49000.

## Organisation du code

| Fichier | Rôle |
|---|---|
| `src/xplane.rs` | liaison avec X-Plane : protocole UDP (RREF / DREF) ou fichiers échangés avec le script FlyWithLua |
| `xplane/atc_ia_liaison.lua` | script FlyWithLua de la liaison par fichiers (installé par ATC IA) |
| `xplane/atc_ia_bandeau.lua` | script FlyWithLua du bandeau, du plan de roulage et du guide d'accostage |
| `src/airport.rs` | lecture d'apt.dat, géométrie des pistes, choix de piste selon le vent |
| `src/briefing.rs` | METAR, SimBrief |
| `src/tracker.rs` | phases de vol, autorisations, détection des écarts (**règles strictes, sans IA**) |
| `src/brain.rs` | prompt du contrôleur, appels Claude / Ollama, choix de la position ATC |
| `src/coach.rs` | instructeur : portes de stabilisation, toucher, débriefing, questions |
| `src/web.rs` + `ui/index.html` | deuxième écran : serveur, sécurité, page Radio / Instructeur / Configuration |
| `src/audio.rs` | fichiers WAV et effet radio |
| `src/piper.rs` | voix Piper : installation sécurisée, synthèse |
| `src/voicestudio.rs` | voix VoiceStudio : profils, synthèse par l'API locale, secours Piper |
| `src/fms.rs` | lecture des plans de vol .fms |
| `src/mic.rs` | micro, alternat (clavier, joystick, page), enregistrement |
| `src/whisper.rs` | reconnaissance vocale Whisper : installation sécurisée, serveur local |
| `src/voice.rs` | voix Windows, Piper et VoiceStudio, choix d'une voix par rôle, par position et par compagnie, file d'attente |
| `src/main.rs` | boucle principale |

## Limites connues

- Pas de noms de taxiways : l'ATC dit « roulez point d'arrêt piste 27L ». Lire le réseau de taxiways dans apt.dat est une évolution possible.
- Pas d'autre trafic : X-Plane 11 a peu de trafic IA.
- En route, loin des aéroports, l'ATC joue un « Contrôle » générique quelle que soit la fréquence réglée.
- Le Magknight 787 utilise son propre FMC. Le plan de vol vient donc de `config.yaml` ou de SimBrief, pas de l'avion.

## Prochaines étapes possibles

1. Parler au micro : touche d'alternat et reconnaissance vocale Whisper (`whisper-rs`).
2. Effet « radio » sur la voix de l'ATC.
3. Taxiways réels et instructions de roulage détaillées.
4. Vecteurs radar et procédures SID/STAR à partir des données de navigation.
