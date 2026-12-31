#!/bin/sh
# Assembles the site that Firebase Hosting serves (firebase.json: "public") into ./public:
#
#   public/                   the landing page, install.sh, robots.txt, sitemap.xml (from site/)
#   public/playground/        the playground build (playground/dist, Vite base "/playground/")
#
# By default it builds the playground first (`npm run build` in playground/, which needs
# `npm ci` and the tools of docs/README.md "Building the WebAssembly module"). With
# `--no-playground-build` it reuses an existing playground/dist.
set -eu

ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"

BUILD_PLAYGROUND=yes
for arg in "$@"; do
    case "$arg" in
        --no-playground-build) BUILD_PLAYGROUND=no ;;
        *)
            echo "usage: scripts/build-site.sh [--no-playground-build]" >&2
            exit 2
            ;;
    esac
done

if [ "$BUILD_PLAYGROUND" = yes ]; then
    (cd playground && npm run build)
fi

if [ ! -f playground/dist/index.html ]; then
    echo "error: playground/dist/index.html not found; run without --no-playground-build." >&2
    exit 1
fi

rm -rf public
mkdir -p public/playground

# The landing page and its files.
cp site/index.html site/style.css site/download.js site/install.sh site/robots.txt \
    site/sitemap.xml public/
# One copy of each shared image lives elsewhere in the repository.
cp docs/images/social-preview.png public/social-preview.png
cp playground/public/favicon.svg playground/public/apple-touch-icon.png public/

# The playground.
cp -R playground/dist/. public/playground/

echo "Wrote public/ ($(find public -type f | wc -l | tr -d ' ') files)"
