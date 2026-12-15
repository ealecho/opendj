"""Packs openDJ's own gallery skins (website/skins/starter/<name>/) into
dist/skins/official/<name>.opendjskin with an index.json of their ids and
versions. The skin gallery's Functions publish any that are missing or newer
(functions/api/skins/_official.js).

    python3 tools/official_skins.py <website dir> <dist dir>
"""

import json
import pathlib
import re
import sys
import zipfile

website, dist = map(pathlib.Path, sys.argv[1:3])
src = website / "skins" / "starter"
out = dist / "skins" / "official"
out.mkdir(parents=True, exist_ok=True)
skins = []
for d in sorted(p for p in src.iterdir() if p.is_dir()):
    manifest = (d / "skin.toml").read_text()
    field = lambda k: re.search(rf'^{k}\s*=\s*"([^"]*)"', manifest, re.M).group(1)
    name = f"{d.name}.opendjskin"
    with zipfile.ZipFile(out / name, "w", zipfile.ZIP_DEFLATED) as z:
        for f in sorted(d.rglob("*")):
            if f.is_file():
                # Fixed times, so an unchanged skin packs to the same bytes.
                info = zipfile.ZipInfo(str(f.relative_to(d)), (2026, 1, 1, 0, 0, 0))
                info.compress_type = zipfile.ZIP_DEFLATED
                z.writestr(info, f.read_bytes())
    skins.append({"file": name, "id": field("id"), "version": field("version")})
(out / "index.json").write_text(json.dumps({"skins": skins}, indent=1) + "\n")
# The sources aren't pages of the site.
for leftover in [dist / "skins" / "starter"]:
    if leftover.exists():
        import shutil

        shutil.rmtree(leftover)
print(f"Packed {len(skins)} official skins into {out}")
