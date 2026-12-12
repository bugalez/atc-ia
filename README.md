# ATC IA

**Un contrôleur aérien, un copilote et un instructeur à intelligence artificielle pour X-Plane, en français.**

Tu parles au micro comme un vrai pilote : le Prévol te donne ta clairance, le Sol te fait rouler, la Tour t'autorise au décollage, le Départ et l'Approche te guident jusqu'à la piste. Ton copilote, Marcel, peut tenir la radio, s'occuper des feux et lire les check-lists avec toi. Hina et Moana, les PNC, gèrent la cabine. L'instructeur corrige ta phraséologie et te débriefe après l'atterrissage.

> **Projet en développement actif.** Testé surtout avec X-Plane 11, le Boeing 787-9 Magknight et Ubuntu (X-Plane lancé avec Proton). Les retours de vol et les contributions sont les bienvenus.

---

## Ce que fait ATC IA

- **Contrôle aérien complet** en phraséologie française (ou anglaise OACI) : Prévol, Sol, Tour, Départ, Approche, Contrôle et ATIS. La position qui te répond dépend de la fréquence réglée sur COM1.
- **Données réelles** : pistes, fréquences, taxiways, SID et STAR lus dans les fichiers de ton X-Plane ; METAR réel ; plan de vol SimBrief ou fichier `.fms`.
- **Surveillance par règles, sans IA** : roulage sans autorisation, incursion de piste, écart d'altitude, mauvais code transpondeur, transferts de fréquence. Chaque faute est signalée par le contrôle et expliquée par l'instructeur.
- **Copilote** : radio (collationnements, changements de fréquence, premiers appels), feux, train, volets, transpondeur, consignes du pilote automatique, check-lists du 787 lues à deux.
- **Guidage au roulage** : itinéraire calculé sur le réseau de taxiways, annonces « prochaine à droite sur T », plan de roulage dans le cockpit.
- **Instructeur** : questions en vol avec les vraies données de l'avion, portes de stabilisation à 1000 et 500 ft, analyse du décollage et du toucher, débriefing noté.
- **Trafic fictif** à la radio, pour que la fréquence vive.
- **Voix** : voix VoiceStudio (clonées, générées sur ton PC), Piper ou voix Windows ; une voix par position, effet radio réaliste, voix d'interphone pour la cabine.
- **Micro** : alternat au clavier ou au joystick, reconnaissance vocale DeepSeek (en ligne) ou Whisper (sur ton PC).
- **Deuxième écran** : une page web (PC, tablette ou téléphone) avec la radio, le roulage, l'instructeur et toute la configuration.
- **Léger** : programme en Rust, environ 6 Mo de mémoire.

## Ce qu'il te faut

- **X-Plane 11** (X-Plane 12 devrait fonctionner, moins testé).
- **FlyWithLua NG** dans X-Plane : sous Linux, c'est par lui que passe la liaison (ATC IA installe son script tout seul).
- **Une clé d'API** pour l'IA : DeepSeek (conseillé, quelques centimes par vol), Claude, toute API au format OpenAI, ou **Ollama** en local, gratuit. Un mode `mock` permet de tester sans IA.
- **Rust** pour compiler (installé par le script d'installation sous Ubuntu).
- Facultatif : **VoiceStudio** pour des voix naturelles, un micro et un joystick avec un bouton libre pour l'alternat.

## Installation

### Ubuntu (Linux)

```
git clone https://github.com/bugalez/atc-ia.git
cd atc-ia
bash installer_ubuntu.sh
./lancer_ubuntu.sh
```

### Windows

```
git clone https://github.com/bugalez/atc-ia.git
cd atc-ia
cargo build --release
copy config.example.yaml config.yaml
.\target\release\atc-ia.exe
```

### Premier lancement

1. La page de contrôle s'ouvre dans ton navigateur ; le code d'accès est affiché dans la console.
2. Onglet **Configuration** : dossier X-Plane, ton vol (ou import SimBrief / `.fms`), ta clé d'IA, le micro.
3. **Enregistrer et appliquer**, puis lance X-Plane et charge ton vol.
4. Règle l'ATIS, puis appelle le Prévol pour ta clairance.

Le mode d'emploi complet est dans **[LISEZMOI.md](LISEZMOI.md)**, et la liste des changements dans **[HISTORIQUE.md](HISTORIQUE.md)**.

## Confidentialité

- Ta clé d'API et ton code d'accès sont dans `config.yaml`, **exclu du dépôt** par `.gitignore`. Ne le partage jamais.
- Tes données (configuration, voix, journal des vols) vivent dans un dossier à part, `ATC-IA-donnees`, hors du programme.
- La page de contrôle est protégée par un code d'accès ; la clé d'API n'est jamais renvoyée à la page et n'est envoyée qu'en https.

---

## Contribuer

Toute aide est la bienvenue : pilotes pour tester, développeurs Rust, connaisseurs de la phraséologie ou du 787.

### Signaler un problème

Ouvre une **Issue** avec :
- la version d'ATC IA (affichée au démarrage) ;
- l'avion, l'aéroport, le système (Windows, Linux, Proton…) ;
- le passage utile de ton **`journal.txt`** (dans `ATC-IA-donnees`), avec l'heure et la ligne exacte. **Jamais ton `config.yaml`.**

### Proposer une modification

1. Fais un *fork*, crée une branche, modifie.
2. Vérifie que tout compile et que les tests passent : `cargo test --release`.
3. Ouvre une *Pull Request* en expliquant le problème corrigé (idéalement avec l'extrait du journal qui le montre).

### Règles du projet

- **On corrige les comportements avant d'ajouter des fonctions.**
- **Cartes strictes** : les altitudes publiées sont exactes, pas d'approximation.
- Commentaires, messages et documentation **en français**.
- Rien de personnel dans le code : pas de chemin, d'identifiant de profil ou de clé écrits en dur.
- Chaque version ajoute une entrée datée dans `HISTORIQUE.md` et met à jour `LISEZMOI.md` si le comportement change.
- On ne touche qu'à ce que la tâche demande.

### Où est quoi

| Fichier | Rôle |
|---|---|
| `src/main.rs` | boucle principale, copilote, radio |
| `src/brain.rs` | prompt du contrôleur, appels à l'IA |
| `src/tracker.rs` | phases de vol, autorisations, écarts (règles strictes, sans IA) |
| `src/copilot.rs` | copilote : compréhension des ordres, feux, actions |
| `src/checklist.rs` | check-lists |
| `src/coach.rs` | instructeur, débriefing |
| `src/crew.rs` | PNC, trafic fictif |
| `src/airport.rs`, `src/fms.rs` | aéroports, pistes, procédures, plans de vol |
| `src/xplane.rs`, `xplane/*.lua` | liaison avec X-Plane (UDP ou FlyWithLua) |
| `src/voice.rs`, `src/voicestudio.rs`, `src/piper.rs`, `src/audio.rs` | voix et effet radio |
| `src/mic.rs`, `src/correct.rs`, `src/whisper.rs` | micro, alternat, correction de la reconnaissance |
| `src/web.rs`, `ui/index.html` | page de contrôle |
| `data/checklists_b789.yaml` | check-lists du 787-9 |

## Licence

[MIT](LICENSE) : tu peux utiliser, modifier et repartager le code, en gardant la mention de licence.
