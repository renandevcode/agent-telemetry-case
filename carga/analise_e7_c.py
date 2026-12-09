#!/usr/bin/env python3
"""E7 (complemento 2): regressão de duração, classificação tool_call x resposta final, cache por
posição na tarefa, e cenário da candidata A2 (resposta curta). Só lê evidence/e6; sem chamada de modelo.

Uso: python3 -I carga/analise_e7_c.py  -> grava evidence/e7/analise_c.json
"""
import json
import math
import pathlib
import statistics

RAIZ = pathlib.Path(__file__).resolve().parent.parent
E6 = RAIZ / "evidence/e6"
PRECO = {"nao": 1.5e-7, "cac": 1.5e-8, "sai": 6e-7}  # derivado por ajuste exato em analise_e7_b.py


def atributos(span):
    return {a["key"]: list(a["value"].values())[0] for a in span.get("attributes", [])}


def chamadas():
    out = []
    for rod in ["base-c1", "base-c5"]:
        tarefas = [json.loads(l) for l in (E6 / rod / "tarefas.jsonl").read_text(encoding="utf-8").splitlines()]
        for t in tarefas:
            d = json.loads((E6 / rod / f"traces/{t['trace_id']}.json").read_text(encoding="utf-8"))
            eventos = []
            for rs in d["batches"]:
                for ss in rs["scopeSpans"]:
                    for s in ss["spans"]:
                        if s["name"] in ("llm.call", "tool.search_records"):
                            eventos.append((int(s["startTimeUnixNano"]), s))
            eventos.sort(key=lambda e: e[0])
            llm = [s for _, s in eventos if s["name"] == "llm.call"]
            n_busca = sum(1 for _, s in eventos if s["name"] == "tool.search_records")
            pos = 0
            for i, (ini, s) in enumerate(eventos):
                if s["name"] != "llm.call":
                    continue
                at = atributos(s)
                ent, cac = int(at["llm.tokens_entrada"]), int(at["llm.tokens_cache"])
                sai = int(at["llm.tokens_saida"])
                ms = (int(s["endTimeUnixNano"]) - int(s["startTimeUnixNano"])) / 1e6
                tem_busca_depois = any(x["name"] == "tool.search_records" for _, x in eventos[i + 1:])
                out.append({"rodada": rod, "ordem": t["ordem"], "primeira_da_tarefa": pos == 0,
                            "ent": ent, "cac": cac, "nao": ent - cac, "sai": sai, "ms": ms,
                            "custo": float(at["llm.custo"]), "tool_call": tem_busca_depois,
                            "atingiu_teto": sai >= 512, "finish_reason": at.get("llm.finish_reason")})
                pos += 1
    return out


def ols(X, y):
    """Mínimos quadrados com intercepto: retorna coeficientes [intercepto, b1, ...] e R²."""
    Xa = [[1.0] + list(r) for r in X]
    k = len(Xa[0])
    A = [[sum(Xa[r][i] * Xa[r][j] for r in range(len(Xa))) for j in range(k)] for i in range(k)]
    b = [sum(Xa[r][i] * y[r] for r in range(len(Xa))) for i in range(k)]
    M = [A[i] + [b[i]] for i in range(k)]
    for i in range(k):
        p = M[i][i]
        M[i] = [v / p for v in M[i]]
        for j in range(k):
            if j != i:
                f = M[j][i]
                M[j] = [M[j][c] - f * M[i][c] for c in range(k + 1)]
    beta = [M[i][k] for i in range(k)]
    pred = [sum(beta[i] * Xa[r][i] for i in range(k)) for r in range(len(Xa))]
    my = statistics.mean(y)
    ss_res = sum((y[r] - pred[r]) ** 2 for r in range(len(y)))
    ss_tot = sum((v - my) ** 2 for v in y)
    return beta, 1 - ss_res / ss_tot


def regressao(cs):
    y = [c["ms"] for c in cs]
    r = {"n": len(cs)}
    beta, r2 = ols([[c["sai"]] for c in cs], y)
    r["so_saida"] = {"ms_por_token_saida": round(beta[1], 3), "intercepto_ms": round(beta[0], 1), "R2": round(r2, 4)}
    beta, r2 = ols([[c["ent"]] for c in cs], y)
    r["so_entrada"] = {"ms_por_token_entrada": round(beta[1], 4), "intercepto_ms": round(beta[0], 1), "R2": round(r2, 4)}
    beta, r2 = ols([[c["sai"], c["ent"]] for c in cs], y)
    r["saida_e_entrada"] = {"ms_por_token_saida": round(beta[1], 3), "ms_por_token_entrada": round(beta[2], 4),
                            "intercepto_ms": round(beta[0], 1), "R2": round(r2, 4)}
    return r


def pct(valores, q):
    """p50 = mediana convencional; demais quantis = posto mais próximo (ceil(q*n))."""
    v = sorted(valores)
    if not v:
        return None
    if q == .5:
        return statistics.median(v)
    return v[max(0, min(len(v) - 1, math.ceil(q * len(v)) - 1))]



