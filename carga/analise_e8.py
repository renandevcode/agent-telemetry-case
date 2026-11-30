#!/usr/bin/env python3
"""Análise da E8 a partir de etapas.jsonl (sem chamada de modelo).

Uso: python3 -I carga/analise_e8.py -> grava evidence/e8/analise.json.
Por rodada: status, custo informado, tokens, chamadas, finish_reason da resposta final,
truncagem, latência p50/p95. Entre B1 e A2 do mesmo nível: pareamento por tarefa com a
mesma sequência de buscas (retornados e examinados, proxy dos argumentos).
"""
import json
import pathlib
import statistics

RAIZ = pathlib.Path(__file__).resolve().parent.parent
E8 = RAIZ / "evidence/e8"


def pct(v, q):
    v = sorted(v)
    return v[max(0, min(len(v) - 1, int(round(q * len(v) + 0.5)) - 1))]


def carregar(rodada):
    return [json.loads(l) for l in (E8 / rodada / "etapas.jsonl").read_text(encoding="utf-8").splitlines()]


def resumo(rodada):
    L = carregar(rodada)
    ok = [x for x in L if x["status"] == "ok" and not x.get("ausente")]
    chamadas = [c for x in L for c in x.get("llm", [])]
    finais = []
    for x in ok:
        if x.get("llm"):
            finais.append(x["llm"][-1])
    dur = [x["duracao_cliente_s"] for x in ok]
    fr = {}
    for c in finais:
        fr[c["finish_reason"]] = fr.get(c["finish_reason"], 0) + 1
    custo_span = sum(float(c["custo"]) for c in chamadas if c.get("custo"))
    return {
        "tarefas": len(L), "ok": len(ok),
        "status": {s: sum(1 for x in L if x["status"] == s) for s in sorted({x["status"] for x in L})},
        "chamadas_modelo": len(chamadas),
        "entrada_nao_cacheada": sum(int(c["entrada"]) - int(c["cache"]) for c in chamadas if c.get("entrada")),
        "entrada_cacheada": sum(int(c["cache"]) for c in chamadas if c.get("cache")),
        "saida": sum(int(c["saida"]) for c in chamadas if c.get("saida")),
        "custo_span_usd": round(custo_span, 8),
        "finish_reason_resposta_final": fr,
        "finais_stop_fracao": round(fr.get("stop", 0) / len(finais), 4) if finais else None,
        "finais_truncadas_512": sum(1 for c in finais if c.get("saida") == "512"),
        "duracao_cliente_p50_s": round(statistics.median(dur), 3) if dur else None,
        "duracao_cliente_p95_s": round(pct(dur, .95), 3) if dur else None,
        "duracao_cliente_max_s": round(max(dur), 3) if dur else None,
    }


def pareadas(a, b):
    A = {x["ordem"]: x for x in carregar(a) if x["status"] == "ok" and not x.get("ausente")}
    B = {x["ordem"]: x for x in carregar(b) if x["status"] == "ok" and not x.get("ausente")}
    comuns = sorted(set(A) & set(B))
    iguais = []
    for o in comuns:
        sa = [(s["retornados"], s["examinados"]) for s in A[o]["buscas"]]
        sb = [(s["retornados"], s["examinados"]) for s in B[o]["buscas"]]
        if sa == sb:
            iguais.append(o)
    def soma(xs, campo):
        return sum(int(c[campo]) for o in xs for c in (A[o] if False else {}).get("llm", [])) if False else None
    def tot(rod, ordens, campo):
        L = {x["ordem"]: x for x in carregar(rod)}
        return sum(int(c[campo]) for o in ordens for c in L[o].get("llm", []) if c.get(campo))
    return {"comuns": len(comuns), "mesma_sequencia_buscas": len(iguais), "ordens_iguais": iguais,
            "saida_a": tot(a, iguais, "saida"), "saida_b": tot(b, iguais, "saida"),
            "entrada_nc_a": sum(int(c["entrada"]) - int(c["cache"]) for o in iguais for c in {x["ordem"]: x for x in carregar(a)}[o].get("llm", [])),
            "entrada_nc_b": sum(int(c["entrada"]) - int(c["cache"]) for o in iguais for c in {x["ordem"]: x for x in carregar(b)}[o].get("llm", []))}


def main():
    rodadas = [p.name for p in sorted(E8.glob("*-c*-r*")) if (p / "etapas.jsonl").exists()]
    out = {"rodadas": {r: resumo(r) for r in rodadas}}
    out["pareadas"] = {"B1-c5-r1 x A2-c5-r1": pareadas("B1-c5-r1", "A2-c5-r1")}
    (E8 / "analise.json").write_text(json.dumps(out, indent=1, ensure_ascii=False), encoding="utf-8")
    for r, v in out["rodadas"].items():
        print(r, {k: v[k] for k in ["ok", "status", "chamadas_modelo", "saida", "entrada_nao_cacheada", "entrada_cacheada", "custo_span_usd", "finais_stop_fracao", "finais_truncadas_512", "duracao_cliente_p50_s", "duracao_cliente_p95_s"]})
    print(out["pareadas"])


if __name__ == "__main__":
    main()
