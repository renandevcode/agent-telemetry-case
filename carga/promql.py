#!/usr/bin/env python3
"""Cruzamento PromQL da E6: diferença de contadores cumulativos entre o início e o fim da rodada.

Uso: python3 -I carga/promql.py evidence/e6/base-c1 evidence/e6/base-c5
Lê os contadores (cumulativos) em t0 = início da primeira rodada e t1 = fim da última + 90 s
(o exportador de métricas envia a cada 60 s) e grava `evidence/e6/promql-bloco.json`.
Limite: rodadas próximas não são isoladas pelo exportador (60 s); por isso a conferência é
do bloco inteiro, e a tabela por etapa usa os traces.
"""
import datetime
import json
import pathlib
import subprocess
import sys

RAIZ = pathlib.Path(__file__).resolve().parent.parent
MARGEM_EXPORTACAO_S = 90
CONSULTAS = {
    "tarefas": "sum by (task_status) (atlas_tarefa_total)",
    "tarefa_duracao": "sum(atlas_tarefa_duracao_seconds_sum)",
    "tarefa_contagem": "sum(atlas_tarefa_duracao_seconds_count)",
    "llm_duracao": "sum(atlas_llm_duracao_seconds_sum)",
    "llm_contagem": "sum(atlas_llm_duracao_seconds_count)",
    "busca_cliente_duracao": "sum(atlas_busca_cliente_duracao_seconds_sum)",
    "busca_cliente_contagem": "sum(atlas_busca_cliente_duracao_seconds_count)",
    "busca_servidor_duracao": "sum(atlas_busca_duracao_seconds_sum)",
    "busca_servidor_contagem": "sum(atlas_busca_duracao_seconds_count)",
    "autorizacao_duracao": "sum(atlas_authorization_duracao_seconds_sum)",
    "autorizacao_contagem": "sum(atlas_authorization_duracao_seconds_count)",
    "banco_duracao": "sum(atlas_db_duracao_seconds_sum)",
    "banco_contagem": "sum(atlas_db_duracao_seconds_count)",
    "candidatos": "sum by (busca_decisao) (atlas_busca_candidatos_total)",
    "interrompidas": "sum(atlas_busca_interrompidas_total)",
    "tokens": "sum by (llm_token_tipo) (atlas_llm_tokens_total)",
    "custo_usd": "sum(atlas_llm_custo_usd_USD_total)",
    "retentativas": "sum by (retry_target) (atlas_retentativas_total)",
}


def valor(q, tempo):
    saida = subprocess.run(
        ["docker", "compose", "exec", "-T", "lgtm", "curl", "-s", "-m", "60", "-G",
         "localhost:9090/api/v1/query", "--data-urlencode", f"query={q}",
         "--data-urlencode", f"time={tempo}"],
        cwd=RAIZ, capture_output=True, text=True, check=True, stdin=subprocess.DEVNULL,
    ).stdout
    dados = json.loads(saida)["data"]["result"]
    return {json.dumps(r["metric"], sort_keys=True): float(r["value"][1]) for r in dados}


def main():
    rodadas = [RAIZ / p for p in sys.argv[1:]]
    resumos = [json.loads((r / "resumo.json").read_text(encoding="utf-8")) for r in rodadas]
    ini = datetime.datetime.fromisoformat(resumos[0]["inicio_run_utc"]).timestamp()
    fim = datetime.datetime.fromisoformat(resumos[-1]["fim_run_utc"]).timestamp()
    t0, t1 = ini, fim + MARGEM_EXPORTACAO_S
    deltas = {}
    for nome, q in CONSULTAS.items():
        a, b = valor(q, t0), valor(q, t1)
        deltas[nome] = {rot: round(b.get(rot, 0.0) - a.get(rot, 0.0), 6) for rot in sorted(set(a) | set(b))}
    m = lambda s, c: (deltas[s].get("{}", 0.0) / deltas[c].get("{}", 1.0)) if deltas[c].get("{}") else None
    medias = {
        "tarefa_media_s": m("tarefa_duracao", "tarefa_contagem"),
        "llm_media_s": m("llm_duracao", "llm_contagem"),
        "busca_cliente_media_s": m("busca_cliente_duracao", "busca_cliente_contagem"),
        "busca_servidor_media_s": m("busca_servidor_duracao", "busca_servidor_contagem"),
        "autorizacao_media_s": m("autorizacao_duracao", "autorizacao_contagem"),
        "banco_media_s": m("banco_duracao", "banco_contagem"),
    }
    saida = {"t0_unix": t0, "t1_unix": t1, "deltas": deltas, "medias": medias}
    (RAIZ / "evidence/e6/promql-bloco.json").write_text(json.dumps(saida, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(json.dumps({"medias": medias, "tarefas": deltas["tarefas"], "candidatos": deltas["candidatos"],
                      "custo_usd": deltas["custo_usd"], "retentativas": deltas["retentativas"]}, indent=1, ensure_ascii=False))


if __name__ == "__main__":
    main()
