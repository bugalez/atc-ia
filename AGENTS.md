# AGENTS.md : consignes pour l'agent IA qui code ATC IA

Ce fichier s'adresse à toute IA qui modifie ce projet. **Lis-le en entier avant de toucher au code.**
Il fixe les règles d'organisation, puis le chantier en cours : brancher les voix VoiceStudio.

---

## 1. Règles d'organisation (non négociables)

1. **Tout reste dans le dossier du projet** `~/Jeux/atc-ia/`.
   - Ne crée **aucun fichier** dans le dossier personnel (`~`), dans `~/Téléchargements` ni ailleurs.
   - Seule exception : les voix de l'utilisateur dans `~/Musique/Voix IA/`, en **lecture seule** (voir §3).
2. **Emplacement de chaque type de fichier :**

   | Type | Emplacement |
   |---|---|
   | Code Rust | `src/` (un module = un fichier, ex. `src/voicestudio.rs`) |
   | Scripts utilitaires (bash, python) | `outils/` |
   | Données (YAML, tables) | `data/` |
   | Documentation | à la racine, en Markdown : `README.md`, `LISEZMOI.md`, `HISTORIQUE.md`, ce fichier |
   | Tests | `tests/` |
   | Fichiers temporaires, sons de test | `target/tmp/` (ignoré par git), jamais ailleurs |

3. **Ne crée pas de nouveau dossier à la racine** sans le demander à l'utilisateur.
4. **Pas de doublons.** Ne crée jamais de `voice2.rs`, `voice_new.rs`, `config_v2.yaml` ou `*_backup*`. Modifie le fichier existant ; la sauvegarde, c'est git.
5. **Avant chaque série de modifications :** `git status` doit être propre. Sinon, demande à l'utilisateur de valider ou de sauvegarder d'abord.
6. **Après chaque série de modifications :**
   - `cargo build --release` doit réussir sans nouvel avertissement ;
   - `cargo test` doit passer ;
   - ajoute **une entrée datée** en haut de `HISTORIQUE.md` : ce qui a changé, pourquoi, et quels fichiers.
7. **Ne modifie que ce que la tâche demande.** Les modules hors sujet (`taxi.rs`, `checklist.rs`, `fms.rs`, liaison Lua…) ne se touchent pas « au passage ».
8. **Langue :** commentaires, messages et documentation en **français**. Noms de variables et de fonctions : garder le style déjà présent dans le code.
9. **Secrets et chemins personnels :** jamais en dur dans le code. Tout passe par `config.yaml` (modèle : `config.example.yaml`).

---

## 2. Matériel et rôle de chaque PC

| PC | Matériel | Rôle |
|---|---|---|
| **PC principal** | Ryzen 7 9800X3D, RTX 5080 16 Go, 32 Go RAM, Ubuntu | X-Plane + **VoiceStudio** (génération des voix) |
| **Vieux PC** | i5-2500K, GTX 1060 6 Go, Ubuntu | **ATC IA** (à terme), Whisper |

Contraintes vérifiées :
- La **GTX 1060 (Pascal)** n'est **pas** supportée par le PyTorch de VoiceStudio (`torch 2.10.0+cu128`). Sa version Linux n'inclut pas non plus le moteur GGUF/Vulkan. **VoiceStudio tourne donc sur le PC principal**, et l'ATC l'appelle par le réseau.
- Sur le vieux PC, le pilote NVIDIA doit rester en branche **580** (la branche 590+ ne gère plus Pascal).
- Aujourd'hui, pendant le développement, **tout tourne sur le PC principal** (`localhost`).

---

## 3. Les voix

