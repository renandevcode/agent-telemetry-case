#!/usr/bin/env python3
"""Análise da E7 sobre os dados já existentes da E6 (sem chamada de modelo).

Uso: python3 -I carga/analise_e7.py
Lê evidence/e6/<rodada>/{tarefas.jsonl,resumo.json,traces/*.json} e grava evidence/e7/analise.json.
Só usa atributos gravados nos traces e campos de tarefas.jsonl. Nada é estimado.
"""
import base64
import datetime
import json
import math
import pathlib
import runpy
import statistics

RAIZ = pathlib.Path(__file__).resolve().parent.parent
E6 = RAIZ / "evidence" / "e6"
RODADAS = ["base-c1", "base-c5"]


def pico_concorrencia(intervalos, margem=0.005):
    # Sobreposição real: encolhe cada intervalo em `margem` nas duas pontas. Sem isso,
    # arredondamento do ISO (ms) e do cronômetro monotônico gera picos falsos (ex.: 6 em c=5).
    ev = sorted([(a + margem, 1) for a, _ in intervalos] + [(b - margem, -1) for _, b in intervalos],
                key=lambda e: (e[0], e[1]))
    ativos = maximo = 0
    for _, d in ev:
        ativos += d
        maximo = max(maximo, ativos)
    return maximo


def pct(valores, q):
    """p50 = mediana convencional; demais quantis = posto mais próximo (ceil(q*n))."""
    v = sorted(valores)
    if not v:
        return None
    if q == .5:
        return statistics.median(v)
    return v[max(0, min(len(v) - 1, math.ceil(q * len(v)) - 1))]



def ranks(xs):
    ordem = sorted(range(len(xs)), key=lambda i: xs[i])
    r = [0.0] * len(xs)
    i = 0
    while i < len(ordem):
        j = i
        while j + 1 < len(ordem) and xs[ordem[j + 1]] == xs[ordem[i]]:
            j += 1
        for k in range(i, j + 1):
            r[ordem[k]] = (i + j) / 2 + 1
        i = j + 1
    return r


def spearman(xs, ys):
    if len(xs) < 3:
        return None
    rx, ry = ranks(xs), ranks(ys)
    mx, my = statistics.mean(rx), statistics.mean(ry)
    num = sum((a - mx) * (b - my) for a, b in zip(rx, ry))
    den = (sum((a - mx) ** 2 for a in rx) * sum((b - my) ** 2 for b in ry)) ** 0.5
    return num / den if den else None


def slope(xs, ys):
    # inclinação da reta de mínimos quadrados (ms por unidade de x)
    mx, my = statistics.mean(xs), statistics.mean(ys)
    den = sum((x - mx) ** 2 for x in xs)
    return sum((x - mx) * (y - my) for x, y in zip(xs, ys)) / den if den else None


def atributos(span):
    # OTLP/JSON envia int64 como texto: converte o que é número para não somar string.
    out = {}
    for a in span.get("attributes", []):
        v = list(a["value"].values())[0]
        if a["key"] == "llm.custo":
            v = float(v)
        elif a["key"].startswith("llm.tokens") or a["key"] in ("llm.attempt", "busca.examinados", "busca.negados", "busca.checks", "busca.retornados"):
            v = int(v)
        out[a["key"]] = v
    return out


def spans_do_trace(trace):
    out = []
    for rs in trace["batches"]:
        for ss in rs["scopeSpans"]:
            for s in ss["spans"]:
                out.append({
                    "id": base64.b64decode(s["spanId"]).hex(),
                    "pai": base64.b64decode(s["parentSpanId"]).hex() if s.get("parentSpanId") else "",
                    "nome": s["name"],
                    "ms": (int(s["endTimeUnixNano"]) - int(s["startTimeUnixNano"])) / 1e6,
                    "attr": atributos(s),
                })
    return out


def carregar(rodada):
    pasta = E6 / rodada
    tarefas = [json.loads(l) for l in (pasta / "tarefas.jsonl").read_text(encoding="utf-8").splitlines()]
    resumo = json.loads((pasta / "resumo.json").read_text(encoding="utf-8"))
    return tarefas, resumo


