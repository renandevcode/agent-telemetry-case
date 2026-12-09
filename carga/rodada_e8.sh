#!/bin/bash
# Uma rodada da E8: troca a imagem do agente (sem build), confere ID e StartedAt, roda a carga
# base e lê o uso da chave antes e depois. Uso: carga/rodada_e8.sh <b1|a2> <concorrencia> <repeticao>
# As imagens já devem existir (tags case-atlas:b1 e case-atlas:a2). Nunca constrói imagem.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build -q --release -p carga  # o executor fica compilado antes de começar a medição
V=$1; C=$2; R=$3; NOME="$(echo "$V" | tr '[:lower:]' '[:upper:]')-c$C-r$R"
ID=$(docker inspect -f '{{.Id}}' "case-atlas:$V")
docker tag "$ID" case-atlas:local
docker compose up -d --no-deps agent >/dev/null 2>&1
sleep 12
echo "guarda_inicio $NOME conteiner=$(docker inspect -f '{{.Id}}' case-atlas-agent-1 | cut -c1-12) img=$(docker inspect -f '{{.Image}}' case-atlas-agent-1) iniciado=$(docker inspect -f '{{.State.StartedAt}}' case-atlas-agent-1) esperado=$ID"
python3 -I carga/uso_chave.py "$NOME-antes" >/dev/null
timeout 900 target/release/carga --conjunto base --concorrencia "$C" --saida "evidence/e8/$NOME" --agente "http://127.0.0.1:${AGENT_PORT:-8080}"
echo "guarda_fim $NOME conteiner=$(docker inspect -f '{{.Id}}' case-atlas-agent-1 | cut -c1-12) img=$(docker inspect -f '{{.Image}}' case-atlas-agent-1) iniciado=$(docker inspect -f '{{.State.StartedAt}}' case-atlas-agent-1)"
python3 -I carga/uso_chave.py "$NOME-depois" | cut -c1-110
