#!/usr/bin/env python3
"""Análise da E8 a partir de etapas.jsonl e tarefas.jsonl (sem chamada de modelo).

Uso: python3 -I carga/analise_e8.py  -> imprime o resumo e grava evidence/e8/analise.json.
Só números: nenhum texto de pergunta ou resposta é lido para a saída.

Comparação pareada: para cada nível de concorrência (c) e cada repetição (r), a tarefa de
mesma ordem em B1 e A2 forma um par, se as duas deram ok e têm a mesma sequência de
contagens (retornados, examinados). Isso não comprova filtros, cursores ou registros iguais. Diferença = A2 - B1. Intervalo de 95% por bootstrap sobre os pares
(Python padrão, semente fixa). Estimativa mecânica: Δ tokens de saída × 4,19 ms/token.
"""
import json
import math
import pathlib
import random
import runpy
import statistics

RAIZ = pathlib.Path(__file__).resolve().parent.parent
E8 = RAIZ / "evidence/e8"
MS_POR_TOKEN_SAIDA = 4.19 / 1000  # estimativa da E8 (hipótese), em segundos por token
RODADAS = {
    "B1": ["B1-c1-r1", "B1-c1-r2", "B1-c5-r1", "B1-c5-r2"],
    "A2": ["A2-c1-r1", "A2-c1-r2", "A2-c5-r1", "A2-c5-r2"],
}


def pct(valores, q):
    """p50 = mediana convencional; demais quantis = posto mais próximo (ceil(q*n))."""
    v = sorted(valores)
    if not v:
        return None
    if q == .5:
        return statistics.median(v)
    return v[max(0, min(len(v) - 1, math.ceil(q * len(v)) - 1))]



def carregar(rodada):
    etapas = [json.loads(l) for l in (E8 / rodada / "etapas.jsonl").read_text(encoding="utf-8").splitlines()]
    tarefas = [json.loads(l) for l in (E8 / rodada / "tarefas.jsonl").read_text(encoding="utf-8").splitlines()]
    por_etapa = {x["ordem"]: x for x in etapas}
    por_tarefa = {x["ordem"]: x for x in tarefas}
    if len(por_etapa) != len(etapas) or len(por_tarefa) != len(tarefas):
        raise ValueError(f"{rodada}: ordem duplicada nas evidências")
    if por_etapa.keys() != por_tarefa.keys():
        raise ValueError(f"{rodada}: tarefas e etapas sem correspondência")
    for ordem, t in por_tarefa.items():
        x = por_etapa[ordem]
        if x.get("trace_id") != t.get("trace_id") or x.get("status") != t.get("status"):
            raise ValueError(f"{rodada}: trace ou status divergente na tarefa {ordem}")
        if t["status"] == "ok" and not x.get("llm"):
            raise ValueError(f"{rodada}: tarefa {ordem} sem chamadas medidas")
    return por_etapa, por_tarefa


def numero(chamada, campo, conversor=int):
    # Dado ausente não é consumo zero. Interrompe antes de publicar um agregado parcial.
    valor = chamada.get(campo)
    if valor is None:
        raise ValueError(f"campo de uso indisponível: {campo}")
    valor = conversor(valor)
    if not math.isfinite(valor) or valor < 0:
        raise ValueError(f"campo de uso inválido: {campo}")
    return valor


def assinatura(x):
    if "buscas" not in x:
        return None
    for busca in x["buscas"]:
        if any(not isinstance(busca.get(k), int) or isinstance(busca[k], bool) or busca[k] < 0
               for k in ("retornados", "examinados")):
            return None
    return tuple((s["retornados"], s["examinados"]) for s in x["buscas"])


def saida_da_tarefa(x):
    return sum(numero(c, "saida") for c in x["llm"])