def main():
    cs = chamadas()
    out = {"n_chamadas": len(cs), "metodos": {"p50": "mediana convencional", "p95": "posto mais próximo: ceil(0.95*n)"},
           "classificacao_chamada": "heurística: existe tool.search_records posterior à chamada; não é finish_reason",
           "truncamento_confirmado": None, "finish_reason_ausente_chamadas": sum(c["finish_reason"] is None for c in cs)}
    out["regressao_todas"] = regressao(cs)
    out["regressao_so_tool_call"] = regressao([c for c in cs if c["tool_call"]])
    out["regressao_so_resposta_final"] = regressao([c for c in cs if not c["tool_call"]])

    # Custo de saída calculado pelos tokens; a regressão não identifica tempo causal de escrita.
    tipos = {"tool_call": [c for c in cs if c["tool_call"]], "resposta_final": [c for c in cs if not c["tool_call"]]}
    out["composicao"] = {}
    for nome, sub in tipos.items():
        ms_total = sum(c["ms"] for c in sub)
        custo_total = sum(c["custo"] for c in sub)
        out["composicao"][nome] = {
            "n": len(sub), "ms_total": round(ms_total, 1), "ms_medio": round(ms_total / len(sub), 1),
            "saida_media": round(statistics.mean(c["sai"] for c in sub), 1),
            "entrada_media": round(statistics.mean(c["ent"] for c in sub), 1),
            "custo_total": round(custo_total, 8),
            "custo_saida_fracao": round(sum(c["sai"] * PRECO["sai"] for c in sub) / custo_total, 4),
            "atingiram_teto_512": sum(1 for c in sub if c["atingiu_teto"]),
        }
    fin = tipos["resposta_final"]
    out["resposta_final_atingiu_teto_fracao"] = round(sum(1 for c in fin if c["atingiu_teto"]) / len(fin), 4)

    # Cache por posição: cache na primeira chamada da tarefa, comparado com a entrada
    primeiras = {}
    for c in cs:
        if c["primeira_da_tarefa"]:
            primeiras.setdefault(c["rodada"], []).append(c)
    out["cache_primeira_chamada"] = {}
    for rod, lista in primeiras.items():
        out["cache_primeira_chamada"][rod] = {
            "n": len(lista),
            "entrada_mediana": statistics.median(c["ent"] for c in lista),
            "cache_mediana": statistics.median(c["cac"] for c in lista),
            "cache_igual_prefixo_fixo_384_ou_368": sum(1 for c in lista if c["cac"] in (368, 384)),
            "cache_maior_que_nao_cacheado": sum(1 for c in lista if c["cac"] > c["nao"]),
        }
    # Mesma pergunta nas duas rodadas (mesmo ordem): o cache da primeira chamada do c=5 cobre o prompt todo?
    por_ordem = {}
    for c in primeiras.get("base-c5", []):
        por_ordem[c["ordem"]] = {"c5_ent": c["ent"], "c5_cac": c["cac"]}
    for c in primeiras.get("base-c1", []):
        por_ordem.setdefault(c["ordem"], {}).update({"c1_ent": c["ent"], "c1_cac": c["cac"]})
    out["cache_primeira_por_pergunta"] = {
        "tarefas_com_mesma_entrada_nas_duas_rodadas": sum(1 for v in por_ordem.values() if v.get("c1_ent") == v.get("c5_ent")),
        "de": len(por_ordem),
        "cache_c5_maior_que_c1_em": sum(1 for v in por_ordem.values() if v.get("c5_cac", 0) > v.get("c1_cac", 0)),
        "cache_c5_igual_c1_em": sum(1 for v in por_ordem.values() if v.get("c5_cac") == v.get("c1_cac")),
        "amostra": {str(k): v for k, v in sorted(por_ordem.items())[:5]},
    }

    # Cache por posição: primeira chamada da tarefa x demais chamadas, por rodada
    out["cache_por_posicao"] = {}
    for rod in ["base-c1", "base-c5"]:
        for nome, sel in [("primeira", lambda x: x["primeira_da_tarefa"]), ("demais", lambda x: not x["primeira_da_tarefa"])]:
            sub = [x for x in cs if x["rodada"] == rod and sel(x)]
            ent = sum(x["ent"] for x in sub)
            cac = sum(x["cac"] for x in sub)
            out["cache_por_posicao"][f"{rod}_{nome}"] = {"n": len(sub), "entrada_total": ent,
                                                         "cache_total": cac,
                                                         "cache_sobre_entrada": round(cac / ent, 4)}

    # Candidata A2: cenário a partir das respostas abaixo do teto, sem finish_reason histórico.
    finais_abaixo_teto = sorted(c["sai"] for c in fin if not c["atingiu_teto"])
    no_teto = [c for c in fin if c["atingiu_teto"]]
    out["a2_cenario"] = {
        "respostas_finais_abaixo_teto_n": len(finais_abaixo_teto),
        "saida_p50": pct(finais_abaixo_teto, .5), "saida_p95": pct(finais_abaixo_teto, .95),
        "saida_max": max(finais_abaixo_teto),
        "atingiram_teto_n": len(no_teto),
        "ms_por_token_saida_regressao": regressao(cs)["so_saida"]["ms_por_token_saida"],
        "nota": "Estimativa, NÃO medida: supõe que as chamadas no teto, com resposta curta, ficariam no tamanho "
                "das finais abaixo do teto (mediana). E6 não guardou finish_reason: atingir 512 tokens não comprova truncamento. Só experimento real confirma.",
    }
    (RAIZ / "evidence/e7/analise_c.json").write_text(json.dumps(out, indent=1, ensure_ascii=False), encoding="utf-8")
    print(json.dumps(out, indent=1, ensure_ascii=False))


if __name__ == "__main__":
    main()
