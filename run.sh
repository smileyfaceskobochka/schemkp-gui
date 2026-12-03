#!/usr/bin/env bash
# run.sh — запуск schemkp-gui из репозитория без установки.
# Собирает release-бинарник при первом запуске; аргументы передаются дальше.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")" && pwd)"
if [ ! -x "$ROOT/target/release/schemkp-gui" ]; then
    cargo build --release --manifest-path "$ROOT/Cargo.toml"
fi
exec "$ROOT/target/release/schemkp-gui" "$@"
