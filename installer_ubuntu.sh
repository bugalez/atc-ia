#!/usr/bin/env bash
# Installation d'ATC IA sous Ubuntu (22.04 ou plus récent).
# À lancer depuis le dossier atc-ia :  bash installer_ubuntu.sh
set -e
cd "$(dirname "$0")"

echo "== 1/4  Paquets du système (mot de passe demandé une fois)"
sudo apt update
# compilation (Rust + son ALSA), Whisper local (git, cmake), lecture du son (pw-play / aplay), navigateur
sudo apt install -y build-essential pkg-config libasound2-dev curl git cmake alsa-utils pipewire-bin xdg-utils

echo "== 2/4  Rust"
if ! command -v cargo >/dev/null 2>&1; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
fi
# shellcheck disable=SC1091
source "$HOME/.cargo/env"

echo "== 3/4  Compilation d'ATC IA (quelques minutes la première fois)"
cargo build --release

echo "== 4/4  Alternat au clavier (touche du clavier comme bouton radio)"
if id -nG "$USER" | grep -qw input; then
  echo "Déjà dans le groupe « input »."
else
  sudo usermod -aG input "$USER"
  echo "Ajouté au groupe « input » : déconnecte-toi puis reconnecte-toi pour que l'alternat clavier marche."
fi

echo
echo "Terminé. Pour lancer ATC IA :  ./lancer_ubuntu.sh"
echo "Au premier lancement, les voix d'IA Piper (≈ 150 Mo) sont téléchargées une seule fois."