### Emplacement
- Échantillons sources : `~/Musique/Voix IA/*.wav` (lecture seule pour l'agent).
- Table nom → identifiant de profil : `~/Musique/Voix IA/voix_profils.json`, générée par `outils/creer_profils.py`.
- **Le code ne doit jamais coder en dur un identifiant de profil.** Il lit la table, ou appelle `GET /profiles` au démarrage.

### Profils existants (19)

| Profil | Rôle prévu | Langue |
|---|---|---|
| `ATC_FR_Sol` | Contrôle sol (France) | FR, et EN avec accent français |
| `ATC_FR_Tour_f` | Tour (France) | FR / EN |
| `ATC_FR_Approche` | Approche (France) | FR / EN |
| `ATC_FR_Controle` | Contrôle en route (France) | FR / EN |
| `ATC_US_Approche` | Contrôleur aux États-Unis (aéroports `K***`) | EN |
| `Copilote_FR_f` | Copilote de l'utilisateur | FR |
| `Pilote_FR_1`, `Pilote_FR_2`, `Pilote_FR_3` | Pilotes de compagnies françaises | FR |
| `Pilote_US_1`, `Pilote_US_2_f` | Pilotes américains | EN |
| `Pilote_UK_1`, `Pilote_UK_2_f` | Pilotes britanniques | EN |
| `Pilote_AUS`, `Pilote_AUS_f` | Pilotes australiens | EN |
| `Pilote_IND` | Pilote indien | EN |
| `Pilote_CHN` | Pilote chinois (accent peu marqué) | EN |
| `Pilote_JPN_f` | Pilote japonaise (accent peu marqué) | EN |
| `Pilote_RUS` | Pilote russe (accent peu marqué) | EN |

Conventions de nom : suffixe `_f` = voix féminine ; `_FR` = voix prévue pour le français.
L'utilisateur ajoutera des voix (accents africains, arabes, espagnols, allemands par clonage). **Le code doit accepter de nouveaux profils sans recompilation** : tout est dans la configuration.

---

## 4. API VoiceStudio (vérifiée sur la machine de l'utilisateur)

- Adresse par défaut : `http://localhost:3900`. Pas de clé d'API en local.
- `GET /health` → 200 si VoiceStudio est prêt.
- `GET /profiles` → liste des profils (`id`, `name`…).
- `POST /v1/audio/speech` (JSON) → renvoie l'audio.

Requête à utiliser :

```json
{
  "model": "omnivoice",
  "voice": "<identifiant du profil>",
  "input": "Air France un deux trois, autorisé décollage piste deux six gauche.",
  "language": "French",
  "response_format": "wav",
  "seed": 42
}
```

Réponse : un WAV PCM 16 bits, **mono, 24 kHz**.

Règles **obligatoires**, issues des tests :
1. **Toujours envoyer `language`** (`"French"` ou `"English"`). Sans elle, la détection automatique a produit des voix hachées.
2. **Toujours envoyer un `seed` fixe** (42 par défaut, réglable), pour qu'une même voix sonne toujours pareil.
3. **Garder les réglages de qualité par défaut** : ne pas envoyer `num_step` ni `guidance_scale`. Les tests n'ont montré aucun gain, et c'est le plus rapide (environ 0,1 s par phrase sur la 5080).
4. `input` : 4096 caractères maximum. Une transmission radio en fait bien moins.

Autres champs disponibles, à ne pas utiliser sans raison : `speed` (0.25–4.0), `instruct`, `denoise`, `preprocess_prompt`, `num_step`, `guidance_scale`, `stream_format`.

**Non vérifié :** comment rendre VoiceStudio accessible depuis l'autre PC (par défaut, il écoute sur `localhost`). À traiter seulement au moment du passage sur deux PC, avec l'utilisateur. N'invente pas de réglage réseau.

---

## 5. Chantier en cours : brancher VoiceStudio dans l'ATC

### Avant de coder
Lis d'abord : `src/voice.rs`, `src/speech.rs`, `src/piper.rs`, `src/audio.rs`, `src/config.rs`, `config.example.yaml`, `LISEZMOI.md`.
Comprends comment Piper est appelé aujourd'hui, et **reproduis la même interface** pour VoiceStudio.

### À faire
1. **`src/voicestudio.rs`** (nouveau module) : client HTTP vers l'API du §4.
   - Délai maximal de 10 s par phrase (réglable).
   - `GET /health` au démarrage. Afficher clairement « VoiceStudio OK » ou « VoiceStudio absent → Piper ».
2. **Choix du moteur avec secours :** VoiceStudio en priorité, puis **Piper automatiquement** en cas d'erreur, de délai dépassé ou d'absence. L'ATC ne doit **jamais devenir muet**. Pas de plantage si VoiceStudio est fermé.
3. **Choix de la voix** (règles dans la configuration, pas dans le code) :
   - **Contrôleurs** : une voix par position (sol, tour, approche, contrôle).
   - **Pilotes du trafic** : voix choisie selon le préfixe OACI de l'indicatif (voir l'exemple de configuration). Si la compagnie est inconnue, choisir dans la réserve de voix anglaises par **hachage stable de l'indicatif** : un même avion garde toujours la même voix.
   - **Copilote** : voix dédiée.
