#!/bin/sh
# Packs website/skins/starter/<name>/ into target/starter-skins/<Name>.opendjskin
# for uploading to the skin gallery.
set -e
cd "$(dirname "$0")/.."
out=target/starter-skins
mkdir -p "$out"
for d in website/skins/starter/*/; do
  name=$(sed -n 's/^name = "\(.*\)"/\1/p' "$d/skin.toml" | head -1)
  rm -f "$out/$name.opendjskin"
  (cd "$d" && zip -qr -X "../../../../$out/$name.opendjskin" .)
  echo "$out/$name.opendjskin"
done