def bootstrap_ic(valores, estatistica, reamostras=2000, semente=42):
    if not valores:
        return None
    rnd = random.Random(semente)
    n = len(valores)
    medias = []
    for _ in range(reamostras):
        amostra = [valores[rnd.randrange(n)] for _ in range(n)]
        medias.append(estatistica(amostra))
    medias.sort()
    return round(pct(medias, .025), 9), round(pct(medias, .975), 9)


def arredondar(valor, casas):
    return round(valor, casas) if valor is not None else None


def consumo_conhecido(chamadas):
    """Soma cada campo disponível; nunca transforma uma chamada sem usage em custo zero."""
    campos = ("entrada", "cache", "saida", "custo")
    soma = {k: 0 for k in campos}
    ausentes = {k: 0 for k in campos}
    for chamada in chamadas:
        for k in campos:
            if chamada.get(k) is None:
                ausentes[k] += 1
            else:
                soma[k] += numero(chamada, k, float if k == "custo" else int)
    return {"chamadas": len(chamadas), "soma_conhecida": {k: round(v, 8) for k, v in soma.items()},
            "chamadas_sem_campo": ausentes, "completo": not any(ausentes.values()),
            "nota": "somas parciais quando houver campo ausente; não representam consumo total"}


def resumo_variante(rodadas):
    stops = finais = truncadas = 0
    saida = entrada_nc = cache = 0
    custo = 0.0
    ms_llm, dur, dur_todas, status = [], [], [], {}
    todas_chamadas, chamadas_falhas = [], []
    chamadas_finais = {}
    for r in rodadas:
        etapas, tarefas = carregar(r)
        for ordem, t in tarefas.items():
            status[t["status"]] = status.get(t["status"], 0) + 1
            dur_todas.append(t["duracao_cliente_s"])
            x = etapas[ordem]
            todas_chamadas.extend(x.get("llm", []))
            if t["status"] != "ok":
                chamadas_falhas.extend(x.get("llm", []))
                continue
            dur.append(t["duracao_cliente_s"])
            for c in x["llm"]:
                ms_llm.append(numero(c, "ms", float))
                saida += numero(c, "saida")
                cache_chamada = numero(c, "cache")
                entrada_chamada = numero(c, "entrada")
                if cache_chamada > entrada_chamada:
                    raise ValueError("tokens de cache excedem os tokens de entrada")
                cache += cache_chamada
                entrada_nc += entrada_chamada - cache_chamada
                custo += numero(c, "custo", float)
            final = x["llm"][-1]
            finais += 1
            motivo = final.get("finish_reason") or "indisponivel"
            chamadas_finais[motivo] = chamadas_finais.get(motivo, 0) + 1
            stops += motivo == "stop"
            truncadas += motivo == "length"
    return {
        "rodadas": rodadas, "tarefas_por_status": status,
        "tarefas_total": len(dur_todas), "tarefas_ok": len(dur), "tarefas_falhas": len(dur_todas) - len(dur),
        "excluidas_estatisticas_sucesso": len(dur_todas) - len(dur),
        "coorte": "latências/tokens/custo principais: somente tarefas ok; duração LLM por chamada, duração cliente por tarefa",
        "chamadas_llm_tarefas_ok": len(ms_llm),
        "entrada_nao_cacheada": entrada_nc, "entrada_cacheada": cache, "saida": saida,
        "custo_usd_spans": round(custo, 8),
        "consumo_todas_tarefas": consumo_conhecido(todas_chamadas),
        "consumo_falhas": consumo_conhecido(chamadas_falhas),
        "finais": finais, "finais_por_finish_reason": chamadas_finais,
        "finais_stop": stops, "finais_stop_fracao": round(stops / finais, 4) if finais else None,
        "finais_truncadas": truncadas,
        "llm_ms_p50": arredondar(pct(ms_llm, .5), 1), "llm_ms_p95": arredondar(pct(ms_llm, .95), 1),
        "tarefa_p50_s": arredondar(pct(dur, .5), 3), "tarefa_p95_s": arredondar(pct(dur, .95), 3),
        "todas_tarefas_p50_s": arredondar(pct(dur_todas, .5), 3),
        "todas_tarefas_p95_s": arredondar(pct(dur_todas, .95), 3),
    }


