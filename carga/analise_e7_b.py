#!/usr/bin/env python3
"""E7 (complemento): tokens e custo, comparação por contagens/chaves, ordem das rodadas.

Uso: python3 -I carga/analise_e7_b.py  -> grava evidence/e7/analise_b.json. Sem chamada de modelo.
"""
import json
import pathlib

RAIZ = pathlib.Path(__file__).resolve().parent.parent
E6 = RAIZ / "evidence/e6"


def spans(trace):
    out = []
    for rs in trace["batches"]:
        for ss in rs["scopeSpans"]:
            for s in ss["spans"]:
                out.append((int(s["startTimeUnixNano"]), s["name"], {a["key"]: list(a["value"].values())[0] for a in s.get("attributes", [])}))
    # A ordem dos batches do Tempo não é a ordem de execução dos spans.
    return [(nome, at) for _, nome, at in sorted(out, key=lambda x: x[0])]


def rodada(rod):
    tar = {json.loads(l)["trace_id"]: json.loads(l) for l in (E6 / rod / "tarefas.jsonl").read_text(encoding="utf-8").splitlines()}
    chamadas, assinaturas = [], {}
    for tid, t in tar.items():
        sp = spans(json.loads((E6 / rod / f"traces/{tid}.json").read_text(encoding="utf-8")))
        sig = []
        for nome, at in sp:
            if nome == "llm.call":
                ent, cac, sai = int(at["llm.tokens_entrada"]), int(at["llm.tokens_cache"]), int(at["llm.tokens_saida"])
                chamadas.append({"ordem": t["ordem"], "nao": ent - cac, "cac": cac, "sai": sai, "custo": float(at["llm.custo"])})
            if nome == "busca.registros":
                sig.append(("contagens", int(at["busca.retornados"]), int(at["busca.examinados"])))
            if nome == "tool.search_records":
                sig.append(("filtros", str(at.get("tool.filters", ""))))
        # Chaves não são valores de filtros; contagens não são identidades de registros.
        assinaturas[t["ordem"]] = sig
    return sorted(tar.values(), key=lambda t: t["ordem"]), chamadas, assinaturas


def ajuste(c):
    # custo = p_nao*nao + p_cac*cac + p_sai*sai, por mínimos quadrados (equações normais 3x3).
    X = [[x["nao"], x["cac"], x["sai"]] for x in c]
    y = [x["custo"] for x in c]
    A = [[sum(X[k][i] * X[k][j] for k in range(len(X))) for j in range(3)] for i in range(3)]
    b = [sum(X[k][i] * y[k] for k in range(len(X))) for i in range(3)]
    # eliminação de Gauss
    M = [A[i] + [b[i]] for i in range(3)]
    for i in range(3):
        p = M[i][i]
        M[i] = [v / p for v in M[i]]
        for j in range(3):
            if j != i:
                f = M[j][i]
                M[j] = [M[j][k] - f * M[i][k] for k in range(4)]
    p = [M[i][3] for i in range(3)]
    resid = max(abs(sum(p[i] * X[k][i] for i in range(3)) - y[k]) for k in range(len(X)))
    return p, resid


def main():
    out = {"metodo": "somas por chamada LLM; preços derivados por mínimos quadrados, não nova tabela de preços; assinatura descritiva de contagens e nomes de chaves"}
    dados = {r: rodada(r) for r in ["base-c1", "base-c5"]}
    todas = []
    for r, (tar, ch, _) in dados.items():
        todas += ch
        nao = sum(x["nao"] for x in ch); cac = sum(x["cac"] for x in ch); sai = sum(x["sai"] for x in ch)
        out[r] = {"chamadas": len(ch), "entrada_nao_cacheada": nao, "entrada_cacheada": cac,
                  "saida": sai, "fracao_cache_na_entrada": round(cac / (nao + cac), 4),
                  "custo_soma": round(sum(x["custo"] for x in ch), 8)}
    p, resid = ajuste(todas)
    out["preco_por_token_derivado_por_ajuste_USD"] = {"nao_cacheada": p[0], "cacheada": p[1], "saida": p[2],
                                                      "residuo_max_USD": resid, "chamadas": len(todas)}
    # ordem de execução: cache por posição na rodada (c=1 é sequencial, então ordem == ordem de execução)
    for r, (tar, ch, _) in dados.items():
        ordens = sorted({x["ordem"] for x in ch})
        meio = len(ordens) // 2
        def frac(conj):
            sel = [x for x in ch if x["ordem"] in conj]
            n = sum(x["nao"] for x in sel); c = sum(x["cac"] for x in sel)
            return round(c / (n + c), 4) if n + c else None
        out[r]["fracao_cache_primeira_metade"] = frac(set(ordens[:meio]))
        out[r]["fracao_cache_segunda_metade"] = frac(set(ordens[meio:]))
    # ordem 23: uma chamada por linha
    for r, (tar, ch, _) in dados.items():
        out[r]["ordem_23_chamadas"] = [{"nao": x["nao"], "cac": x["cac"], "sai": x["sai"], "custo": x["custo"]}
                                       for x in ch if x["ordem"] == 23]
    # Comparação descritiva: contagens e nomes de chaves, sem valores de argumentos.
    t1, _, s1 = dados["base-c1"]
    _, _, s5 = dados["base-c5"]
    pares, nao_pares = [], []
    for o in sorted(s1):
        a = [x for x in s1[o] if x[0] == "contagens"]
        b = [x for x in s5[o] if x[0] == "contagens"]
        fa = [x for x in s1[o] if x[0] == "filtros"]
        fb = [x for x in s5[o] if x[0] == "filtros"]
        if a == b and fa == fb:
            pares.append(o)
        else:
            nao_pares.append({"ordem": o, "c1": s1[o], "c5": s5[o]})
    out["pareamento_por_contagens_e_chaves"] = {
                                        "limite": "mesmas contagens retornados/examinados e nomes das chaves; não comprova valores de filtros, cursores ou IDs de registros iguais",
                                        "pares_assinatura_igual": pares, "n_iguais": len(pares),
                                        "n_diferentes": len(nao_pares), "diferentes": nao_pares}
    (RAIZ / "evidence/e7/analise_b.json").write_text(json.dumps(out, indent=1, ensure_ascii=False), encoding="utf-8")
    print(json.dumps({k: v for k, v in out.items() if k != "pareamento_por_contagens_e_chaves"}, indent=1, ensure_ascii=False))
    print("pares_iguais", len(pares), "diferentes", len(nao_pares), [d["ordem"] for d in nao_pares])


if __name__ == "__main__":
    main()
