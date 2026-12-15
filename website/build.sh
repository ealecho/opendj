#!/usr/bin/env bash
# Builds opendj.app into dist/: the landing pages as they are, plus the
# Starlight docs (docs/) in dist/docs and the Gear page's data in dist/gear. Cloudflare Pages runs this with the
# project's root directory set to website/ and the output directory set to
# dist; its build image has Node (version in .node-version).
set -euo pipefail
cd "$(dirname "$0")"

rm -rf dist
mkdir -p dist
cp -R index.html 404.html _redirects favicon.ico style.css home.css site.css main.js site.js _headers assets tutorials about releases privacy stats gear skins schema \
  download faq community make apps credits features dist/
# Every page gets the shared top bar and footer (partials/), and the apps
# directory and credits pages their cards (apps/apps.json, credits/credits.json).
python3 tools/partials.py dist
python3 tools/apps.py dist
python3 tools/credits.py dist
python3 tools/features.py dist
# openDJ's own gallery skins, published by the gallery's Functions (functions/api/skins/_official.js).
python3 tools/official_skins.py . dist

cd docs
npm ci --no-audit --no-fund
npm run build
cd ..
# The Gear page's data, from the controller list and the docs' drawings.
python3 tools/gear.py .. dist
# Device files, for the mapping directory's validator (functions/api/mappings).
mkdir -p dist/gear/devices && cp ../res/controllers/devices/*.opendj-device dist/gear/devices/
# /llms.txt and /llms-full.txt for AI tools, from the docs and the Make and FAQ pages.
python3 tools/llms.py dist
# /sitemap.xml and /robots.txt so search engines find every page.
python3 tools/sitemap.py dist
echo "Built $(find dist -type f | wc -l) files into website/dist"
