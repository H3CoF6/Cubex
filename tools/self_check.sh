#!/bin/sh
# Batch self-check for the Cubex catalog and desktop puzzle list.
# Usage: tools/self_check.sh [pCubes/Puzzles directory]
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
catalog="${CATALOG:-.local/catalog.json}"

if [ "$#" -ge 1 ]; then
    mkdir -p .local
    python3 -B tools/import_pcubes.py "$1" --geometry > "$catalog"
    python3 -B tools/build_catalog.py "$catalog" assets/pcubes_catalog.json.gz
fi

python3 -B -m unittest discover -s tools
if [ -f "$catalog" ]; then
    cargo run -q -p cubex-format --example catalog -- "$catalog"
else
    echo "skip full catalog check: $catalog not found (pass the pCubes Puzzles directory)"
fi
cargo run -q -- --check-catalog
