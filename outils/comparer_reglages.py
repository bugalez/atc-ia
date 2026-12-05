#!/usr/bin/env python3
"""
comparer_reglages.py : refait dire la phrase de test à une ou plusieurs voix,
avec plusieurs réglages de qualité, pour trouver celui qui supprime les "hachures".

Ne modifie aucun profil : il crée seulement des fichiers à écouter dans
  ~/Musique/Voix IA/test_profils/comparaison/

Utilisation (VoiceStudio ouvert) :
  python3 comparer_reglages.py ATC_FR_Tour_f ATC_US_Approche Copilote_FR_f
"""
import json
import sys
import urllib.error
import urllib.request
from pathlib import Path

API = "http://localhost:3900"
DOSSIER = Path.home() / "Musique" / "Voix IA"
PHRASE_EN = "Air France one two three, climb flight level one two zero, contact Paris Control one two eight decimal one."
PHRASE_FR = "Air France un deux trois, montez niveau de vol un deux zéro, contactez Paris Contrôle un deux huit décimal un."

# Chaque variante = des réglages ajoutés à la demande. "A" = réglages par défaut.
VARIANTES = {
    "A_defaut": {},
    "B_qualite": {"num_step": 64},
    "C_qualite_guidage": {"num_step": 64, "guidance_scale": 3.0},
    "D_sans_pretraitement": {"num_step": 64, "preprocess_prompt": False, "denoise": False},
}


def parler(voix, texte, langue, extra):
    demande = {"model": "omnivoice", "voice": voix, "input": texte,
               "response_format": "wav", "language": langue, "seed": 42}
    demande.update(extra)
    req = urllib.request.Request(API + "/v1/audio/speech", data=json.dumps(demande).encode(),
                                 headers={"Content-Type": "application/json"}, method="POST")
    try:
        with urllib.request.urlopen(req, timeout=180) as r:
            return r.read(), None
    except urllib.error.HTTPError as e:
        return None, f"code {e.code} : {e.read()[:300].decode(errors='replace')}"
    except (urllib.error.URLError, OSError) as e:
        return None, str(e)


def main():
    noms = sys.argv[1:]
    if not noms:
        sys.exit("Indique au moins un nom de voix, ex. : python3 comparer_reglages.py ATC_FR_Tour_f")
    table_fichier = DOSSIER / "voix_profils.json"
    if not table_fichier.exists():
        sys.exit(f"Table introuvable : {table_fichier} (lance d'abord creer_profils.py)")
    table = json.loads(table_fichier.read_text(encoding="utf-8"))

    sortie = DOSSIER / "test_profils" / "comparaison"
    sortie.mkdir(parents=True, exist_ok=True)

    for nom in noms:
        pid = table.get(nom)
        if not pid:
            print(f"INCONNU {nom} (absent de voix_profils.json)")
            continue
        francais = "_FR" in nom.upper()
        texte = PHRASE_FR if francais else PHRASE_EN
        langue = "French" if francais else "English"
        for variante, extra in VARIANTES.items():
            audio, erreur = parler(pid, texte, langue, extra)
            if audio and audio[:4] == b"RIFF":
                (sortie / f"{nom}_{variante}.wav").write_bytes(audio)
                print(f"OK      {nom}  {variante}")
            else:
                print(f"ÉCHEC   {nom}  {variante}  {erreur or 'réponse inattendue'}")

    print(f"\nÀ écouter dans : {sortie}")
    print("Pour tout écouter à la suite :")
    print(f'  cd "{sortie}" && for f in *.wav; do echo "▶ $f"; aplay -q "$f"; done')


if __name__ == "__main__":
    main()
