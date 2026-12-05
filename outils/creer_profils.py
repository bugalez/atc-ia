#!/usr/bin/env python3
"""
creer_profils.py : transforme chaque fichier .wav d'un dossier en profil de voix VoiceStudio.

- Le nom du profil = le nom du fichier (ex. Pilote_US_1.wav -> profil "Pilote_US_1").
- Les profils qui existent déjà (même nom) sont ignorés : on peut relancer sans risque.
- Le sous-dossier radio/ est ignoré : on clone toujours les originaux, sans effet.
- Le texte de référence est laissé vide : VoiceStudio le transcrit lui-même (Whisper).
- Une table "nom -> identifiant" est enregistrée dans voix_profils.json (servira à l'ATC).

Utilisation (VoiceStudio doit être ouvert) :
  python3 creer_profils.py --essai        # montre ce qui serait fait, sans rien créer
  python3 creer_profils.py                # crée les profils
  python3 creer_profils.py --test         # crée les profils + fait dire une phrase à chacun
  python3 creer_profils.py --dossier "/autre/dossier" --api http://localhost:3900
"""
import argparse
import json
import mimetypes
import sys
import urllib.error
import urllib.request
import uuid
from pathlib import Path

PHRASE_EN = "Air France one two three, climb flight level one two zero, contact Paris Control one two eight decimal one."
PHRASE_FR = "Air France un deux trois, montez niveau de vol un deux zéro, contactez Paris Contrôle un deux huit décimal un."


def requete(methode, url, donnees=None, entetes=None, delai=120):
    req = urllib.request.Request(url, data=donnees, method=methode, headers=entetes or {})
    try:
        with urllib.request.urlopen(req, timeout=delai) as r:
            return r.status, r.read()
    except urllib.error.HTTPError as e:
        return e.code, e.read()
    except (urllib.error.URLError, OSError) as e:
        return 0, str(e).encode()


def multipart(champs, fichiers):
    frontiere = "----atcia" + uuid.uuid4().hex
    morceaux = []
    for nom, valeur in champs.items():
        morceaux.append(
            f'--{frontiere}\r\nContent-Disposition: form-data; name="{nom}"\r\n\r\n{valeur}\r\n'.encode()
        )
    for nom, chemin in fichiers.items():
        type_mime = mimetypes.guess_type(str(chemin))[0] or "application/octet-stream"
        entete = (
            f'--{frontiere}\r\nContent-Disposition: form-data; name="{nom}"; '
            f'filename="{chemin.name}"\r\nContent-Type: {type_mime}\r\n\r\n'
        ).encode()
        morceaux.append(entete + chemin.read_bytes() + b"\r\n")
    morceaux.append(f"--{frontiere}--\r\n".encode())
    return b"".join(morceaux), f"multipart/form-data; boundary={frontiere}"


def liste_profils(api):
    code, corps = requete("GET", api + "/profiles")
    if code != 200:
        sys.exit(f"Impossible de lire les profils (code {code}). VoiceStudio est-il ouvert ?")
    donnees = json.loads(corps)
    if isinstance(donnees, dict):
        for cle in ("profiles", "items", "data", "results"):
            if isinstance(donnees.get(cle), list):
                donnees = donnees[cle]
                break
    profils = {}
    for p in donnees if isinstance(donnees, list) else []:
        if isinstance(p, dict) and p.get("name"):
            profils[p["name"]] = p.get("id") or p.get("profile_id")
    return profils


def langue_du_nom(nom):
    return "fr" if "_FR" in nom.upper() else "en"


def main():
    ap = argparse.ArgumentParser(description="Crée un profil VoiceStudio par fichier .wav")
    ap.add_argument("--dossier", default=str(Path.home() / "Musique" / "Voix IA"))
    ap.add_argument("--api", default="http://localhost:3900")
    ap.add_argument("--essai", action="store_true", help="ne rien créer, juste afficher")
    ap.add_argument("--test", action="store_true", help="faire dire une phrase à chaque profil")
    args = ap.parse_args()

    api = args.api.rstrip("/")
    dossier = Path(args.dossier).expanduser()
    if not dossier.is_dir():
        sys.exit(f"Dossier introuvable : {dossier}")

    code, _ = requete("GET", api + "/health", delai=5)
    if code != 200:
        sys.exit("VoiceStudio ne répond pas. Ouvre-le, attends 30 s, puis relance.")

    wavs = sorted(p for p in dossier.glob("*.wav") if not p.stem.endswith("_radio"))
    if not wavs:
        sys.exit(f"Aucun fichier .wav dans {dossier}")

    existants = liste_profils(api)
    table = {}
    crees = ignores = erreurs = 0

    for wav in wavs:
        nom = wav.stem
        if nom in existants:
            print(f"DÉJÀ    {nom}")
            table[nom] = existants[nom]
            ignores += 1
            continue
        if args.essai:
            print(f"CRÉERAIT {nom}  ({langue_du_nom(nom)})")
            continue
        corps, type_contenu = multipart(
            {"name": nom, "kind": "clone", "language": "Auto", "ref_text": ""},
            {"ref_audio": wav},
        )
        code, rep = requete("POST", api + "/profiles", corps, {"Content-Type": type_contenu})
        if code not in (200, 201):
            print(f"ERREUR  {nom} (code {code}) : {rep[:300].decode(errors='replace')}")
            erreurs += 1
            continue
        try:
            info = json.loads(rep)
        except ValueError:
            info = {}
        pid = info.get("id") or info.get("profile_id") or (info.get("profile") or {}).get("id")
        table[nom] = pid
        print(f"OK      {nom}  -> {pid}")
        crees += 1

    if args.essai:
        print(f"\nMode essai : rien n'a été créé. {ignores} profil(s) existent déjà.")
        return

    sortie = dossier / "voix_profils.json"
    sortie.write_text(json.dumps(table, indent=2, ensure_ascii=False), encoding="utf-8")
    print(f"\n{crees} créé(s), {ignores} déjà présent(s), {erreurs} erreur(s).")
    print(f"Table des voix : {sortie}")

    if args.test and table:
        dossier_test = dossier / "test_profils"
        dossier_test.mkdir(exist_ok=True)
        print(f"\nTest de chaque profil -> {dossier_test}")
        for nom, pid in table.items():
            if not pid:
                print(f"SANS ID {nom} (test impossible)")
                continue
            phrase = PHRASE_FR if langue_du_nom(nom) == "fr" else PHRASE_EN
            demande = json.dumps(
                {"model": "omnivoice", "voice": pid, "input": phrase, "response_format": "wav"}
            ).encode()
            code, audio = requete(
                "POST", api + "/v1/audio/speech", demande, {"Content-Type": "application/json"}
            )
            if code == 200 and audio[:4] == b"RIFF":
                (dossier_test / f"{nom}_test.wav").write_bytes(audio)
                print(f"PARLE   {nom}")
            else:
                print(f"MUET    {nom} (code {code}) : {audio[:300].decode(errors='replace')}")


if __name__ == "__main__":
    main()
