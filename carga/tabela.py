#!/usr/bin/env python3
"""Tabela por etapa da E6: dados brutos (p50, p95, máximo, fração do total). Sem interpretação.

Uso: python3 -I carga/tabela.py evidence/e6/base-c1 evidence/e6/base-c5
Grava `tabela.md` em cada pasta e imprime na tela.
p95 com n=25 é indicativo (nearest-rank).
"""
import json
import pathlib
import statistics
import sys

RAIZ = pathlib.Path(__file__).resolve().parent.parent
ETAPAS = [("llm (llm.call)", "llm_ms"), ("busca (tool.search_records)", "busca_ms"),
          ("  autorização (authorization.phase)", "authorization_ms"),
          ("    openfga.check (dentro de autorização)", "openfga_ms"),
          ("  banco (db.acquire+db.query, dentro de busca)", "db_ms"),
          ("retry.wait", "retry_wait_ms"), ("resto da tarefa (total - llm - busca - retry)", "resto_ms"),
          ("total (agent.task)", "total_ms")]


def p(valores, q):
    v = sorted(valores)
    k = max(0, min(len(v) - 1, int(round(q * len(v) + 0.5)) - 1))
    return v[k]


def resumir(pasta):
    etapas = [json.loads(l) for l in (RAIZ / pasta / "etapas.jsonl").read_text(encoding="utf-8").splitlines()]
    tarefas = {json.loads(l)["ordem"]: json.loads(l) for l in (RAIZ / pasta / "tarefas.jsonl").read_text(encoding="utf-8").splitlines()}
    et = [e for e in etapas if not e.get("sem_trace")]
    total_soma = sum(e["total_ms"] for e in et)
    out = [f"## {pasta}", "", f"n = {len(et)} tarefas com trace", "",
           "| Etapa | p50 (ms) | p95 (ms, indicativo) | máx (ms) | fração do total |", "|---|---|---|---|---|"]
    for nome, chave in ETAPAS:
        v = [e[chave] for e in et]
        frac = sum(v) / total_soma if total_soma else 0
        out.append(f"| {nome} | {statistics.median(v):.1f} | {p(v, .95):.1f} | {max(v):.1f} | {frac:.1%} |")
    cand = [e["candidatos_n"] for e in et]
    pag = [e["paginas_n"] for e in et]
    custo = [tarefas[e["ordem"]]["uso"]["custo"] for e in et if tarefas[e["ordem"]].get("uso")]
    dur = [tarefas[e["ordem"]]["duracao_cliente_s"] for e in et]
    ret = [(tarefas[e["ordem"]].get("metricas") or {}).get("retentativas", 0) for e in et]
    st = {}
    for e in et:
        st[e["status"]] = st.get(e["status"], 0) + 1
    out += ["", "| Medida | valor |", "|---|---|",
            f"| duração do cliente p50 / p95 / máx (s) | {statistics.median(dur):.2f} / {p(dur,.95):.2f} / {max(dur):.2f} |",
            f"| candidatos examinados p50 / máx | {statistics.median(cand):.0f} / {max(cand)} |",
            f"| páginas de busca p50 / máx | {statistics.median(pag):.0f} / {max(pag)} |",
            f"| retentativas (soma) | {sum(ret)} |",
            f"| custo informado, soma (USD) | {sum(custo):.8f} |",
            f"| status | {st} |", ""]
    return "\n".join(out)


if __name__ == "__main__":
    for pasta in sys.argv[1:]:
        texto = resumir(pasta)
        (RAIZ / pasta / "tabela.md").write_text(texto + "\n", encoding="utf-8")
        print(texto)