def selecionar_pares(c):
    selecionados, excluidos = [], []
    for rep in (1, 2):
        b_et, b_t = carregar(f"B1-c{c}-r{rep}")
        a_et, a_t = carregar(f"A2-c{c}-r{rep}")
        for ordem in sorted(set(b_t) | set(a_t)):
            motivo = None
            if ordem not in b_t or ordem not in a_t:
                motivo = "tarefa_ausente_em_um_lado"
            elif b_t[ordem]["status"] != "ok" or a_t[ordem]["status"] != "ok":
                motivo = "falha_em_um_lado"
            elif any(b_t[ordem].get(k) != a_t[ordem].get(k) for k in ("tipo", "equipe", "usuario_hash")):
                motivo = "tipo_ou_usuario_divergente"
            else:
                b_sig, a_sig = assinatura(b_et[ordem]), assinatura(a_et[ordem])
                if b_sig is None or a_sig is None:
                    motivo = "assinatura_indisponivel"
                elif b_sig != a_sig:
                    motivo = "contagens_divergentes"
            item = {"rep": rep, "ordem": ordem}
            if motivo:
                excluidos.append(dict(item, motivo=motivo))
            else:
                selecionados.append(item)
    return selecionados, excluidos


def pares(c):
    selecionados, _ = selecionar_pares(c)
    pares_out = []
    for item in selecionados:
        rep, ordem = item["rep"], item["ordem"]
        b_et, b_t = carregar(f"B1-c{c}-r{rep}")
        a_et, a_t = carregar(f"A2-c{c}-r{rep}")
        pares_out.append(dict(item,
            d_dur=a_t[ordem]["duracao_cliente_s"] - b_t[ordem]["duracao_cliente_s"],
            d_saida=saida_da_tarefa(a_et[ordem]) - saida_da_tarefa(b_et[ordem])))
    return pares_out


def analise_pareada(c):
    P = pares(c)
    _, excluidos = selecionar_pares(c)
    selecao = {"candidatos_a_par": len(P) + len(excluidos), "pares": len(P),
               "excluidos": len(excluidos), "exclusoes": excluidos,
               "criterio": "mesma repetição/ordem/tipo/usuário, duas tarefas ok, mesma sequência de contagens retornados/examinados",
               "limite": "não comprova valores dos filtros, cursores, IDs ou conteúdo dos registros iguais"}
    if not P:
        return selecao
    dd = [p["d_dur"] for p in P]
    ds = [p["d_saida"] for p in P]
    mec = [s * MS_POR_TOKEN_SAIDA for s in ds]
    return {
        **selecao,
        "d_dur_media_s": round(statistics.mean(dd), 4),
        "d_dur_media_ic95": bootstrap_ic(dd, statistics.mean),
        "d_dur_mediana_s": round(statistics.median(dd), 4),
        "d_dur_mediana_ic95": bootstrap_ic(dd, statistics.median),
        "d_saida_media_tokens": round(statistics.mean(ds), 1),
        "mecanica_media_s": round(statistics.mean(mec), 4),
        "mecanica_media_ic95": bootstrap_ic(mec, statistics.mean),
    }


# Preços para tokens equivalentes, sem desconto de cache (entrada total e saída).
PRECO_ENTRADA_POR_MILHAO = 0.15
PRECO_SAIDA_POR_MILHAO = 0.60


def entrada_saida_da_tarefa(x):
    entrada = sum(numero(c, "entrada") for c in x["llm"])
    saida = saida_da_tarefa(x)
    return entrada, saida


