#!/bin/sh
# Writes THIRD-PARTY-LICENSES.txt, the license of every library that is
# compiled into a released build of Amnis.
#
# Needs cargo-about: cargo install cargo-about
set -eu

cd "$(dirname "$0")/.."

cargo about generate --locked --manifest-path crates/amnis/Cargo.toml \
    about.hbs --output-file THIRD-PARTY-LICENSES.txt

echo "Wrote THIRD-PARTY-LICENSES.txt"