def analisar_rodada(rodada):
    tarefas, resumo = carregar(rodada)
    ini = datetime.datetime.fromisoformat(resumo["inicio_run_utc"])
    fim = datetime.datetime.fromisoformat(resumo["fim_run_utc"])
    duracao_run = (fim - ini).total_seconds()
    chamadas, buscas, checks, por_tarefa = [], [], [], {}
    for t in tarefas:
        trace = json.loads((E6 / rodada / "traces" / f"{t['trace_id']}.json").read_text(encoding="utf-8"))
        sp = spans_do_trace(trace)
        por_id = {s["id"]: s for s in sp}

        def ancestral_de_busca(s):
            atual = por_id.get(s["pai"])
            while atual is not None:
                if atual["nome"] == "tool.search_records":
                    return atual["id"]
                atual = por_id.get(atual["pai"])
            return None

        for s in sp:
            if s["nome"] == "llm.call":
                a = s["attr"]
                chamadas.append({
                    "ordem": t["ordem"], "ms": s["ms"],
                    "entrada": a.get("llm.tokens_entrada", 0), "saida": a.get("llm.tokens_saida", 0),
                    "cache": a.get("llm.tokens_cache", 0), "raciocinio": a.get("llm.tokens_raciocinio", 0),
                    "custo": a.get("llm.custo"), "tentativa": a.get("llm.attempt"),
                })
            if s["nome"] == "busca.registros":
                a = s["attr"]
                buscas.append({"ordem": t["ordem"], "examinados": a.get("busca.examinados"),
                               "negados": a.get("busca.negados"), "checks": a.get("busca.checks"),
                               "interrompida": a.get("busca.interrompida"), "retornados": a.get("busca.retornados"),
                               "id_busca": None, "auth_ms": None})
            if s["nome"] == "openfga.check":
                checks.append({"ordem": t["ordem"], "ms": s["ms"],
                               "resultado": s["attr"].get("authorization.resultado"),
                               "busca_id": ancestral_de_busca(s)})
        # busca por tarefa: uma linha por tool.search_records, com checks e tempo de autorização dentro dela
        for s in sp:
            if s["nome"] == "tool.search_records":
                filhos = [x for x in sp if x["nome"] == "authorization.phase" and ancestral_de_busca(x) == s["id"]]
                nchk = sum(1 for c in checks if c["busca_id"] == s["id"])
                buscas_t = [b for b in buscas if b["ordem"] == t["ordem"]]
                por_tarefa.setdefault(t["ordem"], {"buscas_tool": 0})["buscas_tool"] += 1
                s["_auth_ms"] = sum(f["ms"] for f in filhos)
                s["_checks"] = nchk
        por_tarefa.setdefault(t["ordem"], {"buscas_tool": 0}).update({"tipo": t["tipo"], "trace_id": t["trace_id"],
                                       "inicio": datetime.datetime.fromisoformat(t["inicio_utc"]).timestamp(),
                                       "duracao_s": t["duracao_cliente_s"], "uso": t.get("uso"),
                                       "metricas": t.get("metricas"),
                                       "custo": (t.get("uso") or {}).get("custo")})
    # Buscas (uma por tool.search_records) com autorização: montadas a partir dos traces para ter o tempo
    buscas_tool = []
    for t in tarefas:
        trace = json.loads((E6 / rodada / "traces" / f"{t['trace_id']}.json").read_text(encoding="utf-8"))
        sp = spans_do_trace(trace)
        por_id = {s["id"]: s for s in sp}
        for s in sp:
            if s["nome"] != "busca.registros":
                continue
            # autorização: filhos diretos da busca.registros com nome authorization.phase
            auth = [x for x in sp if x["nome"] == "authorization.phase" and x["pai"] == s["id"]]
            ck = [x for x in sp if x["nome"] == "openfga.check" and any(
                p["nome"] == "authorization.phase" and p["id"] == x["pai"] and p["pai"] == s["id"] for p in [por_id.get(x["pai"], {"nome": "", "id": "", "pai": ""})])]
            buscas_tool.append({"ordem": t["ordem"], "examinados": s["attr"].get("busca.examinados"),
                                "negados": s["attr"].get("busca.negados"),
                                "interrompida": s["attr"].get("busca.interrompida"),
                                "retornados": s["attr"].get("busca.retornados"),
                                "auth_ms": sum(a["ms"] for a in auth), "checks": len(ck),
                                "checks_ms": [c["ms"] for c in ck],
                                "resultados": [c["attr"].get("authorization.resultado") for c in ck] if False else
                                [x["attr"].get("authorization.resultado") for x in sp if x["nome"] == "openfga.check" and x["pai"] in {a["id"] for a in auth}]})
    return {"rodada": rodada, "tarefas": tarefas, "resumo": resumo, "duracao_run_s": duracao_run,
            "chamadas": chamadas, "buscas": buscas_tool, "por_tarefa": por_tarefa}