def custo_equivalente_pareado(c):
    """Pares B1 x A2 (mesmo critério de analise_pareada). Tokens equivalentes sem cache."""
    linhas = []
    selecionados, _ = selecionar_pares(c)
    for item in selecionados:
        rep, ordem = item["rep"], item["ordem"]
        b_et, _ = carregar(f"B1-c{c}-r{rep}")
        a_et, _ = carregar(f"A2-c{c}-r{rep}")
        eb, sb = entrada_saida_da_tarefa(b_et[ordem])
        ea, sa = entrada_saida_da_tarefa(a_et[ordem])
        usd = lambda e, s_: e * PRECO_ENTRADA_POR_MILHAO / 1e6 + s_ * PRECO_SAIDA_POR_MILHAO / 1e6
        linhas.append({"d_entrada": ea - eb, "d_saida": sa - sb, "d_eq_usd": usd(ea, sa) - usd(eb, sb),
                       "b_entrada": eb, "b_eq_usd": usd(eb, sb), "a_eq_usd": usd(ea, sa)})
    if not linhas:
        return {"pares": 0}
    de = [l["d_eq_usd"] for l in linhas]
    return {
        "pares": len(linhas),
        "coorte": "tarefas_ok_com_mesma_sequencia_de_contagens_retornados_examinados",
        # Mesmo denominador do custo: só os pares válidos, sem tratar falha como zero.
        "entrada_total_media_b1": round(statistics.mean(l["b_entrada"] for l in linhas), 1),
        "d_entrada_media_tokens": round(statistics.mean(l["d_entrada"] for l in linhas), 1),
        "d_saida_media_tokens": round(statistics.mean(l["d_saida"] for l in linhas), 1),
        "d_eq_usd_media_por_tarefa": round(statistics.mean(de), 7),
        "d_eq_usd_ic95": bootstrap_ic(de, statistics.mean),
        "b1_eq_usd_media_por_tarefa": round(statistics.mean(l["b_eq_usd"] for l in linhas), 7),
        "a2_eq_usd_media_por_tarefa": round(statistics.mean(l["a_eq_usd"] for l in linhas), 7),
    }


def main():
    tabela = runpy.run_path(str(RAIZ / "carga/tabela.py"))
    saida = {v: resumo_variante(r) for v, r in RODADAS.items()}
    saida["metodos"] = dict(tabela["METODOS"],
        ic95="bootstrap percentil sobre pares de tarefas: 2000 reamostras, semente 42, limites por posto mais próximo; repetições da mesma pergunta não modeladas como clusters",
        mecanica="estimativa por regressão histórica: delta saída * 4.19 ms/token; não é efeito causal medido",
        custo_equivalente="estimativa sem cache: entrada US$0.15/M e saída US$0.60/M; não é cobrança observada")
    saida["composicao_conjuntos"] = tabela["composicao_conjuntos"]()
    saida["por_concorrencia"] = {f"c{c}": {
        v: resumo_variante([r for r in rodadas if f"-c{c}-" in r])
        for v, rodadas in RODADAS.items()} for c in (1, 5)}
    principais = {r for rodadas in RODADAS.values() for r in rodadas}
    saida["rodadas_fora_comparacao"] = {
        p.name: {"motivo": "rodada substituída após falha de saldo" if "saldo-falhou" in p.name else "variante A3, fora do contraste B1/A2",
                 "resumo": resumo_variante([p.name])}
        for p in sorted(E8.iterdir()) if p.is_dir() and (p / "tarefas.jsonl").exists() and p.name not in principais}
    saida["pareadas_c1"] = analise_pareada(1)
    saida["pareadas_c5"] = analise_pareada(5)
    saida["custo_equivalente_c1"] = custo_equivalente_pareado(1)
    saida["custo_equivalente_c5"] = custo_equivalente_pareado(5)
    (E8 / "analise.json").write_text(json.dumps(saida, indent=1, ensure_ascii=False), encoding="utf-8")
    print(json.dumps(saida, indent=1, ensure_ascii=False))


if __name__ == "__main__":
    main()
