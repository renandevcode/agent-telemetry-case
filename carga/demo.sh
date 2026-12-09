#!/bin/bash
# Demo curta (E10): 3 tarefas do conjunto `demo` (perguntas sintéticas), uma de cada vez, e o
# trace_id de cada uma. Pré-requisito: a pilha no ar e `seed load` feito (ver README).
# Uso: carga/demo.sh   (a porta vem de AGENT_PORT, padrão 8080)
set -eu
cd "$(dirname "$0")/.."
SAIDA="evidence/demo-$(date -u +%Y%m%dT%H%M%SZ)"
cargo build -q --release -p carga
target/release/carga --conjunto demo --concorrencia 1 --saida "$SAIDA" \
  --agente "http://127.0.0.1:${AGENT_PORT:-8080}"
python3 -I - "$SAIDA" <<'PY'
import json, pathlib, sys
arq = pathlib.Path(sys.argv[1]) / "tarefas.jsonl"
for linha in arq.read_text(encoding="utf-8").splitlines():
    t = json.loads(linha)
    print("ordem=%s tipo=%s status=%s trace_id=%s" % (t["ordem"], t["tipo"], t["status"], t["trace_id"]))
PY
