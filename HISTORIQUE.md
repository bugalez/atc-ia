# Historique des versions

La version s'affiche au démarrage dans la console (`[ATC IA] version …`) et en haut à gauche de la page de contrôle.
Le numéro suit la règle : **majeure.mineure.correctif** (ex. 2.0.0).

## 3.7.1 — 2 janvier 2027
Corrections après la reprise en vol vers Los Angeles du 1er janvier et le vol LFPG → KLAX du 27 décembre (3.7.0).

- **Plus de « Départ Paris » au-dessus de la Californie** : loin de l'aéroport de départ (plus de 80 NM), le Départ n'existe plus ; « contactez le Départ » devient « contactez le Contrôle » avec la bonne fréquence (17:45:08, 17:46:08 « ici Départ Paris »). L'Approche, trop loin de la destination (plus de 100 NM), renvoie au Contrôle au lieu de gérer la montée ou la descente (17:43:31, 17:54:33). En changeant de fréquence, le copilote dit « Je passe sur le Contrôle », plus « sur la fréquence » (27/12).
- **Fin des boucles « TN7 »** : un simple « TN7 » ou « reçu, TN7 » n'appelle plus de réponse du contrôleur (5 échanges de suite, 17:53:16–17:53:52). « Poursuivez au niveau 360 » et « maintenez le niveau 360 » se collationnent avec le niveau. « Annoncez votre information ATIS » : le copilote donne la lettre écoutée. Un message répété où seule la distance change (« à 181 milles », « à 178 milles ») n'est plus recollationné.
- **Réponse à une question du copilote** : « affirmatif », « oui » juste après « je passe en écoute ATIS ? » fait ce qu'il proposait (17:50:12, « Je n'ai pas compris : tu veux que j'appelle qui ? »).
- **Reconnaissance vocale** : « Latice », « lattis », « Latisse » deviennent « l'ATIS » ; « checken », « chicken » deviennent « checked ». La même réponse de check-list redite juste après n'est plus envoyée au copilote (18:02:24).
- **Descente** : après une descente donnée en croisière, l'alerte « stabilisé » attend 2 min 30 au lieu de 45 s, le temps d'afficher l'altitude et d'engager (17:55:18). Près de la destination, l'altitude publiée d'un point cité (FEKIL 2600 ft, ILS 07L) n'est plus remplacée par le plancher du relief (« remplacée par 9000 ft », 17:54:33 ; cartes strictes). Le contrôleur ne dit plus « négatif » à « je descends niveau 100 » (17:59:17) et ne change plus d'altitude sans le dire (7900 puis niveau 100, 17:59:02).
- **Lancement en vol** : les check-lists du départ (jusqu'à l'After takeoff) sont comptées comme faites ; plus de « On fait la After takeoff checklist ? » en croisière (17:42:17).
- **Vol du 27/12** : plus de consigne « Tour et Départ sur la même fréquence » quand ils sont différents (LFPG, 11:42:03) ; carburant annoncé en tonnes accepté (11:10:05) ; SID dite en entier (« ATREX sept Alpha », plus « ATRE7A »).
- **Voix de l'instructeur** : au démarrage, la console dit si Piper ou la voix de l'instructeur manque. Nouveau réglage `instructor` (voice → voicestudio dans config.yaml) pour lui donner une voix VoiceStudio.
- **Tests** : 75 tests, dont les accusés de réception, les niveaux collationnés et les noms de SID.
- Fichiers : `src/main.rs`, `src/brain.rs`, `src/tracker.rs`, `src/checklist.rs`, `src/correct.rs`, `src/config.rs`, `src/voice.rs`, `config.example.yaml`, `Cargo.toml`, `LISEZMOI.md`, `HISTORIQUE.md`.

## 3.7.0 — 25 décembre 2026
X-Plane 12, interphone plus simple et réglages plus courts.

- **X-Plane 12** : ATC IA lit les aéroports au nouvel emplacement de X-Plane 12 (`Global Scenery/Global Airports`), avec un cache séparé de celui de X-Plane 11. La console indique la version au démarrage (« X-Plane 12 (dossier…) »). Au premier lancement, le X-Plane le plus récent trouvé est choisi. La liaison FlyWithLua marchait déjà (25/12 21:18:57 « connecté »).
- **Carte « Simulateur »** dans l'essentiel de la Configuration : liste des X-Plane 11 et 12 trouvés (Steam, autres bibliothèques Steam, dossiers courants) ; on passe de l'un à l'autre sans chercher le dossier dans les réglages avancés (le chemin était resté sur X-Plane 11, 25/12).
- **Interphone, règle du commandant** : tout va au copilote, questions comprises ; l'instructeur seulement si la phrase commence par « Instructeur », quelle que soit la touche. Avant, « Est-ce que tu peux t'occuper des communications radio… ? » partait chez l'instructeur, qui refusait (25/12 21:19:23, 21:19:47, 21:20:15, 21:20:41). Le copilote répond lui-même aux questions de procédure et prend une tâche demandée en forme de question.
- **Réglages avancés** : se replient vraiment (une règle d'affichage l'emportait sur « caché » : « Réglages avancés ne se déplie pas », 25/12) ; case « Chercher un réglage » ; une seule partie ouverte à la fois, qui vient en haut de l'écran.
- **Code plus propre** : les anciennes règles qui devinaient à l'oreille si une phrase était pour l'instructeur sont supprimées.
- **Tests** : 73 tests, dont les aéroports de X-Plane 12 et le tri de l'interphone.
- Fichiers : `src/main.rs`, `src/airport.rs`, `src/copilot.rs`, `src/web.rs`, `ui/index.html`, `Cargo.toml`, `LISEZMOI.md`, `HISTORIQUE.md`.

## 3.6.9 — 20 décembre 2026
Corrections après les vols LFRB → LFPG du 19 décembre (3.6.8) et d'avant (3.6.7), et guidage avec le relief.

