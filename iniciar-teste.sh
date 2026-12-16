#!/usr/bin/env bash
# Boitatá: sobe a ponte, o veículo simulado e a interface (Linux/macOS).
# Os argumentos vão para o veículo simulado: ./iniciar-teste.sh --preset balao --time-scale 10
# Requer Rust (rustup) e Node.js 20.19+ ou 22.12+. Ctrl+C encerra tudo.
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"

command -v cargo >/dev/null || { echo "[erro] cargo não encontrado. Instale o Rust: https://rustup.rs"; exit 1; }
command -v npm >/dev/null || { echo "[erro] npm não encontrado. Instale o Node.js LTS: https://nodejs.org"; exit 1; }

echo "== Compilando a ponte e o veículo simulado (a primeira vez demora alguns minutos)"
cargo build --release -p boitata-bridge --bins
echo "== Instalando dependências da interface"
(cd gcs-web && { [ -d node_modules ] || npm ci; })

pids=()
trap 'kill "${pids[@]}" 2>/dev/null' EXIT INT TERM
target/release/boitata-bridge & pids+=($!)
sleep 1
target/release/boitata-vehicle "$@" & pids+=($!)
(cd gcs-web && npm run dev -- --open) & pids+=($!)
echo "Pronto: http://localhost:5173 — Ctrl+C encerra."
wait
