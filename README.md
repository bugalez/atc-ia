# ATC IA

Contrôleur aérien, instructeur et copilote à intelligence artificielle pour X-Plane 11/12, en Rust.

- Contrôle aérien réaliste en phraséologie française (Prévol, Sol, Tour, Départ, Approche), à la voix ou au clavier.
- Instructeur : correction de la phraséologie, souffleur, portes de stabilisation, débriefing, note radio.
- Copilote à la voix (train, volets, feux, fréquences, pilote automatique), PNC et trafic fictif.
- Page de contrôle sur un deuxième écran ou une tablette.

Mode d'emploi complet : [LISEZMOI.md](LISEZMOI.md). Historique des versions : [HISTORIQUE.md](HISTORIQUE.md).

## Démarrage rapide

```
cargo build --release
copy config.example.yaml config.yaml
.\target\release\atc-ia.exe
```

Puis ouvre l'adresse affichée dans la console et remplis l'onglet Configuration (dossier X-Plane, vol, clé d'IA).

`config.yaml` contient ta clé d'API et ton code d'accès : il est exclu du dépôt (`.gitignore`), ne le publie jamais.