- **Aéroports sans fréquence Sol ou Prévol (Brest)** : un autre poste du même aéroport assure ces positions (la Tour, 120.100), comme en vrai. Plus jamais la fréquence d'un autre aéroport (20:45:01 « Contactez le Sol 121.610 », celui de Paris) ni la piste de Paris au roulage à Brest (21:00:32 « piste 27L »). La console de démarrage liste ces positions partagées.
- **Fréquences inventées corrigées** : une fréquence absente des données, ou celle d'un autre aéroport, est remplacée par la vraie fréquence du poste nommé (« Sol 121.900 », « Approche 121.155 » juste après Brest, 3.6.7). Fin de la boucle « Pas de station sur cette fréquence » : le copilote règle la fréquence de la position qu'il appelle avant d'émettre (20:45:15, 20:45:29).
- **Tour et Départ sur la même fréquence** : la bonne position selon le moment du vol (plus de [DÉPART] « TN7, Tour, alignez-vous », 21:14:00). Après le décollage, le Départ identifie l'avion et donne la montée (resté à 10 000 ft de 21:23 à 21:47). L'autorisation de décollage arrive après l'alignement sans la demander.
- **Copilote chargé de la radio** : il collationne et suit chaque transfert en vol, sans question (Contrôle 21:23:20 et Tour 22:20:22 ignorés). Le garde-fou contre les boucles compte désormais 4 collationnements en 90 s, au lieu d'un compteur qui bloquait tout le reste du vol. Un transfert déjà appelé n'est plus reproposé (21:00:15). À Paris, il annonce la piste de Paris (22:24:23 « piste 25L »).
- **Lettre ATIS** : une lettre par aéroport (November, Oscar, Quebec en une minute, 20:44–20:45) ; le copilote ne l'annonce qu'après avoir écouté l'ATIS.
- **Altitude** : une descente non autorisée est toujours signalée, même après un premier écart (de 23 000 à 15 000 ft sans un mot, 22:01–22:06). Le compte rendu d'incident n'est annoncé qu'une fois (répété à 22:20:00). « Niveau 23000 pieds » devient « niveau 230 », « niveau 5000 pieds » devient « 5000 pieds ». Plus de « contactez l'Approche » par l'Approche (22:06:06). En croisière, c'est le Contrôle qui répond.
- **SID et STAR de SimBrief** : ajoutées à la route à l'import (le champ route de SimBrief ne les contient pas) ; l'Approche suit alors la STAR et ses contraintes (22:06:36 : directement 5000 ft sans LUKI9W).
- **Relief (nouveau)** : le script FlyWithLua sonde le relief d'X-Plane autour de l'avion (jusqu'à 25 NM) et devant lui. Sans procédure publiée, le contrôleur ne descend jamais sous le sommet + 1000 ft (+ 2000 ft au-dessus de 5000 ft de relief) ; l'instructeur explique la correction.
- **Guidage radar sur demande (nouveau)** : « demande vecteurs pour l'ILS 27L », « je suis perdu » : le contrôleur connaît le cap vers l'interception (10 NM dans l'axe), l'altitude minimale et l'axe de la piste.
- **TerrainRadar (DrGluck), s'il est installé** : à 60 s ou 30 s du relief, le copilote annonce « Caution terrain » ou « Pull up », le contrôleur fait monter immédiatement, l'instructeur explique, et l'alerte figure au débriefing. Son relief affiché complète la sonde.
- **Check-lists** : « affirmatif » ou « confirmatif » lance la liste proposée même si le contrôle a parlé entre-temps (20:45:05, 20:45:31). Les éléments cochés au bouton « ✓ Coché » sont écrits dans le journal (22:09–22:13). Calage en hPa (« ALTIMETER 978 », pas 29.91) ; vitesses dites en lettres comprises (« V 1 cent trente six »). La Descent n'est proposée qu'à moins de 150 NM de la destination (21:34:19).
- **Phares** : aligné en attente, ils ne s'éteignent plus si l'avion « sort » un instant de la piste (21:17:25–21:17:37).
- **Roulage** : un seul virage annoncé par taxiway (« à droite sur BD9 » puis « à gauche sur BD9 », 22:28:56–22:29:16) ; « vers le poste B13 ».
- **Aérofreins** : rentrés par la commande d'X-Plane (le 787 Magknight refusait la valeur, 22:41:40). À vérifier en vol.
- **Instructeur et copilote** : l'instructeur vérifie ce que le copilote a vraiment fait avant de l'affirmer, et ne donne que les fréquences des données ; « c'est buggé » n'est plus un ordre pour le copilote, et un appel interdit le reste tant que le commandant ne l'autorise pas.
- **Pas changé** : l'anticollision au parking (point 18, 22:47:31), en attente de l'accord du commandant. Le retard de VoiceStudio sur la première phrase et les pertes de liaison restent à surveiller.
- **Tests** : 72 tests, dont Brest sans Sol, les positions nommées, les niveaux, les vitesses en lettres, SID/STAR de SimBrief et le calage en hPa.
- Fichiers : `src/main.rs`, `src/airport.rs`, `src/brain.rs`, `src/tracker.rs`, `src/briefing.rs`, `src/checklist.rs`, `src/copilot.rs`, `src/coach.rs`, `src/xplane.rs`, `xplane/atc_ia_liaison.lua`, `Cargo.toml`, `.gitignore`, `LISEZMOI.md`, `HISTORIQUE.md`.

## 3.6.8 — 16 décembre 2026
Corrections après les vols KLAX → KLAX du 10 décembre et LFPG → LFRB du 11 décembre (faits en 3.6.7), et demandes du 15 et du 16 décembre.

- **Page**
  - **GPS de roulage au centre de l'onglet Radio** dès l'autorisation de roulage : plan en grand, prochaine consigne en gros, messages radio réduits à un bandeau. Retour aux messages une fois aligné ou au poste. Bouton **Messages / Au centre** pour basculer à la main.
  - **Bouton « Cabine »** à côté d'Interphone : tu parles directement à Hina et Moana ; Hina répond selon le moment du vol.
  - **Fréquences réalistes** : au sol, seulement l'aéroport où est vraiment l'avion ; en vol, la fréquence en cours et celle que le contrôle vient de donner ; la destination à l'approche ou à moins de 50 NM. Case **Toutes** pour tout voir.
  - **Avertissement** quand l'avion n'est pas à l'aéroport de départ du plan (ex. à LFRB avec un plan LFPG → LFRB) : inverse le plan ou importe-le depuis SimBrief.
- **COM2 pour l'ATIS** : « mets l'ATIS sur COM2 » règle COM2, COM1 reste sur le contrôle ; l'ATIS est diffusé quand COM2 est sur sa fréquence. Le copilote n'invente plus jamais l'ATIS (11/12 19:43:40 « ATIS Papa, piste 06R » sans changer de fréquence).
- **Fenêtre ATC IA dans X-Plane** : un seul ATIS affiché, le nouveau remplace l'ancien, avec une ligne vide autour (15/12 : Foxtrot et Golf collés).
- **Radio du copilote**
  - « J'appelle » suivi d'un vrai appel, même sans la tâche radio (11/12 20:39:03, 20:58:26, 21:15:23).
  - Fin de la boucle de collationnement avec la Tour (10/12 19:53:59–19:56:05) : un message identique n'est plus relu, et les réponses de check-list ne remettent plus le compteur à zéro.
  - Collationnement au « nous », indicatif une seule fois à la fin : « Roulons point d'arrêt 26R via A, TN7 » (11/12 20:01:20, 20:28:16, 20:41:49).
  - Premier appel sur la nouvelle fréquence seulement après l'avoir réglée (10/12 19:58:23).
  - Après un « négatif », la même proposition n'est refaite qu'au bout de 5 minutes (10/12 19:25–19:28). Un ordre clair (« tu peux demander… ») lève l'attente radio sans « vas-y » (10/12 19:33:12).
  - Fréquences du départ gardées après un rechargement de la configuration en montée (11/12 20:41:34 : Brest au lieu du Départ de Paris).
  - « Au point d'arrêt » seulement une fois arrivé ; sinon il appelle la Tour en y arrivant (11/12 20:34:14). « On est parti » compris (11/12 20:29:19).
  - « Cabine, … » (même « Camine ») transmis à Hina (11/12 20:27:51).
  - Il connaît l'état au sol (vitesse, point d'arrêt, piste, autorisations reçues) : plus de « en attente du repoussage » après l'autorisation (10/12 19:47:50).
- **Contrôle**
  - Clairance avec une SID tirée des procédures de l'aéroport (11/12 20:01:00 « direct LGL ») ; un « négatif pour la SID » est respecté.
  - En croisière : transfert au **Contrôle** (fréquence fictive) loin des aéroports, puis à l'Approche près de la destination (11/12 20:58:04).
  - Descente par paliers quand l'avion est au-dessus du plan (11/12 : niveau 170 pendant 16 minutes, +8889 ft à 18 NM).
  - Petit écart d'altitude : « vérifiez votre altitude », pas « remontez » (11/12 21:15:30).
  - Tour : pas de « autorisé décollage » juste après « alignez-vous et attendez » sans être aligné (10/12 19:53:23–19:53:41).
- **Alertes d'attitude** : « Bank angle » au-delà de 35°, « Sink rate » en descente extrême, par le copilote et l'instructeur (11/12 21:19:41–21:20:27).
- **Phares d'atterrissage** : éteints aussi en palier à 10 000 ft (10/12 20:01:39) ; les trois phares du 787 commandés ; le copilote ne rallume plus ce que le commandant a éteint (10/12 20:03:51).
- **Check-lists** : longue réponse qui commence par le nom du point (PFD, MCP) acceptée (10/12 19:35:46) ; « au point d'arrêt » reproposée au point d'arrêt (10/12 19:48:46) ; « 8264 » compris « V2 164 » (10/12 19:38:17).
- **Roulage** : pas d'annonce avant le démarrage des moteurs (10/12 19:42:12).
- **Instructeur** : tient compte de la tâche radio confiée au copilote (11/12 20:58:58) ; plus de « normal en montée » en palier à 10 000 ft (10/12 20:02:56).
- **Pas changé** : l'anticollision au parking (point 18), en attente de l'accord du commandant. VoiceStudio (délai juste après le préchauffage) reste à surveiller.
- **Tests** : 67 tests, dont le collationnement au « nous » et l'ATIS unique du bandeau.
- Fichiers : `src/main.rs`, `src/copilot.rs`, `src/checklist.rs`, `src/coach.rs`, `src/brain.rs`, `src/banner.rs`, `src/xplane.rs`, `src/mic.rs`, `src/web.rs`, `ui/index.html`, `xplane/atc_ia_bandeau.lua`, `Cargo.toml`, `LISEZMOI.md`, `HISTORIQUE.md`.

## 3.6.7 — 6 décembre 2026
Voix des PNC, et corrections après le vol KLAX → KLAX du 6 décembre (16:50 à 17:54, fait encore en 3.6.5).

- **Deux PNC avec des voix VoiceStudio** : Hina, chef de cabine (`PNC_FR_f`), et Moana, au fond de la cabine (`PNC_FR2_f`), qui annonce « cabine parée pour le décollage / l'atterrissage ». Voix d'interphone, sans effet radio ; Piper en secours. Réglages : `voice.voicestudio.cabin` et `cabin2`, prénom du second PNC dans `crew.cabin_name2` (Configuration → Chef de cabine). La console de démarrage cite les deux voix.
- **Cabine jamais à la radio** : « contacte PNC », « l'hôtesse », le prénom des PNC → interphone (17:41:37 : « Tour, TN7, demande information cabine »). « L'hôtesse de cabine » n'est plus changée en OTTES (17:49:02).
- **Collationnement d'une autorisation de décollage ou d'atterrissage** : toujours avec la piste, sans les mots du contrôleur (« collationnez », « négatif ») ; fin de la boucle de 17:41:48 à 17:42:13.
- **Altitude** : le copilote n'affiche plus une altitude plus basse que l'autorisation ; il la rappelle et propose de demander la descente (17:38:26 : 1800 ft affichés avec 3600 autorisés).
- **Relire une clairance n'est pas une consigne** : « Descendons 6000 pieds pour WAKER » ne déclenche plus « Je collationne, ou je négocie ? » (17:35:17).
- **« Non, rappelle l'approche… »** : la check-list attend et la demande est faite (17:37:40).
- **Check-lists** : une liste repoussée est reproposée 90 s plus tard si elle a encore lieu d'être ; posés, la Landing (comme Descent et Approach) n'est plus lue, l'After landing est proposée (17:43:33). Une liste lancée d'un bouton de la page est notée dans le journal (« (bouton de la page) … »), pour comprendre les départs « tout seuls » de 17:26:53, 17:31:31 et 17:46:49.
- **Micro** : « spérmatif », « Fermatif » = affirmatif (17:18:07, 17:39:12). Avec la vérification avant émission, une phrase pour l'équipage dite sur l'alternat radio (« Contacte la cabine… ») part directement à l'interphone (17:11:50, 17:13:02).
- **Copilote à jour** : il connaît la dernière réponse du contrôle (plus de « j'attends leur réponse » après elle, 17:00:15) ; « Repoussage terminé » seulement si l'avion a vraiment reculé de 15 m (17:07:56). Chiffres répétés tels quels (« vitesse 164 », pas « V2 164 ») ; après un « négatif », il demande ce qui est faux (17:10:17–17:10:46).
- **Instructeur** : il connaît les autorisations en cours et les derniers messages radio (plus de doute sur un décollage donné après « alignez-vous et attendez », 17:19:15). Une question sur ce que fait le copilote (« tu n'as pas entendu ? je t'ai demandé… ») va au copilote (17:50:52).
- **Phare de roulage** : après l'atterrissage, il reste allumé jusqu'au poste, même en traversant une piste (17:43:17–17:43:37).
- **Transfert** déjà donné par le contrôleur : pas répété par le radar (Tour à 17:38:55 et 17:39:16).
- **Pas changé** : l'anticollision au parking (point 18, 17:50:27 et 17:51:18), en attente de l'accord du commandant.
- **Tests** : 66 tests, dont les voix PNC, le collationnement avec la piste, « affirmatif » et « l'hôtesse de cabine ».
- Fichiers : `src/main.rs`, `src/voice.rs`, `src/config.rs`, `src/copilot.rs`, `src/checklist.rs`, `src/correct.rs`, `src/tracker.rs`, `src/voicestudio.rs`, `ui/index.html`, `config.example.yaml`, `Cargo.toml`, `LISEZMOI.md`, `HISTORIQUE.md`.

## 3.6.6 — 6 décembre 2026
Corrections après le vol KLAX → KLAX du 5 décembre (journal de 19:58 à 21:18).

- **Copilote**
  - **Phrases coupées** (20:02:16 « …avant le déc… ») : sa réponse était coupée à 160 caractères avant d'être dite. Limite portée à 400, et l'IA doit répondre en deux phrases complètes au plus.
  - **Il suit les échanges qu'il lance** : quand il vient d'appeler le contrôle lui-même, il collationne la réponse et change de fréquence au transfert (« contactez le Départ 125.200 »), puis fait le premier appel. Avant, il ne le faisait qu'avec la tâche « radio » (20:37:27 → 20:41:27, 20:50:49 → 20:57:24, 20:58:25 → 21:00:06, 21:03:19 → 21:05:39). Dès que le commandant parle lui-même au contrôle, c'est de nouveau lui qui gère.
  - **Instructions de piste toujours collationnées** : « alignez-vous et attendez » → « alignons-nous … et attendons », « maintenez position » → « maintenons position » (20:30:04).
  - **« Établi » seulement LOC capté** (20:57:54 alors que le LOC était « off », à 2974 m de l'axe) : il dit « Pas encore établi » et fait l'appel tout seul dès la capture.
  - **Flow** : une commande que l'avion a refusée (« Rentrer les aérofreins », 21:12:08) n'est plus retentée pendant la session ; il la rappelle au commandant.
- **Tour**
  - Plus de « maintenez position, trafic au décollage » sans trafic réel (aucun décollage entre 20:00 et 20:36), ni de second « alignez-vous » : au point d'arrêt, alignement ; aligné, autorisation de décollage.
  - Aligné et arrêté 20 s sans nouvelles ni trafic : la Tour donne d'elle-même le décollage (avant : relance obligatoire, 6 minutes d'attente).
- **Altitudes** : « maintenez 3600 pieds » donné à un avion nettement plus haut devient « descendez 3600 pieds » (20:56:26).
- **ATIS** : heure d'observation lisible (« observation de 19 heures 50 UTC » au lieu de « heure 050 dix-neuf »).
- **Roulage**
  - Une annonce n'est plus répétée après un recalcul identique (20:21:38 et 20:21:43 « Prochaine à droite sur T »).
  - À l'arrivée, pas d'itinéraire ni d'annonces avant l'autorisation du Sol (21:03:59), sauf si personne ne la donne 3 minutes après avoir dégagé.
- **Check-lists** : la Before takeoff n'est plus proposée en roulant tant que la Before start n'est pas faite (elle l'est au point d'arrêt) ; la Before start oubliée est rappelée une fois au début du roulage.
- **Hina** : « portes désarmées, débarquement » seulement au poste (arrêté, frein de parc serré ou moteurs coupés), plus pendant le roulage (21:04:40).
- **Liaison FlyWithLua** : l'indicatif de la balise ILS était mal lu (« IP » au lieu de « IGPE »), d'où la fausse alerte de l'instructeur (20:51:01). Le script relit le texte entier. Il est mis à jour au lancement d'ATC IA : redémarre X-Plane (ou recharge les scripts FlyWithLua) une fois.
- **Suivi de finale** : cap et relèvement que le 787 ne fournit pas affichés « — » au lieu de « crs 0 » et « relèvement +90° ».
- **Pas changé** : l'anticollision au parking (point 18, 21:15:09–21:15:28), en attente de l'accord du commandant.
- **Tests** : 65 tests, dont le script Lua avec un FlyWithLua qui rend le texte « à partir de i », « maintenez » → « descendez », collationnements à la première personne, piste occupée par le trafic.
- Fichiers : `src/main.rs`, `src/copilot.rs`, `src/checklist.rs`, `src/crew.rs`, `src/coach.rs`, `src/xplane.rs`, `xplane/atc_ia_liaison.lua`, `tests/lua/faux_flywithlua.lua`, `Cargo.toml`, `LISEZMOI.md`, `HISTORIQUE.md`.

## 3.6.5 — 5 décembre 2026
**VoiceStudio lancé et fermé par ATC IA.**

- **Au démarrage** : si VoiceStudio ne répond pas, ATC IA le lance (`voicestudio`, trouvé dans le PATH ou dans `~/.local/bin`), attend qu'il réponde jusqu'à 2 minutes, puis le préchauffe. Console : « VoiceStudio fermé : je le lance… », « VoiceStudio démarre encore (20 s)… », « VoiceStudio démarré en … s ». Échec (commande introuvable, trop long) : message clair, et Piper parle à sa place.
- **En quittant** (Ctrl+C, `/q`) : VoiceStudio est refermé, seulement s'il a été lancé par ATC IA. Il tourne dans son propre groupe de processus, fermé en entier ; si l'application s'est détachée de son lanceur, elle est retrouvée par son nom (`voicestudio-desktop`). Ctrl+C est maintenant intercepté pour fermer proprement.
- **Configuration** (`voice.voicestudio`) : `autostart` (oui), `start_command` (`voicestudio`), `start_wait_s` (120), `close_on_exit` (oui). Ce que VoiceStudio écrit au démarrage : `voicestudio-demarrage.log` dans le dossier de données.
- **Tests** : 65 tests, dont un faux VoiceStudio lancé automatiquement puis refermé. Essai complet : lancé en 4 s, refermé au Ctrl+C.
- Fichiers : `src/voicestudio.rs`, `src/main.rs`, `src/config.rs`, `config.example.yaml`, `Cargo.toml` (bibliothèque `ctrlc`), `LISEZMOI.md`, `HISTORIQUE.md`.

## 3.6.4 — 5 décembre 2026
Corrections après le premier essai de la 3.6.3 (journal du 5 décembre, 10:47).

- **Faux atterrissage au démarrage** (10:48:31 : « L'avion est à 0 NM en finale, 0 ft », puis cabine parée pour l'atterrissage, Landing et Parking checklists, débarquement en 3 s). ATC IA était lancé avant X-Plane : à la première lecture, X-Plane a dit « pas au sol » alors que l'avion était posé au parking de KLAX (vol KLAX → KLAX).
  - Un avion presque immobile (moins de 5 kt, moins de 40 kt indiqués) et à moins de 60 ft du sol est compté au sol, quoi que dise X-Plane (`src/tracker.rs`).
  - Les 5 premières secondes après la connexion sont ignorées, le temps qu'X-Plane finisse de charger le vol (`src/main.rs`).
- **Première phrase de VoiceStudio trop lente** (10:48:43 : « délai dépassé → Piper ») : VoiceStudio charge son modèle sur la carte graphique à la première demande.
  - Préchauffage dès le démarrage : une courte phrase générée sans être jouée, dans un fil à part (la console dit « VoiceStudio prêt (… s pour charger le modèle) »).
  - La première phrase a droit à 60 s ; les suivantes au délai normal (10 s) (`src/voicestudio.rs`).
- **Tests** : 64 tests, dont un avion immobile au parking qui reste au sol, et une première phrase lente qui passe.
- Fichiers : `src/tracker.rs`, `src/main.rs`, `src/voicestudio.rs`, `src/xplane.rs` (fonction de test rendue accessible), `Cargo.toml`, `HISTORIQUE.md`, `LISEZMOI.md`.

## 3.6.3 — 5 décembre 2026
**Voix VoiceStudio** dans l'ATC (chantier de AGENTS.md § 5).

- **Pourquoi** : les voix Piper butent sur le début des phrases ; le commandant a cloné ses propres voix dans VoiceStudio (modèle OmniVoice, sur la RTX 5080).
- **Nouveau module `src/voicestudio.rs`** : au démarrage, `GET /health` puis `GET /profiles` (nom → identifiant, rien en dur) ; console « VoiceStudio OK » ou « VoiceStudio absent → Piper ». Chaque phrase : `POST /v1/audio/speech` avec `model: omnivoice`, la langue (French/English) et une graine fixe (42), sans `num_step` ni `guidance_scale`, délai maximal 10 s.
- **Secours Piper** (`src/voice.rs`) : chaque voix VoiceStudio garde sa voix Piper ; en cas d'absence, d'erreur ou de délai dépassé, Piper dit la phrase et le journal l'indique. Après un échec, VoiceStudio est laissé de côté une minute pour ne pas retarder chaque message. Jamais de silence, jamais de plantage.
- **Choix des voix dans la configuration** (`config.rs`, `config.example.yaml`, section `voice.voicestudio`) : une voix par position, le contrôleur américain, le copilote, les pilotes du trafic par compagnie (préfixe OACI, `crew::airline_icao`) avec une réserve par hachage stable de l'indicatif. Une configuration plus ancienne prend ces valeurs par défaut.
- **Effet radio** (`src/audio.rs`) remplacé par les réglages validés : 250 ms de silence avant et 450 ms après, passe-haut 300 Hz et passe-bas 3200 Hz (2 étages), compresseur (−24 dB, ratio 6, 5/60 ms, +8 dB), saturation douce, limiteur à 0,9, souffle rose 400–3000 Hz (`voice.radio_noise`, 0,04). Il s'applique à toutes les voix du contrôle, Piper compris.
- **Page** : Configuration → Voix, choix du moteur et adresse de VoiceStudio (`ui/index.html`).
- **Non fait, à décider** : langue choisie selon la compagnie et le pays de l'aéroport (la voix suit pour l'instant la langue du contrôle) ; cache des sons ; VoiceStudio sur un autre PC.
- **Tests** : 63 tests, dont un faux VoiceStudio (profils, synthèse, absent, trop lent), le plan des voix (Tour, copilote, BAW toujours britannique, réserve stable) et la chaîne complète (file d'attente, effet radio, VoiceStudio fermé → Piper). Essai avec `faux-xplane` sans X-Plane : « VoiceStudio OK (19 voix) », la Prévol parle avec ATC_FR_Sol ; VoiceStudio fermé : « VoiceStudio absent → Piper », sans plantage.
- Fichiers : `src/voicestudio.rs` (nouveau), `src/voice.rs`, `src/audio.rs`, `src/config.rs`, `src/crew.rs`, `src/main.rs`, `ui/index.html`, `config.example.yaml`, `LISEZMOI.md`, `HISTORIQUE.md`, `Cargo.toml`.

## 3.6.2 — 5 décembre 2026
**Liaison avec X-Plane par FlyWithLua**, sans le réseau UDP d'X-Plane.

- **Le problème** : sous Ubuntu, X-Plane 11 lancé par Proton n'arrive pas à démarrer son réseau (« Échec de l'initialisation de la connectivité réseau UDP (RAKNET) », `SOCKET_PORT_ALREADY_IN_USE` dans Log.txt). Il n'écoute plus ATC IA : ses demandes s'empilent sans réponse, puis X-Plane affiche l'alerte et se ferme dès qu'ATC IA démarre.
- **Nouveau script `atc_ia_liaison.lua`** : il lit lui-même les valeurs de l'avion (position, altitude, vitesses, COM1, transpondeur, feux, train, volets, pilote automatique, ILS…) 10 fois par seconde et les écrit dans `Output/atc_ia_donnees.txt`. Il exécute les ordres d'ATC IA (commandes du cockpit, réglage de COM1, du transpondeur, des feux…) qu'il lit dans `Output/atc_ia_ordres.txt`. ATC IA lui dit quelles valeurs lire dans `Output/atc_ia_abonnement.txt`.
- **Aucun ordre rejoué** : au chargement du script, les ordres déjà présents dans le fichier sont ignorés ; chaque ordre n'est exécuté qu'une fois.
- **Sans risque pour X-Plane** : une valeur absente de l'avion vaut 0 et n'arrête pas le script ; une erreur n'est notée qu'une fois dans Log.txt.
- **Installation automatique** : au démarrage, ATC IA installe ou met à jour le script dans `Resources/plugins/FlyWithLua/Scripts`. Le bouton « Installer le bandeau » l'installe aussi.
- **Choix de la liaison** (Configuration → X-Plane, ou `xplane.link` dans config.yaml) : Automatique (FlyWithLua sous Linux, UDP sous Windows), FlyWithLua ou Réseau UDP. Une configuration sans ce réglage passe en Automatique.
- **Tests** : 58 tests, dont un essai de bout en bout du vrai script Lua avec un faux FlyWithLua (`tests/lua/faux_flywithlua.lua`).

## 3.6.1 — 1er décembre 2026
**Version pour Ubuntu (Linux)**, en plus de Windows (rien ne change sous Windows).

- **Installation** : `bash installer_ubuntu.sh` (paquets, Rust, compilation, groupe « input »), puis `./lancer_ubuntu.sh`.
- **Voix d'IA Piper** : sous Linux il n'y a pas de voix Windows. Au premier lancement, ATC IA télécharge le moteur Piper pour Linux et trois modèles : Pierre et Jessica (français), 125 voix (pour que chaque contrôleur ait la sienne) et Ryan (anglais). Une voix Windows reprise d'une ancienne configuration est ignorée.
- **Son** : lu par PipeWire (pw-play), PulseAudio (paplay) ou ALSA (aplay), coupé dès que tu appuies sur l'alternat.
- **Alternat** : touche du clavier (lecture de /dev/input, groupe « input »), bouton de joystick (/dev/input/js0…), boutons de la page.
- **Whisper sur le PC** : compilé depuis les sources officielles de whisper.cpp quand tu l'installes (git, cmake).
- **Dossier d'X-Plane** trouvé tout seul dans Steam ; la page s'ouvre dans le navigateur par défaut.

## 3.6.0 — 29 novembre 2026
Nouvelle page, d'après les maquettes choisies (proposition C).

- **Onglets en icônes** : Radio (antenne), Roulage (tracé), Instructeur (toque), et une **roue crantée** pour la Configuration.
- **Configuration : l'essentiel d'abord.**
  - En haut : le vol (KLAX → KLAX, THT7 « TN7 », 10000 ft), la **langue du contrôle** (Français / Anglais), le **prénom du copilote** (Marcel par défaut) et le **prénom du chef de cabine** (Hina par défaut).
  - Juste dessous, **« Qui est avec moi dans le cockpit »** : Seul, Avec l'instructeur, ou Instructeur + copilote.
  - Tout le reste est dans **« Réglages avancés »**, en sections repliables avec une icône et un résumé d'une ligne (« Instructeur : activé · par écrit »). La page retient ce qui est ouvert.
  - Nouvelle section **Débogage** (tout décoché par défaut) : lignes ILS / finale, messages radar, recalculs du roulage. Décochées, elles ne s'affichent plus sur la page ni dans la console ; journal.txt les garde toujours.
- **Prénoms** : le prénom du copilote se règle sur la page ou à la voix (« Je t'appellerai… ») ; les deux restent d'accord. Le chef de cabine signe ses annonces (« Hina : cabine parée pour le décollage »).
- **Chat silencieux** (onglet Radio) : choisis à qui tu écris, **Radio**, **Marcel** ou **Instructeur**. Les **réponses prêtes** changent avec le destinataire et le moment du vol ; quand le contrôle vient de parler, son collationnement est la première bulle. Un clic met la phrase dans la zone de saisie.
- **Interphone** : troisième bouton à maintenir, **« Interphone (Marcel) »** : ce que tu dis va au copilote seul, sans passer par la radio.
- **Onglet Roulage** : le guidage au sol en grand (plan, prochain virage, itinéraire, guide d'accostage). Bouton « Agrandir » dans la carte Guidage au sol. Sur le plan de la page, ton avion est un triangle jaune.

## 3.5.10 — 29 novembre 2026
Corrections après le vol du 29/11 (3.5.9, KLAX → KLAX), et plan de roulage amélioré dans X-Plane.

**Copilote**
- **Il fait ce qu'il annonce.** « Peux-tu demander la clairance ? », « contacte le Départ » sont des ordres : il appelle tout de suite, sans redemander ton accord. Quand il dit « je demande », « je contacte » ou « je passe sur… », l'appel part vraiment.
- **Il ne dit plus qu'une demande « est partie » si ce n'est pas vrai** : il sait ce qu'il a réellement émis.
- **« …, tu confirmes, copilote ? » / « …, Marcel ? »** : un appel en fin de phrase va aussi au copilote.
- **Fréquence réglée par toi** : il fait l'appel tout de suite, même si tu lui as parlé à l'interphone juste avant (seules tes émissions radio comptent).
- **Après l'atterrissage, il propose de passer sur le Sol** même pendant la check-list After landing : plus de roulage au poste sans autorisation.
- **Premier appel après un transfert** : « Départ, TN7, passant 2300 pieds pour 10000 pieds », au lieu de « demandons contact ».

**Contrôle**
- **Collationnements complets** : « montez et maintenez 10000 pieds », « cap 100 » sont toujours répétés (fini le « TN7 » tout seul).
- **« Alignez-vous piste 06R et attendez »** quand le décollage n'est pas encore autorisé.
- **Pas de transfert avant le collationnement** : « contactez la Tour » attend que « autorisé approche ILS » soit collationné.
- **Transfert à la Tour respecté** : le copilote ne te renvoie plus vers l'Approche quand elle vient de te transférer à la Tour.
- **Cartes strictes** : les caps radar donnent directement l'altitude de la carte (« cap 100, descendez 3600 pieds pour OTTES »). Plus de va-et-vient 4500 / 3600.

**Check-lists et instructeur**
- La Before takeoff reportée « au point d'arrêt » n'est plus proposée aux points d'arrêt des pistes traversées en roulant.
- Une liste déjà en cours n'est plus recommencée. « Négatif, … » ou une phrase sans rapport (« obligé de descendre à 1800 pieds… ») n'est plus prise pour une réponse : elle va au copilote.
- **Instructeur** : avec une route dans le FMC, il conseille le LNAV (le cap seulement pour les caps du contrôle).
- **Débriefing** : l'écart d'axe au toucher est mesuré sur la piste de l'approche, pas sur la parallèle (plus de « 212 m à droite »).
- **Phare de roulage** : il ne clignote plus pendant le repoussage ; il s'allume avec l'autorisation de roulage.

**Plan de roulage dans X-Plane** (réinstalle le bandeau : Configuration → X-Plane)
- **Ton avion** : triangle jaune bordé de noir au centre. **Le nord** : triangle blanc « N » au bord du plan.
- Les flèches gauche/droite du guide d'accostage s'affichent (elles étaient invisibles avec certaines versions de FlyWithLua).
- **Déplacer le plan** : attrape son bandeau du haut à la souris et glisse-le. **−** et **+** changent sa taille, **x** le masque. Position, taille et masquage sont gardés d'un vol à l'autre.
- **Le faire réapparaître** : bouton « Plan dans X-Plane » sur la page (onglet Radio, Guidage au sol), la commande `FlyWithLua/ATC_IA/plan_roulage`, ou tout seul au prochain roulage.
- Au poste, le bandeau du plan affiche la même distance que le guide d'accostage (roue avant), puis « STOP ».

## 3.5.9 — 29 novembre 2026
Corrections des fréquences après le vol du 29/11 (3.5.8, KLAX → KLAX avec touch-and-go).

- **Touch-and-go** : plus de « dégagez la piste, contactez le Sol » au toucher. Le Sol n'est donné qu'une fois l'avion ralenti sous 80 kt. Un transfert au Sol reçu par erreur est effacé dès que l'avion remonte, et le copilote ne propose plus d'aller sur le Sol en vol.
- **Pas d'« autorisé atterrissage » pendant la remontée** : il faut une vraie descente, et aucune alerte « courte finale » n'est donnée dans les 3 minutes qui suivent une remise de gaz. Si la Tour renvoie l'avion à l'Approche ou au Départ en vol, l'ancienne autorisation d'atterrissage est annulée.
- **Une seule annonce quand le copilote change de station** : plus de « je demande à la Tour » suivi de « je passe sur l'Approche ».
- **Plus d'appel en double** : quand le copilote a déjà parlé sur une fréquence, le transfert vers elle est terminé. Plus de second premier appel si tu avais réglé la fréquence toi-même, et plus de « J'appelle » dans le vide.
- **Transfert à la Tour** : l'Approche transfère dès 15 NM quand l'approche est autorisée. Le copilote ne quitte plus l'Approche de lui-même : il annonce « établi ILS » et attend le transfert.
- **« Vous dépassez votre altitude »** : plus d'alerte juste après une clairance de descente (l'avion était au-dessus, il commence à descendre) ; 30 s pour réagir.
- **Prénom** : « Marcel » est le prénom du copilote ; il ne t'appelle plus Marcel, il t'appelle « commandant ».
- **Calage d'accostage** : il se fait aussi moteurs allumés, tant que l'avion n'a pas bougé de sa place, même si X-Plane finit de charger le vol après la connexion.

## 3.5.8 — 29 novembre 2026
Corrections du copilote après le vol du 28/11 (3.5.7), et guide d'accostage calé sur le marquage au sol.

- **Guide d'accostage calé sur le marquage** : quand tu démarres un vol garé au poste (moteurs coupés, frein de parc), le programme mesure où X-Plane a posé l'avion, c'est-à-dire sur le marquage, et le guide t'arrête ensuite exactement là. Tu peux aussi le régler toi-même : arrête-toi sur la marque et dis « on est sur le marquage » (ou tape `/marquage`). Le réglage est gardé dans `calage_accostage.txt` (dossier de données) ; celui que tu donnes n'est jamais remplacé.
- **Remise de gaz** : les autorisations d'approche et d'atterrissage sont effacées ; le copilote ne refuse plus la montée demandée par le contrôle et peut redemander l'approche.
- **Transfert en attente** : si tu demandes quelque chose au copilote alors que le contrôle vient de nous transférer, il passe d'abord sur la nouvelle fréquence et pose la question là.
- **Fréquence réglée par toi** : si tu affiches toi-même la fréquence du transfert, le copilote fait l'appel sur cette fréquence.
- **Clairance** : le copilote connaît la clairance exacte reçue au Prévol (il n'invente plus de SID).
- Une consigne d'altitude est effacée dès que la nouvelle autorisation arrive (plus de faux conflit « on avait 6000 »).
- **« Marcel »** : « Je t'appellerai Marcel » enregistre le prénom du copilote (gardé d'un vol à l'autre) ; une phrase qui commence par « Marcel », « Copilote » ou « Bonjour Marcel » va au copilote, même sur l'alternat de l'instructeur ou de la radio. L'instructeur ne se fait plus passer pour le copilote.
- **Cabine** : le copilote ne dit plus qu'il ne peut pas joindre la cabine (« appelle la cabine », « demande un rendu compte »).
- **Strobes** : plus rallumés pendant le roulement après l'atterrissage.
- Plus de « Piste dégagée, j'appelle le Sol ? » une fois arrivé au poste.
- La check-list After takeoff n'est plus relancée par un « ok » destiné à un transfert, ni relue une fois faite.

## 3.5.7 — 28 novembre 2026
Corrections après le vol du 28/11 (3.5.6, KLAX → KLAX, route FIM ZUUMA WAKER KILIE). Testé sur le vrai fichier KLAX.dat.

- **KRSPI 4000 n'arrive plus** : il venait d'une autre transition de l'ILS 06R (EXERT). L'approche ne garde que la transition prise par ta route (FIM : WAKER 6000, KILIE 5600, OTTES 3600) puis le segment final (GUPPI 1800). Le seuil et la remise de gaz (AMTRA) ne comptent plus comme contraintes.
- Arrivée sans nom dans la route : le programme prend celle qui partage **le plus de points** avec ta route (ZUUMA2, qui a ZUUMA et WAKER) au lieu de la première trouvée (DOWNE4).
- Résultat vérifié par un test automatique : ZUUMA 9000–11000, WAKER 6000, KILIE 5600, OTTES 3600, GUPPI 1800, rien d'autre.
- **Clairance** : altitude initiale = ton niveau de croisière s'il est bas (10000 ft), plus une valeur au hasard (4000, 5000).
- **Guide d'accostage** : la distance se mesure depuis le **train avant** (c'est lui que marque le poste), plus depuis le centre de l'avion. Un 787 s'arrêtait 25 m trop loin.
- **Copilote, transfert sans réponse** : 2 relances au plus, puis un rappel toutes les 2 minutes, 5 fois au total ; rien pendant la pause d'X-Plane ; « arrête de répéter » / « j'ai entendu » le fait taire (la question reste en attente).
- « Oui j'ai entendu, j'étais en train de… » : une phrase qui commence par oui / ok / affirmatif vaut accord, même longue.

## 3.5.6 — 28 novembre 2026
Plan de roulage dans X-Plane (script du bandeau) revu. Réinstalle le bandeau (Configuration → X-Plane → Installer le bandeau).

- Les taxiways et l'itinéraire sont coupés au bord du cadre au lieu de disparaître : réseau et trajet complets.
- En haut du plan, le **prochain virage en gros** : flèche, « DROITE sur D dans 120 m » (ou le point d'arrivée et la distance restante).
- La consigne s'affiche sur deux lignes, sans être coupée.
- Itinéraire jaune vif avec un liseré sombre ; pistes en rouge plus large ; **point d'arrêt** marqué d'une barre rouge, poste d'un carré jaune.
- Noms en étiquettes lisibles, un seul par endroit, ceux de ton itinéraire en jaune.
- Avion plus gros et contrasté ; échelle de 100 m ; cadre plus grand (360 pixels).
- **Zoom automatique** : plus près à l'arrêt et avant un virage, plus loin en ligne droite.
- **Coin de l'écran au choix** : macro « ATC IA : plan de roulage, coin suivant » ou commande `FlyWithLua/ATC_IA/plan_roulage_coin` (bas droite → bas gauche → haut gauche → haut droite).

## 3.5.5 — 27 novembre 2026
Corrections après le vol du 26/11 (3.5.4, KLAX → KLAX, route FIM ZUUMA WAKER KILIE).

Carte stricte et procédures
- Les contraintes d'une arrivée ne viennent plus que de **la branche volée** : ta transition (ZUUMA), le tronc commun et la branche de ta piste (06R). Plus de points d'une autre branche (KRSPI 4000) ni d'une autre piste.
- La transition est cherchée dans toute la route avant les simples points (avant, KILIE faisait oublier ZUUMA).
- Route faite de points, sans nom de STAR : seuls les points de ta route comptent (WAKER 6000, KILIE 5600), puis ceux de l'approche (OTTES 3600, GUPPI 1800), dans l'ordre. Le contrôle dit « descendez 6000 pieds pour WAKER », jamais « via l'arrivée DOWNE4 ».
- Route sans SID : le Prévol n'impose plus de départ deviné (CHATY5) ; « après décollage, direct FIM ».
- Garde-fou : rien pendant le départ et la montée ; jamais sur une autorisation d'approche ILS ; un « maintenez » qui rappelle l'altitude autorisée n'est plus remplacé ; toujours la prochaine contrainte, jamais une plus basse. Après le dernier point de l'arrivée, un cap radar reste permis.
- Autorisation ILS en carte stricte : « autorisé approche ILS piste 06R, 3600 pieds jusqu'à OTTES ».
- Les noms d'aéroport et de piste écrits dans la route (« KLAX 06R … 06R KLAX ») sont ignorés.

Copilote, contrôle et roulage
- Transfert vers la Tour en finale : sans réponse, le copilote repose la question toutes les 15 s, en insistant (« on est à 6 nautiques et toujours pas sur la nouvelle fréquence »). L'Approche ne répète plus le transfert comme un nouveau message.
- Guidage au sol arrêté dès l'alignement ou l'autorisation de décoller (plus d'« itinéraire figé » pendant la course au décollage).
- « La before takeoff, on la fera au point d'arrêt » : proposée seulement au point d'arrêt (ou une fois aligné).
- Premier appel au Départ déjà à l'altitude autorisée : « 10000 pieds » (plus « passant 10000 pour 10000 »).
- Le copilote ne répète plus deux fois la même phrase.

Check-lists
- **Réponse attendue remplie avec les vraies valeurs** quand X-Plane les donne : cap et calage (Flight instruments), carburant en kilos, altitude du MCP, réglage d'autofrein, V1/VR/V2 annoncées. Un blanc inconnu reste « ___ ».
- **Explication en français** sous l'élément en cours (page web) : quoi vérifier, où, quoi répondre.
- **Bandeau X-Plane** : l'élément en cours et sa réponse (« CHECK-LIST Before start · Fuel -> 19700 KILOS, ON BOARD »), avec l'explication. Réinstalle le bandeau.
- Fin de liste : les éléments vérifiés tout seuls sont annoncés (« Flaps UP : vérifié. After takeoff checklist completed. »).
- Autofrein : « armé sur trois », « three » acceptés comme réglage annoncé.
- Le copilote ne promet plus de modifier une liste : elle se modifie dans checklists.yaml.

Reconnaissance vocale
- Nouveaux mots : Capincole → cabin call, Sid Belsign → seat belt sign, Dorsoto → doors auto, Ricole → recall, Poule → fuel, ream → trim, Vitou → V2, tree → three.
- Un mot courant (« plus », « tout », « cap »…) n'est plus remplacé par un nom de point (« Plus, collationne » devenait « PLLUT collationne ») ; un mot en majuscule en début de phrase n'est pris pour un point que s'il est exact.
- Instructeur : pendant une check-list, une question floue porte d'abord sur l'élément lu (le bouton Cabin call, pas la page SID/STAR).
- Un appui très bref et muet sur l'alternat est ignoré, sans message.

## 3.5.4 — 25 novembre 2026
Carte stricte, poste de stationnement et guide d'accostage, corrections après le vol du 25/11 au soir.

- **Carte stricte** (réglage, activé) : altitude exacte de la carte à chaque point de l'arrivée, descente point par point ou « via l'arrivée », pas d'annulation ni de caps avant le dernier point ; contrôle exact au passage.
- **Poste de stationnement** : poste du départ repéré (ou poste au contact pour gros porteur), attribué par le Sol (« roulez au poste 52A »), guidage jusqu'au poste.
- **Guide d'accostage** à moins de 70 m (X-Plane et page) : distance, barre, flèches, STOP / TROP LOIN ; « Stop » du copilote.
- **Son du contrôle et du trafic** à 50 % pendant une check-list (réglable).
- Débriefing : piste du toucher = piste de l'approche (plus de « 06L, 207 m à droite »).
- Check-lists : « affirmatif » accepté ; au sol avant le vol, jamais une liste d'après le décollage ; « take off » = takeoff ; « appelle-moi / avertis-moi quand … » = rappel ; « je t'ai pas demandé de la lancer » arrête et reporte.
- En vol, une check-list ne bloque plus la question de transfert.
- Collationnement : plus de doublon « dégageons… dégagez… ».
- Itinéraire de retour calculé une fois la piste dégagée.

## 3.5.3 — 25 novembre 2026
Corrections après le vol du 25/11 (3.5.2, KLAX → KLAX, toucher 288 ft/min).

Copilote et accord
- Un « oui » ne vaut que pour l'appel proposé (30 s) ; la question s'efface quand un appel a lieu ou que l'étape change (plus d'appel « en montée initiale » sur la piste après « ok, c'est parti »).
- Pas de question pendant une check-list ; en vol, question de transfert reposée au bout de 20 s ; transfert abandonné au parking.
- Une question du commandant (« qui demande le repoussage ? ») : réponse et proposition, pas d'appel.
- « Contact l'ATIS d'abord », « passe sur le Sol » sans « Copilote » : pour le copilote, plus pour le contrôle.
- « Stop checklist » n'est plus pris pour « tais-toi ».

Contrôle et radio
- Vol local (KLAX → KLAX) : clairance délivrée normalement.
- Plancher de la carte appliqué aussi quand l'altitude n'est que dans la phrase du contrôleur ; pas de cap radar ni de descente avant un point contraint plus haut (WAKER) ; une contrainte abaissée par le contrôleur n'est plus reprochée au débriefing.
- Alerte « stabilisé sous l'altitude autorisée » seulement 45 s après une nouvelle autorisation.
- Plus d'indicatif doublé (« Prévol, TN7, TN7 ») ni de collationnement en double (« roulons… roulez… »).
- En check-list, « contacte la tour… », « demande d'autorisation… » ne sont plus pris pour des réponses.

Reconnaissance, roulage, ILS
- « Jacklist » → checklist ; noms de points prononcés à la française (« hôtesse » → OTTES, « guppy » → GUPPI).
- Roulage : plus de recalcul en boucle ni d'annonce « On a quitté l'itinéraire » pour le même chemin.
- Après l'alerte de mauvais ILS, « NAV1 reçoit maintenant IGPE : c'est bon ».

## 3.5.2 — 25 novembre 2026
Le copilote demande avant d'appeler.

- Avec la radio confiée, le copilote demande l'accord du commandant avant chaque appel de sa propre initiative (clairance, repoussage, roulage, prêt au départ, rappel de la Tour, roulage après l'atterrissage, changement de fréquence et premier appel). « Oui / vas-y » appelle, « non / attends » reporte, sans réponse rien. Collationnements toujours automatiques. Case Configuration → ATC ; « appelle sans me demander » / « demande-moi avant » à la voix.
- Une phrase adressée au copilote sans le nommer (« tu vas trop vite, demande-moi avant ») n'est plus transmise au contrôle.

## 3.5.1 — 24 novembre 2026
Nouveau vol, altitudes de la carte, analyse du décollage et du toucher, plan de roulage sans décalage.

- **Nouveau vol** : bouton 🆕 sur la page ; aussi au lancement et quand l'avion est déplacé au sol (> 2 NM). Conversation de la page et bandeau effacés, vol remis à zéro (bilan enregistré, journal.txt intact). Une page restée ouverte pendant un redémarrage ne reste plus figée sur l'ancienne conversation.
- **Altitudes de la carte** : descente « via l'arrivée » par défaut ; altitude plus basse seulement annoncée clairement (contrainte annulée, caps), expliquée par l'instructeur ; plancher verrouillé d'après les contraintes publiées (journal `[radar]`).
- **Décollage** : vitesse et rythme de la rotation, assiette à l'envol et maximale, vitesse et vario à 400 ft, comparés à VR et V2 annoncées.
- **Fin de finale** : déconnexion du PA, assiette, vitesse, vario, réduction des gaz, arrondi ; cause d'un toucher ferme ou dur en une phrase, détail au débriefing.
- **Plan de roulage sans décalage** : dans X-Plane, avion replacé à chaque image (réinstaller le bandeau .lua) ; sur la page, position estimée et mise à jour trois fois par seconde.

## 3.5.0 — 24 novembre 2026
Corrections après le vol du 24/11 (3.4, KLAX → KLAX). Le copilote écoute le commandant.

Le commandant décide
- Consignes du commandant (« on garde 6000 jusqu'à WAKER ») retenues dix minutes ; « on fait ce que dit le contrôle » les annule.
- Si le contrôle les contredit (altitude, cap), le copilote demande « Je collationne, ou je négocie ? » et attend la réponse sans rien appeler ; « négocie » fait la demande au contrôle, puis la réponse obtenue est collationnée.
- Il répond toujours ; il dit quand il ne peut pas faire ce qu'on lui demande ; il fait préciser une demande radio ambiguë ; il ne répète plus le même refus.
- « Négatif » annule le collationnement prévu ; « tais-toi » / « vas-y » ; « préviens la cabine » fait répondre le chef de cabine.
- « Traduis », « rien compris », « c'est quoi » vont à l'instructeur.
- Autorisations de décollage et d'atterrissage toujours collationnées.

Check-lists
- « Préviens-moi quand il sera temps » : proposée au bon moment, pas lancée.
- « La suivante » : la prochaine liste de la phase en cours ; au sol après l'atterrissage, plus de message « On est en vol ».
- Une longue phrase sans verbe d'ordre ne lance plus de liste.
- Une liste reportée peut être annulée (« on l'annule »).

Contrôle et radio
- « Aligné piste » corrigé en « alignez-vous piste » ; le décollage est un message à part, à collationner.
- La Tour donne l'autorisation d'atterrissage dès le premier contact en finale (plus de « rappelez en finale »).
- Le Départ renvoie à l'Approche une demande de descente pour l'arrivée.
- Fréquence lue dans le texte du contrôleur (« contactez l'Approche 124.050 ») si elle n'est pas fournie à part.
- La sécurité de montée ne modifie plus un « descendez » ni une altitude après un écart.
- « Contactez … » vers la fréquence déjà affichée : plus de changement ni de nouvel appel.
- STAR en cours jusqu'au passage de son dernier point (GUPPI), même à côté de l'axe.
- Plus d'alerte « déplacement sans autorisation » pour un vol commencé aligné ou autorisé au décollage ; plus de transfert à la Tour demandé quand COM1 y est déjà.

Instructeur
- Alerte « NAV1 reçoit le mauvais ILS » plus tôt : piste prévue, jusqu'à 30 NM.
- Toucher et débriefing sur la piste prévue quand l'avion s'y pose.
- Les vecteurs radar remplacent les contraintes de la STAR ; montée et descente jugées d'après le vario.

Voix et reconnaissance
- Piper n'est plus choisi d'office ; s'il plante, voix Windows jusqu'à la fin de la session (plus de plantages en série).
- Mots reconnus : « lock » → LOC, « ice loop » / « black sheep » → glide slope, « acclérance » → la clairance, « gandingir don » → landing gear down.

## 3.4.0 — 23 novembre 2026
Corrections après le vol du 23/11 (3.3, KLAX → KLAX) et refonte du guidage au sol.

Guidage au sol
- Itinéraire figé à l'autorisation de roulage (celui annoncé par le Sol), recalculé seulement si l'avion s'en écarte de plus de 60 m ; idem vers le parking après l'atterrissage.
- Progression le long de l'itinéraire (elle ne recule jamais), point visé selon la vitesse, flèche adoucie, figée à l'arrêt, masquée pendant le repoussage.
- Consigne en clair (« Tu es sur E · Continue pendant 300 m, puis à gauche sur DD »), plan autour de l'avion sur la page (noms des taxiways, itinéraire, pistes), nez ou nord en haut.
- Dans X-Plane : consigne dans le bandeau, plan de roulage dessiné en bas à droite de l'écran (hors VR).
- Annonces du copilote : prochain virage, piste à traverser, point d'arrêt (option).

Contrôle
- En montée initiale, plus d'altitude inférieure à l'altitude de l'avion (« montez 4000 » à 5500 ft remplacé par l'altitude de la clairance).
- Chiffres dits en lettres convertis (« niveau initial un zéro mille » = 10000) ; l'altitude d'une instruction est lue même si elle n'est que dans le texte.
- Plus de « radar contact » répété ; la Tour ne joue plus le Départ en vol ; pas de « clairance déjà délivrée » inventée.
- Pas de caps radar tant que le dernier point de la STAR n'est pas passé.

Copilote
- Après « maintenez position », il attend ; il ne redemande pas un décollage déjà autorisé et répond sur les autorisations d'après celles reçues.
- Il corrige la station demandée (la Tour en montée → le Départ ; la Tour au parking → le Sol).
- Il ne demande le roulage qu'après le repoussage ; « tu ne demandes pas le roulage », « pas maintenant » suspendent ses appels.
- « Établi ILS » seulement LOC capté, sinon « en approche piste 06R, 9 nautiques ».
- Feux figés pendant la course au décollage et à l'atterrissage (plus de bascules) ; pas d'action ponctuelle sur les feux quand il les gère.

Check-lists
- « Négatif… on ne fait pas une check list de descente » ne désactive plus toutes les check-lists ; refus jusqu'à 25 mots.
- Descent jamais pendant le départ ; « la before checklist » = la prochaine liste Before … ; Autobrake : réglage annoncé accepté, plus de « attendu ___ ».

Instructeur
- Alertes sonores du 787 (BANK ANGLE, SINK RATE, PULL UP…), lexique des éléments de check-list (RECALL, NOTES, AUTOBRAKE…).
- Pilote automatique : altitude affichée au MCP et modes verticaux (ALT, FLCH, V/S, VNAV) ; « ALT vert = maintien, affiche l'altitude puis FLCH ».
- Plus de « toucher » pendant le décollage ; message de toucher complet.
- Débriefing : écarts causés par le contrôle non comptés, « radio confiée au copilote ».
- Finale mesurée par rapport à la piste prévue ; indicatif de la station reçue par NAV1, DME et relèvement dans les lignes [Finale] ; alerte si NAV1 reçoit l'ILS d'une autre piste.

Divers
- Rejeu (replay) d'X-Plane : ATC IA se met en pause.
- Reconnaissance : bank angle, recall, LNAV VNAV, boarding announcement, autobrake, copilote.

## 3.3.0 — 22 novembre 2026
Corrections après le vol du 22/11 soir (3.2, KLAX → KLAX).

Radio du copilote
- Au parking, plus d'appel à la Tour « au point d'arrêt » : « rappelez la Tour au point d'arrêt » est noté, et l'appel se fait une fois au point d'arrêt.
- La Tour ne peut plus aligner ni faire décoller un avion qui n'est pas au point d'arrêt (message remplacé) ; « contactez le Départ » n'est donné qu'une fois en l'air. Reçu au sol, il est fait passé 500 ft.
- Premier appel complet : « Départ, TN7, passant 1500 pieds pour 10000 pieds » ; « Tour, TN7, établi ILS piste 06R ».
- « Contactez la Tour » suivi de « correct » : la fréquence est bien changée (le « correct » annulait le changement). Une fréquence réglée par toi ne bloque plus un changement demandé par le contrôle.
- Quand tu parles toi-même au contrôleur, il ne collationne plus à ta place ; il refuse de collationner un ordre de remonter de plusieurs milliers de pieds en approche.
- Transpondeur affiché dès la clairance, même sans la tâche radio.
- Pas d'appel de clairance, de repoussage ou de roulage depuis la piste.

Interphone (deuxième alternat)
- Jamais vers le contrôle. Ordres et annonces au copilote (même sans « Copilote »), questions à l'instructeur.
- Le copilote répond « Check » aux annonces (AP, trois vertes…) et passe les questions de technique à l'instructeur.
- Sur l'alternat radio, une phrase de bord (« appelle le contrôle pour la montée ») est redirigée vers l'interphone.

Check-lists
- « Oui », « c'est parti » lancent la liste proposée ; « pas tout de suite », « on attend » la reportent (plus de liste lancée par un refus).
- « On attend », « plus tard » mettent une liste en attente ; une demande au copilote (« Copilote, donne-moi le code ») n'est plus prise pour une réponse.
- Before takeoff proposée pendant le roulage, jamais au parking ; en vol, une liste d'avant le décollage est comptée oubliée au lieu d'être lue.
- Une liste ne se lance plus plusieurs fois de suite (bouton cliqué plusieurs fois).
- DESCENT au début de la descente, APPROACH après elle.

Contrôle à l'arrivée
- Demande de descente pour une contrainte, ou STAR prévue : « descendez via l'arrivée » ; pas de caps radar avant la fin de la STAR.
- En approche, plus d'ordre de remonter de plusieurs milliers de pieds : nouvelle altitude cohérente ou demande de confirmation.
- Le Départ transfère à l'Approche (en arrivée, ou après 10 min de palier sans échange) ; un tour de 15 min est traité comme un retour.
- Plus de « contactez la Tour » répété, ni d'alerte « la Tour doit transférer au Départ » quand c'est déjà fait.
- Remise de gaz détectée : consignes du contrôleur, annonce du copilote, autorisations d'approche et d'atterrissage annulées.

Instructeur
- T'appelle TN7 (jamais par le code transpondeur) et propose des phrases radio en français.
- Connaît l'état de la radio (station, contact établi, dernier message) : il ne te renvoie plus vers un contrôleur que tu as déjà.
- Altitude de transition : 18 000 ft aux États-Unis et au Canada ; au-dessous, il te dit de garder le QNH.
- Contraintes : la SID seulement pendant la montée initiale, puis la STAR et l'approche.
- Sous le plan avec le glide armé : tenir le palier jusqu'à la capture.
- LOC capté mais l'avion s'écarte de l'axe : alerte « NAV1 suit sans doute le localizer de la piste opposée (même fréquence) ».
- Lignes [Finale] dans le journal toutes les 5 s en approche (écarts, modes LOC/G-S, NAV1, aiguille).
- « Stop » ne le met plus en pause au milieu d'une phrase pour le copilote.

Reconnaissance vocale
- autothrottle, squawk, completed, checked, takeoff speeds, seat belts, departure briefing, transpondeur TA/RA, Tango, gear down.
- Noms de points des procédures (Walker, Wacker → WAKER ; Gupi → GUPPI) ; « sixers », « six R droite » → 06R.

## 3.2.0 — 22 novembre 2026
Corrections après les vols du 21-22/11 (3.0) et du 22/11 matin (3.1).

Position réelle de l'avion
- L'étape radio suit la position de l'avion : le Départ seulement en vol, la Tour pour le décollage seulement au point d'arrêt. Une autorisation de décollage reçue au parking ne fait plus passer au Départ.
- Le copilote refuse un appel qui ne correspond pas (« Pas encore : on n'est pas au point d'arrêt »).
- Le contrôleur connaît la position réelle (« au parking », « au point d'arrêt », « en vol »…) : pas d'alignement ni de décollage hors du point d'arrêt, pas de « radar contact » au sol ; le Départ et l'Approche ne gèrent pas le sol.
- Autorisation d'approche vers 25 NM au plus, d'atterrissage par la Tour à moins de 10 NM ; le copilote n'appelle la Tour qu'après l'autorisation d'approche (ou à 8 NM).
- Un toucher de queue ou un rebond au décollage n'est plus pris pour un atterrissage (décollage confirmé après 20 s ou 300 ft, atterrissage après 3 s au sol).

Copilote
- « On attend », « tu ne demandes rien » : il suspend ses appels (il répond toujours au contrôle) ; « vas-y » : il reprend. Fonctionne sur les deux alternats.
- Quand tu changes toi-même de fréquence (l'ATIS par exemple), il attend une minute et demie avant de reprendre la radio.
- Transpondeur affiché dès la clairance.
- « Écoute l'ATIS », « donne-moi le QNH » : il répond avec la lettre, le QNH, le vent et la piste.
- Les phares d'atterrissage ne clignotent plus autour de 10 000 ft (allumés sous 9 800, éteints au-dessus de 10 300) ; les feux ne basculent plus à chaque piste traversée au roulage.
- Quand il gère les feux, le flow des check-lists ne les touche plus (plus de « n'a pas pris »).

Volets du 787
- 10 positions reconnues : UP, 1, 5, 10, 15, 17, 18, 20, 25, 30 (volets 5 n'est plus lu « 1 » ni « 22 »). Copilote, instructeur et check-lists.

Check-lists
- Sans réponse en 30 s, le copilote relit l'élément avec la réponse attendue (« PFD ? Réponse : V2, LNAV VNAV, altitude. »), puis attend sans mettre la liste en attente.
- Une réponse reprend d'elle-même une liste en attente ; les réponses longues (jusqu'à 14 mots) sont acceptées.
- L'instructeur connaît la réponse attendue de l'élément en cours et ne propose une liste qu'à son moment.
- Rappels au bon moment : plus de Landing après le décollage ni de Descent en montée ; un seul rappel à la fois.
- « Copilote, pas de check-lists pour ce vol » (ou décocher dans Configuration) : plus de rappels ni de points en moins.

Contrôle et instructeur
- Le Départ autorise la montée vers le niveau du plan de vol dès le contact radar.
- L'instructeur ne minimise plus une alarme (tail strike) : cause probable et conduite à tenir. Il connaît l'état des feux et l'ATIS (QNH), et reconnaît les noms de points mal transcrits (« Wacker » = WAKER).
- /debrief réaffiche le débriefing du vol au lieu d'en refaire un (avec une autre note).
- La version d'ATC IA est écrite dans journal.txt.

## 3.1.0 — 22 novembre 2026
Corrections après le vol KLAX-KLAX du 21/11.

Approche
- Le contrôleur d'Approche guide de lui-même : cap d'interception, altitude, « autorisé approche ILS », puis transfert à la Tour (pas avant l'autorisation d'approche, ou 7 NM au plus tard).
- Après « descendez via l'arrivée », il ne donne plus d'altitude sous la prochaine contrainte de la STAR et accepte une montée pour la respecter. Pour un vol qui revient à son aéroport de départ, il préfère le guidage radar.
- Les contraintes des approches (ILS, RNAV : IF, IAF, FAF…) sont lues en plus des SID et des STAR.
- Chaque point contraint est contrôlé au passage (« WAKER : 6000 ft demandé, passé à 7200 ft ») ; le résultat va au débriefing. La prochaine contrainte s'affiche dans le bandeau X-Plane.

Vol aller-retour
- La phase d'arrivée ne commence plus juste après le décollage : il faut s'être éloigné puis revenir, voler depuis 12 min et redescendre, ou avoir une autorisation d'arrivée. Fini le « 12 NM en finale » en pleine montée.
- L'instructeur ne parle plus de finale, d'APP ni de volets d'atterrissage pendant la montée.

Check-lists
- Les réponses sont acceptées sur les deux alternats (radio et instructeur) ; « reprends la checklist » aussi.
- L'instructeur n'invente plus sa propre check-list : il renvoie à celles du copilote. Une question (« comment ça marche ? ») va bien à l'instructeur.
- Une liste en attente ne bloque plus les rappels des suivantes.

Copilote
- « Volets cinq » : il vise la position (2 crans sur le 787), plus un seul cran.
- Une demande particulière (« demande la montée à 6000 pour WAKER », « demande l'autorisation d'atterrir ») est transmise telle quelle, à la bonne station (la Tour pour l'atterrissage).
- Il corrige au lieu de répéter une erreur (altitude de la clairance, fréquence de la Tour ou de l'Approche).
- Plus de rappel de la Tour juste après « alignez-vous » ; le roulage vers le parking est reconnu (plus d'appel en double ni d'abandon).
- Le phare de roulage reste allumé pendant un arrêt court : plus de clignotement.

Instructeur
- Le frein de parking n'est plus annoncé serré quand l'avion roule.
- Une autorisation n'est plus effacée par erreur (le roulage donné avec le repoussage reste acquis).
- Il ne parle plus du code transpondeur avant la clairance.

Divers
- « …, copilote ? » en fin de phrase est reconnu.
- ATC IA écrit son propre journal, en UTF-8 : ATC-IA-donnees\journal.txt (session précédente dans journal-precedent.txt). Plus besoin de Tee-Object.

## 3.0.0 — 21 novembre 2026
Check-lists du 787
- Le copilote lit les dix check-lists normales du Magknight, en anglais, en « challenge-response » : tu réponds à la voix.
- Il fait d'abord son « flow » (anticollision, transpondeur, phares, strobes…), coche seul ce que X-Plane confirme déjà (comme l'ECL), et signale une fois un écart (« Flaps : je lis 5, attendu TAKEOFF ») sans jamais bloquer le vol.
- Une liste oubliée est proposée une fois au bon moment ; elle compte au débriefing (un point de moins par oubli).
- Carte « Check-lists » sur la page (état de chaque liste, élément en cours, boutons Coché / Reprendre / Arrêter) ; listes modifiables dans checklists.yaml.

Bandeau ATC dans X-Plane
- Script FlyWithLua installé en un clic : les 3 derniers messages du contrôleur, la fréquence suivante et la phrase à transmettre, sur l'écran ou dans le casque VR.

Tes données à part
- Configuration, voix, reconnaissance vocale, cache, historique et check-lists dans ATC-IA-donnees, à côté du programme, déplacés automatiquement au premier lancement. Une mise à jour remplace tout le dossier du programme sans rien perdre.

Voix
- Les nombres restent en chiffres à l'écran et sont lus à la façon radio (« un deux un décimal six cinq », « niveau un deux zéro », « Tango November sept »).
- Court silence au début de chaque message : la première syllabe n'est plus coupée.
- Bouton Supprimer pour les voix Piper installées.

## 2.9.0 — 21 novembre 2026
Copilote
- Voix toujours différente de celle du contrôleur (et de l'instructeur).
- Tâche radio autonome : il suit les instructions du contrôle, change lui-même de fréquence (« Je passe sur le Sol, 121.650 ») et t'informe de ce qu'il fait ou ne fait pas. Il demande le repoussage peu après la clairance, puis le roulage une fois le repoussage terminé, la Tour au point d'arrêt et le Sol après l'atterrissage. Il affiche le transpondeur donné dans la clairance.
- Il connaît les autorisations déjà reçues (transpondeur, altitude, piste) : plus de doute sur le code assigné.
- Repoussage : choisis ton système dans Configuration → Copilote (BetterPushback, repoussage intégré d'X-Plane ou autre commande). Quand le Sol approuve, il le lance ; « Copilote, stop repoussage » l'arrête. Boutons Tester / Arrêter.
- Commandes propres à l'avion : si un test affiche ✗ (Magknight), tu peux donner la bonne commande ou le bon dataref, une ligne par action.

Arrivée
- Les contraintes publiées des SID/STAR (altitude, vitesse par point) sont lues dans les données X-Plane et données au contrôleur et à l'instructeur (« WAKER : 6000 ft, 210 kt max »).
- Le contrôleur peut dire « descendez via l'arrivée » et « autorisé approche ILS » : plus d'alerte d'altitude à tort pendant la descente sur la STAR ou l'ILS.
- L'instructeur te prévient brièvement avant un point contraint si tu es trop haut ou trop vite.

Divers
- Reconnaissance vocale : « Montclair en Cfr » → « demande clairance IFR ».
- L'indicatif prononcé (Configuration → Vol) est celui de tout le monde à la radio, phrases rapides comprises ; il est rappelé au démarrage dans la console.

## 2.8.1 — 20 novembre 2026
Ordre des communications radio (comme dans un vrai vol IFR)
- Clairance au Prévol, puis repoussage et roulage au Sol, puis Tour au point d'arrêt, Départ, Approche, Tour, Sol. Le contrôleur le fait respecter : une demande de repoussage, de roulage ou de départ sans clairance est renvoyée vers le Prévol (avec sa fréquence).
- L'instructeur le rappelle en une phrase si tu oublies : clairance d'abord, appel de la Tour au point d'arrêt, Sol une fois la piste dégagée. À « que dois-je faire ? », il répond d'abord par la prochaine communication.

Copilote, tâche radio
- Il appelle lui-même, dans l'ordre : il règle la fréquence du Prévol et demande la clairance (avec la lettre ATIS), collationne, affiche le transpondeur, puis attend ton ordre pour le repoussage et le roulage (« Copilote, demande le repoussage », « … le roulage », « suivant »). Il appelle la Tour arrêté au point d'arrêt, et le Sol une fois la piste dégagée.
- Il ne répond qu'au dernier message du contrôleur (plus de vieux messages envoyés en rafale) et ne relance jamais le même appel plus de deux fois.
- Collationnement complet : il ajoute les éléments oubliés (altimètre, transpondeur...).

Corrections
- Indicatif : le contrôleur n'utilise plus que celui de ta configuration.
- Tests du copilote faits un par un (les résultats ne se faussent plus quand on clique vite).
- NAV1 illisible : l'instructeur ne te conseille plus à partir d'une valeur impossible.
- Appuyer sur l'alternat coupe la voix en cours (le micro ne capte plus l'instructeur ou le copilote).
- Échec du téléchargement de Piper : la vraie cause et la marche à suivre pour l'installer à la main.

## 2.8.0 — 20 novembre 2026
Instructeur
- Bref : une ou deux phrases, seulement ce qui est demandé. Remarques de phraséologie réduites à l'erreur + la bonne formulation. Messages automatiques raccourcis (portes, toucher, fautes). Débriefing affiché en entier mais lu à voix haute en une phrase (la note).
- Essai radio (« tu me copies ? », « top top top ») : « 5 sur 5 », sans analyse.
- Pause : « Instructeur, tais-toi / pause » et « reprends », ou bouton ⏸ Pause dans l'onglet Radio. En pause, il garde ses remarques pour le débriefing (sauf approche non stabilisée). Bouton 🔊 Voix / ✍ Écrit.
- Connaît les vitesses maximales des volets du 787-9 (modifiables dans Configuration → Instructeur) et juge avec la vitesse indiquée, plus la vitesse sol.
- Parle de la piste autorisée ou en service, plus de l'ILS d'une autre piste.

Copilote
- Délégation : « Copilote, occupe-toi des feux / des volets / de la radio » ; « je reprends les … ». Il gère seul :
  - feux selon la phase (anticollision, roulage, atterrissage, strobes), avec un deuxième moyen si l'avion refuse la commande standard ;
  - volets selon la vitesse et la distance (rentrée en montée, sortie en approche) ; si l'avion refuse ses commandes (cas du Magknight), il t'annonce « Vitesse vérifiée : volets 5 » au bon moment ;
  - radio : collationnements, changement de fréquence et premier contact avec la station suivante.
- « Copilote, demande le roulage » : il transmet le message à ta place.
- Demande floue (« éteins les feux » en vol) : il demande lesquels au lieu de tout éteindre.
- Les tests de réglages remettent la valeur d'origine (COM1, NAV1, transpondeur, pilote automatique).

Accusations à tort corrigées
- Les autorisations dites par le contrôleur (« alignez-vous », « autorisé décollage »…) sont enregistrées même si l'IA oublie de les noter : plus de fausse incursion ni de faux décollage sans autorisation.
- Enregistrer la configuration en plein vol garde le vol (autorisations, incidents, note radio, lettre ATIS, tâches du copilote). Et l'ancienne connexion à X-Plane s'arrête vraiment (elle se réabonnait en arrière-plan depuis la première version).
- L'Approche transfère à la Tour en finale ; rappel en courte finale sans autorisation d'atterrissage.
- « Sous l'altitude autorisée » seulement après l'avoir atteinte (plus d'alerte en montée après le décollage).
- Note radio : une correction ne compte que si elle répond à un de tes collationnements.

Divers
- Flèche de guidage : orange quand un virage approche (moins de 150 m), rouge au moment de tourner, avec « Dans 120 m : à gauche sur E » ; elle guide aussi vers la sortie de piste dès la fin du freinage.
- Trafic : plus d'autre avion autorisé sur ta piste pendant que tu l'utilises ; le pilote qui répond n'a jamais la voix du contrôleur, et chaque avion garde la même voix.
- Micro : charabia rejeté (« t'es toi t'es toi », caractères chinois) ; deuxième essai si DeepSeek ne répond pas ; indicatif compact (TN7 : « TNT7 », « TN sept », « N sept », « Tango November sept ») ; « Kerensky FR » → clairance IFR, « Priveol » → Prévol, « Klaas » / « Plax » → KLAX, « à prouver » → approuvé.
- Voix : le lecteur attend la vraie durée du son et se relance s'il se bloque.
- Console Windows en UTF-8 (accents lisibles).

## 2.7.0 — 19 novembre 2026
- Copilote à la voix : « Copilote, rentre le train », « volets un cran », « COM1 sur 121.65 », « altitude 5000 », « allume les phares »… Il agit sur l'avion avec une liste fermée d'actions (train, volets, aérofreins, feux, frein de parking, COM1, NAV1 et course, transpondeur, altitude/cap/vitesse du pilote automatique), refuse ce qui est dangereux (train rentré au sol, frein de parking en roulant) et vérifie 2 secondes après que l'avion a bien réagi.
- Configuration → Copilote et équipage : bouton « Tester » pour chaque action, pour savoir lesquelles le Magknight accepte (✓) ou non (✗).
- Chef de cabine : annonces aux moments clés (portes fermées, cabine parée pour le décollage et l'atterrissage, portes désarmées), avec sa propre voix.
- Trafic fictif : d'autres avions parlent sur la fréquence ; le contrôleur peut te faire attendre (« trafic au décollage »).
- Voix différentes pour le copilote, le chef de cabine et les autres pilotes.
- Fichiers prêts pour GitHub : .gitignore (config.yaml exclu), config.example.yaml, README.md.

## 2.6.0 — 19 novembre 2026
- Roulage réel : le programme lit le réseau de taxiways d'X-Plane (apt.dat) et le Sol donne l'itinéraire (« roulez point d'arrêt piste 25R via B, C »), avec « maintenez avant piste … » pour les pistes à traverser. Après l'atterrissage : itinéraire vers ta place de départ (ou une porte).
- Flèche de guidage au sol dans l'onglet Radio : direction à prendre par rapport au nez de l'avion, distance restante, taxiway en cours, pistes à traverser. Activable dans Configuration → ATC.
- La Tour sait à quel point d'arrêt tu es : elle ne t'aligne plus sur une autre piste (elle te donne ta piste si le vent le permet, sinon te fait rouler vers la bonne).
- Vols vers le même aéroport (KLAX → KLAX) : la phase « départ » est enfin reconnue, la Tour te transfère au Départ après le décollage (avant, le programme te croyait déjà en approche).
- SID et STAR lues dans les fichiers CIFP d'X-Plane : la clairance propose la SID qui correspond à ta route et à ta piste ; l'Approche peut annoncer la STAR.
- ATIS avec lettre d'information (si l'ATIS du programme est activé) : l'ATC vérifie que tu l'annonces au premier contact.

## 2.5.0 — 19 novembre 2026
- Alternat de l'instructeur (interphone) : une touche du clavier, un bouton du joystick et un bouton « 🎓 Instructeur » sur la page. Tout ce que tu dis avec lui va à l'instructeur, jamais à la tour. Halo violet pendant que tu lui parles (vert pour la radio).
- « Instructeur, … » reconnu même mal transcrit (« un structure… », « L'instructeur », « Instructor ») ; « Copilote, … » va aussi à l'instructeur (en attendant le vrai copilote).
- Indicatif reconnu à la prononciation, même coupé ou collé : « Taitisset », « Tei Tisset », « Taitisy sept », « take tizette », « Daisy 7 », « Day 17 » → Tahiti 7.
- Pistes : « piste vingt-cinq air », « pis vingt cinq air », « 25 R » → piste 25R ; « zéro sept gauche » → 07L.
- Micro : plus de coupures du son quand X-Plane charge le PC (« buffer overrun ») ; voix trop faible remontée automatiquement ; « rien compris » indique si le micro ne capte presque rien.
- Bouton 🔁 à côté d'Émettre : réentendre le dernier message du contrôleur.
- Note radio du vol (collationnements justes du premier coup, corrections, messages incompris, remarques) dans l'onglet Instructeur et au débriefing ; historique « Mes derniers vols » (fichier vols.json).
- Souffleur progressif : tout de suite, après 10 secondes sans réponse, ou seulement après une erreur.
- Coût estimé de l'IA affiché en haut de la page (💲).
- Instructeur : plus de remarque quand ton message est correct.
- Phrases rapides : altitude arrondie (« passant 10 000 pieds » au lieu de « 10001 »).

## 2.4.0 — 19 novembre 2026
- Couleurs des messages ATC : 🟠 À COLLATIONNER, 🔵 INFO, 🔴 CORRECTION, 🟢 ✓ CORRECT. Les éléments à répéter (piste, altitude, transpondeur, fréquence, QNH) sont en gras.
- Souffleur de l'instructeur : après chaque message ATC, une carte « À répondre » donne la phrase exacte à transmettre, puis le prochain appel. Un clic la met dans la zone de saisie. Option « Souffleur » dans Configuration → Instructeur.
- Micro : halo vert autour d'Émettre et du bouton du micro pendant l'écoute, plus fort quand ta voix est forte (si rien ne bouge, le micro ne capte pas).
- Micro : correction automatique des mots mal compris (indicatif « Taichi sept » → Tahiti 7, « Clax » → KLAX, « IEF » / « Y faire » → IFR, « Prévole » → Prévol, « Clérence » → clairance, « transponder » → transpondeur). Le journal affiche « entendu … » quand une correction a été faite.
- Micro : tes propres corrections (« entendu = correct ») dans Configuration → Micro.
- Micro : option « Vérifier avant d'émettre » : ce qui a été compris s'affiche dans la zone de saisie, tu corriges si besoin puis Émettre.
- L'ATC sait qu'un message vient du micro : il devine le sens malgré les déformations (« 363361 » pour 3361) au lieu de faire répéter.
- Instructeur plus juste : il ne reproche plus la prononciation (c'était la reconnaissance vocale), ne réclame plus « Los Angeles » à chaque message, et distingue premier contact, collationnement et appel suivant.
- États-Unis : l'ATC dit « altimètre deux neuf décimale neuf cinq » (pouces de mercure) au lieu de « QNH ».

## 2.3.0 — 18 novembre 2026
- Reconnaissance vocale DeepSeek (en ligne) : utilise ta clé DeepSeek existante, rien à installer, rapide, ne charge pas le PC (≈ 0,1 $ par heure de parole). C'est le nouveau moteur par défaut du micro ; le Whisper local reste disponible (option « Whisper local »), utile sur un PC récent sans Internet.
- Messages clairs si la clé manque ou si le solde DeepSeek est épuisé.

## 2.2.2 — 18 novembre 2026
- Micro : diagnostic détaillé quand la transcription échoue (durée de l'enregistrement, temps écoulé, erreur complète, état et derniers messages du serveur Whisper) ; temps de transcription affiché quand ça marche ; délai d'attente porté à 3 minutes.

## 2.2.1 — 18 novembre 2026
- Installation de Whisper : erreur 404 corrigée. Depuis la v1.9.5, whisper.cpp ne publie plus de binaire Windows dans ses versions ; le programme télécharge la v1.9.2 (avec la v1.8.7 et la v1.8.4 en secours), et indique la solution manuelle en cas d'échec.

## 2.2.0 — 18 novembre 2026
- Micro : parle à l'ATC au lieu d'écrire. Reconnaissance vocale Whisper sur ton PC, sans Internet, installée depuis la page (sources officielles, https). Le vocabulaire du vol (indicatif, pistes, balises, termes radio) est transmis à Whisper pour mieux reconnaître.
- Alternat au choix : bouton du joystick (détection automatique), touche du clavier (fonctionne même dans X-Plane), ou bouton « Maintenir pour parler » sur la page.
- « Instructeur, … » à l'oral (ou au clavier) pour poser une question à l'instructeur.
- L'instructeur parle tout : corrections de phraséologie, réponses, portes, toucher, débriefing (option « L'instructeur parle »).
- DeepSeek : mode « réflexion » coupé (c'était la cause des réponses coupées) ; réponses plus rapides et moins chères.
- Indicateur « 🎙 j'écoute… / ✍ transcription… » en haut de la page.

## 2.1.0 — 17 novembre 2026
- Gestion des incidents : roulage sans autorisation, incursion de piste, décollage ou atterrissage sans autorisation, dépassement d'altitude sont mémorisés et transmis à TOUS les contrôleurs (la Tour sait ce que le Sol a vu).
- Le contrôleur doit traiter l'incident avant toute autre demande : maintien de position, instructions pour dégager ou revenir au point d'arrêt, refus du décollage tant que la situation n'est pas régularisée, puis suite donnée (compte rendu en France, « possible pilot deviation » aux États-Unis).
- Une incursion de piste annule les autorisations d'alignement et de décollage en cours.
- L'instructeur explique chaque faute au moment où elle se produit, et le débriefing reprend les incidents du vol.
- Page Radio : cadre rouge « Incident en cours » tant qu'il n'est pas réglé.

## 2.0.2 — 17 novembre 2026
- Réponses de l'IA coupées (code brut `{ "say": …` affiché et clairance perdue) : mode JSON demandé à DeepSeek, plus de place pour répondre, nouvelle demande automatique si la réponse est incomplète, et jamais de code brut affiché ni prononcé.
- Double envoi d'un message : l'indicateur « l'IA répond » s'allume dès la réception, et un message identique reçu deux fois en moins de 5 secondes est ignoré.

## 2.0.1 — 17 novembre 2026
- ILS enfin trouvés : X-Plane aligne à droite les codes de ligne de earth_nav.dat (« ␣4 » au lieu de « 4 »), ce qui faisait ignorer tous les ILS. Même tolérance ajoutée pour apt.dat.

## 2.0.0 — 17 novembre 2026
- Voix Piper (gratuites, naturelles, sur ton PC) : installation guidée et sécurisée depuis la page.
- Voix Windows OneCore (Paul, Julie…) ; une voix par rôle (ATC français, ATC anglais, instructeur) avec bouton « Tester ».
- Une voix différente par position ATC (Prévol, Sol, Tour…) ; effet radio sur l'ATC, voix claire pour l'instructeur.
- La voix ne bloque plus le programme ; les phrases ne se chevauchent plus.
- ATIS : celui de X-Plane par défaut (option pour l'ATIS de l'IA) ; ATC et instructeur muets quand COM1 est sur l'ATIS.
- Les alertes radar vont au bon contrôleur (jamais à l'ATIS).
- Import des plans de vol `.fms` de X-Plane.
- Option « imposer ma piste prévue » même avec du vent arrière.
- Port de la page : passage automatique au suivant s'il est occupé (Docker) ; adresse 127.0.0.1.
- Page : défilement automatique du journal, pas de double envoi, indicateur « l'IA répond », phrases rapides selon la phase.
- Fréquences en double corrigées quand départ = destination.
- ILS : diagnostic dans la console ; correction du cap des localizers (format X-Plane 11.50).
- Sécurité : bibliothèque ZIP mise à jour (failles connues corrigées), refus des liens symboliques et des chemins piégés.

## 1.3.0 — 17 novembre 2026
- Deuxième écran : page web Radio / Instructeur / Configuration, accessible depuis une tablette.
- Sécurité de la page : code d'accès, protection CSRF et DNS rebinding, clé API jamais renvoyée, https obligatoire pour l'IA.

## 1.2.0 — 16 novembre 2026
- Instructeur : correction de la phraséologie, questions en vol, portes de stabilisation 1000/500 ft, toucher, débriefing.

## 1.1.0 — 16 novembre 2026
- Prise en charge de DeepSeek et des API au format OpenAI.

## 1.0.0 — 14 novembre 2026
- Première version : liaison X-Plane, contrôleur IA, surveillance des écarts, voix Windows.
