#!/usr/bin/env bash
# effet_radio.sh : crée une version "radio VHF" de chaque fichier .wav d'un dossier.
# Les originaux ne sont jamais modifiés ; les résultats vont dans le sous-dossier radio/.
#
# Utilisation :
#   bash effet_radio.sh                          (dossier par défaut : ~/Musique/Voix IA)
#   bash effet_radio.sh "/chemin/vers/dossier"
#
# Réglages possibles (variables d'environnement) :
#   SOUFFLE=0.04   volume du souffle de fond (0 = aucun, 0.08 = fort)
#   ECRASER=1      refaire aussi les fichiers déjà traités

set -euo pipefail

# Force le point comme séparateur décimal (sinon, en français, "6,07" casse ffmpeg)
export LC_ALL=C

DOSSIER="${1:-$HOME/Musique/Voix IA}"
SOUFFLE="${SOUFFLE:-0.04}"
ECRASER="${ECRASER:-0}"
SORTIE="$DOSSIER/radio"

if ! command -v ffmpeg >/dev/null 2>&1; then
  echo "ffmpeg n'est pas installé. Installe-le avec : sudo apt install ffmpeg"
  exit 1
fi

if [ ! -d "$DOSSIER" ]; then
  echo "Dossier introuvable : $DOSSIER"
  exit 1
fi

mkdir -p "$SORTIE"

shopt -s nullglob
fichiers=("$DOSSIER"/*.wav)
if [ ${#fichiers[@]} -eq 0 ]; then
  echo "Aucun fichier .wav dans : $DOSSIER"
  exit 0
fi

faits=0
ignores=0
erreurs=0

for f in "${fichiers[@]}"; do
  nom="$(basename "$f" .wav)"
  cible="$SORTIE/${nom}_radio.wav"

  if [ -f "$cible" ] && [ "$ECRASER" != "1" ]; then
    ignores=$((ignores + 1))
    continue
  fi

  # Durée du fichier + 2 s de marge pour le souffle de fond
  duree=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$f")
  duree_bruit=$(LC_ALL=C awk -v d="$duree" 'BEGIN { printf "%.2f", d + 2 }')

  if ffmpeg -hide_banner -loglevel error -y -i "$f" \
      -f lavfi -i "anoisesrc=color=pink:amplitude=${SOUFFLE}:sample_rate=24000:duration=${duree_bruit}" \
      -filter_complex "\
[0:a]aresample=24000,adelay=250,apad=pad_dur=0.45,\
highpass=f=300,highpass=f=300,lowpass=f=3200,lowpass=f=3200,\
acompressor=threshold=-24dB:ratio=6:attack=5:release=60:makeup=8dB,\
asoftclip=type=tanh,volume=0.9[v];\
[1:a]highpass=f=400,lowpass=f=3000[n];\
[v][n]amix=inputs=2:duration=first:normalize=0,alimiter=limit=0.9[out]" \
      -map "[out]" -ac 1 -ar 24000 "$cible"; then
    echo "OK      $nom"
    faits=$((faits + 1))
  else
    echo "ERREUR  $nom"
    erreurs=$((erreurs + 1))
  fi
done

echo
echo "Terminé : $faits traité(s), $ignores déjà fait(s), $erreurs erreur(s)."
echo "Résultats dans : $SORTIE"
