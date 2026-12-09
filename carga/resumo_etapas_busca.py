#!/usr/bin/env python3
"""Agrega as etapas da carga direta (E7) por nível, a partir de etapas.jsonl. Sem Tempo.

Uso: python3 -I carga/resumo_etapas_busca.py -> grava evidence/e7/carga-busca/resumo_etapas.json
"""
import json
import math
import pathlib
import runpy
import statistics

RAIZ = pathlib.Path(__file__).resolve().parent.parent
PASTA = RAIZ / "evidence/e7/carga-busca"


def pct(valores, q):
    """p50 = mediana convencional; demais quantis = posto mais próximo (ceil(q*n))."""
    v = sorted(valores)
    if not v:
        return None
    if q == .5:
        return statistics.median(v)
    return v[max(0, min(len(v) - 1, math.ceil(q * len(v)) - 1))]



def resumir_linhas(linhas):
    ok = [x for x in linhas if not x.get("ausente")]
    com_pedido = [x for x in ok if x.get("pedido_ms") is not None]
    ped = [x["pedido_ms"] for x in com_pedido]
    checks = [c for x in ok for c in x["checks_ms"]]
    db_medias, db_somas, db_n, db_total, db_amostras = {}, {}, {}, {}, {}
    for x in ok:
        for op, ms in x["db_ms"].items():
            n = x["db_contagem"][op]
            if n <= 0:
                raise ValueError("duração de banco sem contagem positiva")
            db_medias.setdefault(op, []).append(ms / n)
            db_somas.setdefault(op, []).append(ms)
            db_n[op] = db_n.get(op, 0) + n
            db_total[op] = db_total.get(op, 0) + ms
            # Somente durações individuais permitem reconstruir percentis por chamada.
            db_amostras.setdefault(op, []).extend(x.get("db_chamadas_ms", {}).get(op, []))
    quantil = lambda v, q, casas: round(pct(v, q), casas) if v else None
    return {
        "requisicoes": len(linhas), "traces_ausentes": len(linhas) - len(ok),
        "traces_sem_span_pedido": len(ok) - len(com_pedido), "pedidos_medidos": len(ped),
        "unidades": {"pedido": "uma duração por requisição com span de pedido",
                     "check": "durações individuais de openfga.check (todas as requisições com trace)",
                     "banco": "média por chamada ponderada por contagem; percentis individuais indisponíveis no histórico sem amostras"},
        "pedido_servidor_ms_p50": quantil(ped, .5, 2),
        "pedido_servidor_ms_p95": quantil(ped, .95, 2),
        "pedido_servidor_ms_max": round(max(ped), 2) if ped else None,
        "checks_total": len(checks),
        "checks_por_pedido_media": round(sum(x["checks_n"] for x in com_pedido) / len(com_pedido), 2) if com_pedido else None,
        "check_ms_media": round(statistics.mean(checks), 4) if checks else None,
        "check_ms_p50": quantil(checks, .5, 4), "check_ms_p95": quantil(checks, .95, 4),
        "check_ms_max": round(max(checks), 4) if checks else None,
        "autorizacao_fracao_do_pedido": round(sum(x["authorization_ms"] for x in com_pedido) / sum(ped), 4) if sum(ped) else None,
        "db_chamadas": db_n,
        "db_ms_medio_por_chamada": {k: round(db_total[k] / db_n[k], 4) for k in db_n},
        "db_ms_p95_por_chamada": {k: quantil(db_amostras[k], .95, 4) if len(db_amostras[k]) == db_n[k] else None for k in db_n},
        "db_chamadas_com_duracao_individual": {k: len(v) for k, v in db_amostras.items()},
        "db_media_por_requisicao_ms_p95": {k: quantil(v, .95, 4) for k, v in db_medias.items()},
        "db_soma_por_requisicao_ms_p50": {k: quantil(v, .5, 4) for k, v in db_somas.items()},
        "db_soma_por_requisicao_ms_p95": {k: quantil(v, .95, 4) for k, v in db_somas.items()},
        "latencia_cliente_p50_s": quantil([x["latencia_cliente_s"] for x in ok], .5, 4),
        "latencia_cliente_p95_s": quantil([x["latencia_cliente_s"] for x in ok], .95, 4),
    }


def main():
    metodos = runpy.run_path(str(RAIZ / "carga/tabela.py"))["METODOS"]
    out = {}
    for pasta in sorted((p for p in PASTA.glob("c*") if (p / "etapas.jsonl").exists()), key=lambda p: int(p.name[1:])):
        linhas = [json.loads(l) for l in (pasta / "etapas.jsonl").read_text(encoding="utf-8").splitlines()]
        out[pasta.name] = dict(resumir_linhas(linhas), metodos=metodos)
    (PASTA / "resumo_etapas.json").write_text(json.dumps(out, indent=1, ensure_ascii=False), encoding="utf-8")
    for k, v in out.items():
        print(k, {x: v[x] for x in ["requisicoes", "traces_ausentes", "pedido_servidor_ms_p50", "pedido_servidor_ms_p95",
                                    "check_ms_media", "check_ms_p95", "checks_por_pedido_media", "autorizacao_fracao_do_pedido"]})
        print("   db", v["db_ms_medio_por_chamada"])


if __name__ == "__main__":
    main()
