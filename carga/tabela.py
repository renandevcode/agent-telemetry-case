#!/usr/bin/env python3
"""Tabela por etapa da E6: dados brutos (p50, p95, máximo, fração do total). Sem interpretação.

Uso: python3 -I carga/tabela.py evidence/e6/base-c1 evidence/e6/base-c5
Grava `tabela.md` em cada pasta e imprime na tela.
p95 com n=25 é indicativo (nearest-rank).
"""
import json
import math
import pathlib
import runpy
import statistics
import sys

RAIZ = pathlib.Path(__file__).resolve().parent.parent
METODOS = {"p50": "mediana convencional: média dos dois centrais quando n é par",
           "p95": "posto mais próximo: valor ordenado na posição ceil(0.95*n)",
           "vazio": "null; ausência não é zero"}
ETAPAS = [("llm fora da busca (união temporal)", "llm_fora_busca_ms"), ("busca (união de tool.search_records)", "busca_ms"),
          ("  autorização (authorization.phase)", "authorization_ms"),
          ("    openfga.check (dentro de autorização)", "openfga_ms"),
          ("  banco (db.acquire+db.query, dentro de busca)", "db_ms"),
          ("retry.wait (inclusivo; não aditivo)", "retry_wait_ms"),
          ("retry fora de llm/busca", "retry_fora_etapas_ms"),
          ("resto da tarefa (total - união llm/busca/retry)", "resto_ms"),
          ("total (agent.task)", "total_ms")]


def p(valores, q):
    """p50 = mediana convencional; demais quantis = posto mais próximo (ceil(q*n))."""
    v = sorted(valores)
    if not v:
        return None
    if q == .5:
        return statistics.median(v)
    return v[max(0, min(len(v) - 1, math.ceil(q * len(v)) - 1))]



def resumir(pasta):
    etapas = carregar_etapas(RAIZ / pasta)
    tarefas = {json.loads(l)["ordem"]: json.loads(l) for l in (RAIZ / pasta / "tarefas.jsonl").read_text(encoding="utf-8").splitlines()}
    et = [e for e in etapas if not e.get("sem_trace")]
    total_soma = sum(e["total_ms"] for e in et)
    out = [f"## {pasta}", "", f"n = {len(et)} tarefas com trace", "",
           "p50: mediana convencional; p95: posto mais próximo. Cada amostra é uma tarefa.",
           "Autorização, checks e banco são somas internas por tarefa; não são medidas por chamada.",
           "Somente llm fora da busca + busca + retry fora das etapas + resto decompõem o total.", "",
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


def carregar_etapas(pasta):
    """Recalcula somente em memória: nunca regrava etapas ou traces históricos."""
    extrair = runpy.run_path(str(RAIZ / "carga/etapas.py"))["etapas"]
    tarefas = [json.loads(l) for l in (pasta / "tarefas.jsonl").read_text(encoding="utf-8").splitlines()]
    saida = []
    for t in tarefas:
        caminho = pasta / "traces" / f"{t.get('trace_id')}.json"
        if not caminho.exists():
            saida.append(dict(t, sem_trace=True))
            continue
        saida.append(dict(t, **extrair(json.loads(caminho.read_text(encoding="utf-8")))))
    return saida


def composicao_conjuntos():
    from collections import Counter
    conjuntos = json.loads((RAIZ / "carga/conjuntos.json").read_text(encoding="utf-8"))
    return {nome: {"total": len(itens), "por_tipo": dict(Counter(x["tipo"] for x in itens))}
            for nome, itens in conjuntos["conjuntos"].items()}


if __name__ == "__main__":
    for pasta in sys.argv[1:]:
        texto = resumir(pasta)
        (RAIZ / pasta / "tabela.md").write_text(texto + "\n", encoding="utf-8")
        print(texto)
