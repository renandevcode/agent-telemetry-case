#!/usr/bin/env python3
"""Análise da E8 a partir de etapas.jsonl e tarefas.jsonl (sem chamada de modelo).

Uso: python3 -I carga/analise_e8.py  -> imprime o resumo e grava evidence/e8/analise.json.
Só números: nenhum texto de pergunta ou resposta é lido para a saída.

Comparação pareada: para cada nível de concorrência (c) e cada repetição (r), a tarefa de
mesma ordem em B1 e A2 forma um par, se as duas deram ok e têm a mesma sequência de buscas
(retornados, examinados). Diferença = A2 - B1. Intervalo de 95% por bootstrap sobre os pares
(Python padrão, semente fixa). Estimativa mecânica: Δ tokens de saída × 4,19 ms/token.
"""
import json
import pathlib
import random
import statistics

RAIZ = pathlib.Path(__file__).resolve().parent.parent
E8 = RAIZ / "evidence/e8"
MS_POR_TOKEN_SAIDA = 4.19 / 1000  # estimativa da E8 (hipótese), em segundos por token
RODADAS = {
    "B1": ["B1-c1-r1", "B1-c1-r2", "B1-c5-r1", "B1-c5-r2"],
    "A2": ["A2-c1-r1", "A2-c1-r2", "A2-c5-r1", "A2-c5-r2"],
}


def pct(valores, q):
    v = sorted(valores)
    if not v:
        return None
    return v[max(0, min(len(v) - 1, int(round(q * len(v) + 0.5)) - 1))]


def carregar(rodada):
    etapas = [json.loads(l) for l in (E8 / rodada / "etapas.jsonl").read_text(encoding="utf-8").splitlines()]
    tarefas = {x["ordem"]: x for x in (json.loads(l) for l in (E8 / rodada / "tarefas.jsonl").read_text(encoding="utf-8").splitlines())}
    return {x["ordem"]: x for x in etapas}, tarefas


def assinatura(x):
    return tuple((s["retornados"], s["examinados"]) for s in x.get("buscas", []))


def saida_da_tarefa(x):
    return sum(int(c["saida"]) for c in x.get("llm", []) if c.get("saida"))


def bootstrap_ic(valores, estatistica, reamostras=2000, semente=42):
    rnd = random.Random(semente)
    n = len(valores)
    medias = []
    for _ in range(reamostras):
        amostra = [valores[rnd.randrange(n)] for _ in range(n)]
        medias.append(estatistica(amostra))
    medias.sort()
    return round(medias[int(0.025 * reamostras)], 4), round(medias[int(0.975 * reamostras)], 4)


def resumo_variante(rodadas):
    stops = finais = truncadas = 0
    saida = entrada_nc = cache = 0
    custo = 0.0
    ms_llm, dur, status = [], [], {}
    for r in rodadas:
        etapas, tarefas = carregar(r)
        for ordem, t in tarefas.items():
            status[t["status"]] = status.get(t["status"], 0) + 1
            x = etapas.get(ordem)
            if t["status"] != "ok" or not x:
                continue
            dur.append(t["duracao_cliente_s"])
            for c in x.get("llm", []):
                ms_llm.append(float(c["ms"]))
                saida += int(c.get("saida") or 0)
                cache += int(c.get("cache") or 0)
                entrada_nc += int(c.get("entrada") or 0) - int(c.get("cache") or 0)
                custo += float(c.get("custo") or 0)
            if x.get("llm"):
                final = x["llm"][-1]
                finais += 1
                stops += final["finish_reason"] == "stop"
                truncadas += final.get("finish_reason") == "length" or final.get("saida") == "512"
    return {
        "rodadas": rodadas, "tarefas_por_status": status,
        "entrada_nao_cacheada": entrada_nc, "entrada_cacheada": cache, "saida": saida,
        "custo_usd_spans": round(custo, 8),
        "finais": finais, "finais_stop": stops, "finais_stop_fracao": round(stops / finais, 4) if finais else None,
        "finais_truncadas": truncadas,
        "llm_ms_p50": round(pct(ms_llm, .5), 1), "llm_ms_p95": round(pct(ms_llm, .95), 1),
        "tarefa_p50_s": round(pct(dur, .5), 3), "tarefa_p95_s": round(pct(dur, .95), 3),
    }


def pares(c):
    pares_out = []
    for rep in (1, 2):
        b_et, b_t = carregar(f"B1-c{c}-r{rep}")
        a_et, a_t = carregar(f"A2-c{c}-r{rep}")
        for ordem in sorted(set(b_t) & set(a_t)):
            if b_t[ordem]["status"] != "ok" or a_t[ordem]["status"] != "ok":
                continue
            if assinatura(b_et[ordem]) != assinatura(a_et[ordem]):
                continue
            pares_out.append({
                "rep": rep, "ordem": ordem,
                "d_dur": a_t[ordem]["duracao_cliente_s"] - b_t[ordem]["duracao_cliente_s"],
                "d_saida": saida_da_tarefa(a_et[ordem]) - saida_da_tarefa(b_et[ordem]),
            })
    return pares_out


def analise_pareada(c):
    P = pares(c)
    if not P:
        return {"pares": 0}
    dd = [p["d_dur"] for p in P]
    ds = [p["d_saida"] for p in P]
    mec = [s * MS_POR_TOKEN_SAIDA for s in ds]
    return {
        "pares": len(P),
        "d_dur_media_s": round(statistics.mean(dd), 4),
        "d_dur_media_ic95": bootstrap_ic(dd, statistics.mean),
        "d_dur_mediana_s": round(statistics.median(dd), 4),
        "d_dur_mediana_ic95": bootstrap_ic(dd, statistics.median),
        "d_saida_media_tokens": round(statistics.mean(ds), 1),
        "mecanica_media_s": round(statistics.mean(mec), 4),
        "mecanica_media_ic95": bootstrap_ic(mec, statistics.mean),
    }


def main():
    saida = {v: resumo_variante(r) for v, r in RODADAS.items()}
    saida["pareadas_c1"] = analise_pareada(1)
    saida["pareadas_c5"] = analise_pareada(5)
    (E8 / "analise.json").write_text(json.dumps(saida, indent=1, ensure_ascii=False), encoding="utf-8")
    print(json.dumps(saida, indent=1, ensure_ascii=False))


if __name__ == "__main__":
    main()