4. **Langue** : français si l'avion est d'une compagnie française **et** sur un aéroport français (`LF**`) ; anglais sinon. La position de contrôle répond dans la langue de l'avion.
5. **Texte prononçable** : avant l'envoi, convertir les chiffres en mots, chiffre par chiffre (`128.1` → « un deux huit décimal un » / « one two eight decimal one » ; `FL120` → « niveau de vol un deux zéro » / « flight level one two zero »). Vérifier si `speech.rs` le fait déjà avant d'écrire un nouveau code.
6. **Effet radio**, appliqué au son reçu, réglable et désactivable dans la configuration. Paramètres validés par l'utilisateur :
   - 250 ms de silence au début, 450 ms à la fin ;
   - passe-haut 300 Hz (2 étages) et passe-bas 3200 Hz (2 étages) ;
   - compresseur : seuil −24 dB, ratio 6, attaque 5 ms, relâchement 60 ms, gain +8 dB ;
   - saturation douce (tanh), puis limiteur à 0,9 ;
   - souffle rose, amplitude 0,04, filtré entre 400 et 3000 Hz.

   Référence exacte : `outils/effet_radio.sh` (chaîne ffmpeg). Implémentation au choix : en Rust (préférable, sans dépendance) ou via ffmpeg. **Ne fais pas les deux.**
7. **File d'attente** : une seule transmission à la fois sur une fréquence, jamais deux voix superposées.
8. **Cache (optionnel, à proposer d'abord)** : garder les sons déjà générés (clé = voix + langue + texte), dans `target/tmp/cache_voix/`.

### Configuration à ajouter (dans `config.example.yaml`, en gardant la structure existante)

```yaml
voix:
  moteur: voicestudio          # voicestudio | piper
  secours: piper
  voicestudio:
    adresse: http://localhost:3900
    delai_max_s: 10
    seed: 42
    table_profils: ~/Musique/Voix IA/voix_profils.json
  effet_radio:
    actif: true
    souffle: 0.04
  controleurs:
    sol: ATC_FR_Sol
    tour: ATC_FR_Tour_f
    approche: ATC_FR_Approche
    controle: ATC_FR_Controle
    etats_unis: ATC_US_Approche
  copilote: Copilote_FR_f
  pilotes_par_compagnie:        # préfixe OACI -> liste de voix (hachage de l'indicatif)
    AFR: [Pilote_FR_1, Pilote_FR_2, Pilote_FR_3]
    TVF: [Pilote_FR_2, Pilote_FR_1]
    BAW: [Pilote_UK_1, Pilote_UK_2_f]
    VIR: [Pilote_UK_2_f, Pilote_UK_1]
    EZY: [Pilote_UK_1, Pilote_UK_2_f]
    UAL: [Pilote_US_1, Pilote_US_2_f]
    DAL: [Pilote_US_2_f, Pilote_US_1]
    AAL: [Pilote_US_1, Pilote_US_2_f]
    QFA: [Pilote_AUS, Pilote_AUS_f]
    AIC: [Pilote_IND]
    CCA: [Pilote_CHN]
    CES: [Pilote_CHN]
    JAL: [Pilote_JPN_f]
    ANA: [Pilote_JPN_f]
    AFL: [Pilote_RUS]
  pilotes_reserve: [Pilote_US_1, Pilote_UK_1, Pilote_AUS, Pilote_IND, Pilote_US_2_f, Pilote_UK_2_f]
  compagnies_francaises: [AFR, TVF, FBU, CRL]
```

Les noms de clés peuvent s'adapter au style de `config.rs`. Le principe, lui, ne change pas : **tout est réglable sans recompiler.**

### Critères de réussite
- [ ] `cargo build --release` et `cargo test` passent.
- [ ] VoiceStudio ouvert : un contrôleur français parle avec `ATC_FR_Tour_f`, en français, avec l'effet radio.
- [ ] Un avion `BAW…` reçoit une voix britannique, et la garde à chaque transmission.
- [ ] VoiceStudio fermé : l'ATC parle avec Piper, sans planter, et le journal l'indique.
- [ ] Deux messages simultanés sont joués l'un après l'autre, jamais superposés.
- [ ] Testé avec `src/bin/faux_xplane.rs`, sans lancer X-Plane.
- [ ] `HISTORIQUE.md` et `LISEZMOI.md` sont mis à jour (section « Voix »).

---

## 6. Outils existants (dans `outils/`)

| Script | Rôle |
|---|---|
| `effet_radio.sh` | Crée la version radio de chaque WAV de `~/Musique/Voix IA` dans `radio/` |
| `creer_profils.py` | Crée un profil VoiceStudio par WAV et écrit `voix_profils.json`. `--essai` = simulation, `--test` = fait parler chaque voix |
| `comparer_reglages.py` | Compare plusieurs réglages de génération pour une voix |

N'en crée pas de nouveau s'il peut être évité. S'il le faut, il va dans `outils/`, avec un en-tête qui explique son usage.

---

## 7. Licence

Le modèle OmniVoice et les sons qu'il génère sont réservés à un **usage non commercial**. Le projet est personnel : c'est conforme. Ne prépare aucune distribution commerciale sans le signaler à l'utilisateur.