def main():
    dados = {r: analisar_rodada(r) for r in RODADAS}
    tabela = runpy.run_path(str(RAIZ / "carga/tabela.py"))
    out = {"metodos": tabela["METODOS"], "composicao_conjuntos": tabela["composicao_conjuntos"]()}
    out["decomposicao_por_tarefa"] = {}
    for r in RODADAS:
        etapas = tabela["carregar_etapas"](E6 / r)
        validas = [e for e in etapas if not e.get("sem_trace")]
        campos = ["total_ms", "llm_ms", "busca_ms", "llm_fora_busca_ms", "retry_wait_ms",
                  "retry_fora_etapas_ms", "sobreposicao_llm_busca_ms", "resto_ms",
                  "authorization_ms", "openfga_ms", "db_ms"]
        out["decomposicao_por_tarefa"][r] = {
            "tarefas": len(etapas), "sem_trace": len(etapas) - len(validas),
            "aditivos": ["llm_fora_busca_ms", "busca_ms", "retry_fora_etapas_ms", "resto_ms"],
            "nota": "tempo de parede por união de intervalos; autorização/checks/banco são somas internas por tarefa, não aditivas ao total",
            "etapas_ms": {k: {"soma": round(sum(e[k] for e in validas), 3),
                                "p50": pct([e[k] for e in validas], .5),
                                "p95": pct([e[k] for e in validas], .95)} for k in campos},
        }
    for r, d in dados.items():
        tar = d["tarefas"]
        n = len(tar)
        dur = [t["duracao_cliente_s"] for t in tar]
        out[r] = {
            "n": n, "tarefas_por_status": {s: sum(t["status"] == s for t in tar) for s in sorted({t["status"] for t in tar})},
            "unidade": "tarefa (todas, inclusive falhas)", "duracao_run_s": round(d["duracao_run_s"], 2),
            "vazao_tarefas_por_min": round(n / (d["duracao_run_s"] / 60), 2),
            "duracao_cliente_p50_s": round(statistics.median(dur), 3),
            "duracao_cliente_p95_s": round(pct(dur, .95), 3),
            "duracao_cliente_max_s": round(max(dur), 3),
        }
    # 1b: concorrência máxima observada (início + duração do cliente), com margem de 5 ms
    for r in RODADAS:
        iv = []
        for t in dados[r]["tarefas"]:
            i = datetime.datetime.fromisoformat(t["inicio_utc"]).timestamp()
            iv.append((i, i + t["duracao_cliente_s"]))
        out[f"concorrencia_pico_{r}"] = pico_concorrencia(iv)

    # 1c: tokens e custo por chamada, por tarefa
    tok = {}
    for r, d in dados.items():
        ch = d["chamadas"]
        tok[r] = {
            "unidade": "chamada LLM; chamadas_por_tarefa é contagem por tarefa",
            "chamadas_n": len(ch),
            "entrada_p50_p95_max": [pct([c["entrada"] for c in ch], .5), pct([c["entrada"] for c in ch], .95), max(c["entrada"] for c in ch)],
            "saida_p50_p95_max": [pct([c["saida"] for c in ch], .5), pct([c["saida"] for c in ch], .95), max(c["saida"] for c in ch)],
            "cache_p50_p95_max": [pct([c["cache"] for c in ch], .5), pct([c["cache"] for c in ch], .95), max(c["cache"] for c in ch)],
            "raciocinio_soma": sum(c["raciocinio"] for c in ch),
            "custo_chamada_p50_p95_max": [pct([c["custo"] for c in ch if c["custo"] is not None], .5),
                                          pct([c["custo"] for c in ch if c["custo"] is not None], .95),
                                          max(c["custo"] for c in ch if c["custo"] is not None)],
            "chamadas_por_tarefa": [len([c for c in ch if c["ordem"] == o]) for o in sorted({c["ordem"] for c in ch})],
            "soma_entrada": sum(c["entrada"] for c in ch), "soma_saida": sum(c["saida"] for c in ch),
            "soma_cache": sum(c["cache"] for c in ch), "soma_custo_chamadas": round(sum(c["custo"] or 0 for c in ch), 8),
            "soma_custo_tarefas": round(sum((t.get("uso") or {}).get("custo", 0) for t in d["tarefas"]), 8),
            "tokens_saida_fracao_do_total": None,
        }
        tot = tok[r]["soma_entrada"] + tok[r]["soma_saida"]
        tok[r]["tokens_saida_fracao_do_total"] = round(tok[r]["soma_saida"] / tot, 4)
    out["tokens_e_custo"] = tok

    # 1d: relações
    rel = {}
    for r, d in dados.items():
        ch = d["chamadas"]
        rel.setdefault(r, {})
        rel[r]["llm_ms_x_saida_rho"] = round(spearman([c["ms"] for c in ch], [c["saida"] for c in ch]), 3)
        rel[r]["llm_ms_x_entrada_rho"] = round(spearman([c["ms"] for c in ch], [c["entrada"] for c in ch]), 3)
        rel[r]["llm_n"] = len(ch)
        bs = d["buscas"]
        rel[r]["buscas_n"] = len(bs)
        rel[r]["buscas_por_tarefa"] = [sum(1 for b in bs if b["ordem"] == o) for o in sorted({b["ordem"] for b in bs})]
        rel[r]["buscas_bateram_orcamento_500"] = sum(1 for b in bs if (b["examinados"] or 0) >= 500)
        rel[r]["buscas_interrompidas_flag"] = sum(1 for b in bs if b["interrompida"] is True)
        xs = [b["checks"] for b in bs if b["checks"]]
        ys = [b["auth_ms"] for b in bs if b["checks"]]
        rel[r]["auth_ms_x_checks_rho"] = round(spearman(xs, ys), 3) if len(xs) >= 3 else None
        rel[r]["auth_ms_por_check_reta"] = round(slope(xs, ys), 4) if len(xs) >= 2 else None
        cks = [m for b in bs for m in b["checks_ms"]]
        rel[r]["ms_por_check_p50_p95_max"] = [round(pct(cks, .5), 4), round(pct(cks, .95), 4), round(max(cks), 4)]
        res = [x for b in bs for x in b["resultados"]]
        rel[r]["checks_total"] = len(res)
        rel[r]["checks_negados"] = sum(1 for x in res if x == "negado")
        rel[r]["fracao_negados"] = round(rel[r]["checks_negados"] / len(res), 4) if res else None
    out["relacoes"] = rel

    # 1e: por tipo e diferença c1 x c5 por item
    por_tipo = {}
    for r, d in dados.items():
        for t in d["tarefas"]:
            por_tipo.setdefault(r, {}).setdefault(t["tipo"], []).append(t)
    tipos = {}
    for r in RODADAS:
        tipos[r] = {}
        for tipo, lista in por_tipo[r].items():
            cust = [(t.get("uso") or {}).get("custo", 0) for t in lista]
            cand = []
            for t in lista:
                cand.append(sum(b["examinados"] or 0 for b in dados[r]["buscas"] if b["ordem"] == t["ordem"]))
            tipos[r][tipo] = {"n": len(lista),
                              "duracao_p50_s": round(statistics.median([t["duracao_cliente_s"] for t in lista]), 3),
                              "custo_p50": round(statistics.median(cust), 8), "custo_soma": round(sum(cust), 8),
                              "candidatos_p50": statistics.median(cand), "candidatos_max": max(cand)}
    out["por_tipo"] = tipos
    diffs = []
    for t1 in dados["base-c1"]["tarefas"]:
        t5 = next(t for t in dados["base-c5"]["tarefas"] if t["ordem"] == t1["ordem"])
        c1 = sum(b["examinados"] or 0 for b in dados["base-c1"]["buscas"] if b["ordem"] == t1["ordem"])
        c5 = sum(b["examinados"] or 0 for b in dados["base-c5"]["buscas"] if b["ordem"] == t1["ordem"])
        b1 = (t1.get("metricas") or {}).get("buscas"); b5 = (t5.get("metricas") or {}).get("buscas")
        l1 = (t1.get("metricas") or {}).get("chamadas_modelo"); l5 = (t5.get("metricas") or {}).get("chamadas_modelo")
        diffs.append({"ordem": t1["ordem"], "tipo": t1["tipo"], "cand_c1": c1, "cand_c5": c5,
                      "buscas_c1": b1, "buscas_c5": b5, "llm_c1": l1, "llm_c5": l5,
                      "criterio": "mesma ordem no conjunto base; não comprova igualdade de filtros ou registros"})
    out["diferenca_c1_c5_por_item"] = diffs
    (RAIZ / "evidence/e7/analise.json").write_text(json.dumps(out, indent=1, ensure_ascii=False), encoding="utf-8")
    print(json.dumps({k: out[k] for k in ["base-c1", "base-c5", "concorrencia_pico_base-c1", "concorrencia_pico_base-c5"]}, indent=1, ensure_ascii=False))
    print(json.dumps(out["tokens_e_custo"], indent=1, ensure_ascii=False))
    print(json.dumps(out["relacoes"], indent=1, ensure_ascii=False))
    print(json.dumps(out["por_tipo"], indent=1, ensure_ascii=False))
    print(json.dumps([d for d in diffs if d["cand_c1"] != d["cand_c5"]], indent=1, ensure_ascii=False))


if __name__ == "__main__":
    main()
