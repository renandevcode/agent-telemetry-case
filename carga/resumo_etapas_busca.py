#!/usr/bin/env python3
"""Agrega as etapas da carga direta (E7) por nível, a partir de etapas.jsonl. Sem Tempo.

Uso: python3 -I carga/resumo_etapas_busca.py -> grava evidence/e7/carga-busca/resumo_etapas.json
"""
import json
import pathlib
import statistics

RAIZ = pathlib.Path(__file__).resolve().parent.parent
PASTA = RAIZ / "evidence/e7/carga-busca"


def pct(v, q):
    v = sorted(v)
    return v[max(0, min(len(v) - 1, int(round(q * len(v) + 0.5)) - 1))]


def main():
    out = {}
    for pasta in sorted((p for p in PASTA.glob("c*") if (p / "etapas.jsonl").exists()), key=lambda p: int(p.name[1:])):
        linhas = [json.loads(l) for l in (pasta / "etapas.jsonl").read_text(encoding="utf-8").splitlines()]
        ok = [x for x in linhas if not x.get("ausente")]
        ped = [x["pedido_ms"] for x in ok if x.get("pedido_ms") is not None]
        checks = [c for x in ok for c in x["checks_ms"]]
        db = {}
        for x in ok:
            for op, ms in x["db_ms"].items():
                db.setdefault(op, []).append(ms / x["db_contagem"][op])
        out[pasta.name] = {
            "requisicoes": len(linhas), "traces_ausentes": len(linhas) - len(ok),
            "pedido_servidor_ms_p50": round(statistics.median(ped), 2),
            "pedido_servidor_ms_p95": round(pct(ped, .95), 2),
            "pedido_servidor_ms_max": round(max(ped), 2),
            "checks_total": len(checks),
            "checks_por_pedido_media": round(sum(x["checks_n"] for x in ok) / len(ok), 2),
            "check_ms_media": round(statistics.mean(checks), 4),
            "check_ms_p50": round(statistics.median(checks), 4),
            "check_ms_p95": round(pct(checks, .95), 4),
            "check_ms_max": round(max(checks), 4),
            "autorizacao_fracao_do_pedido": round(sum(x["authorization_ms"] for x in ok) / sum(ped), 4),
            "db_ms_medio_por_chamada": {k: round(statistics.mean(v), 4) for k, v in db.items()},
            "db_ms_p95_por_chamada": {k: round(pct(v, .95), 4) for k, v in db.items()},
            "latencia_cliente_p50_s": round(statistics.median(x["latencia_cliente_s"] for x in ok), 4),
            "latencia_cliente_p95_s": round(pct([x["latencia_cliente_s"] for x in ok], .95), 4),
        }
    (PASTA / "resumo_etapas.json").write_text(json.dumps(out, indent=1, ensure_ascii=False), encoding="utf-8")
    for k, v in out.items():
        print(k, {x: v[x] for x in ["requisicoes", "traces_ausentes", "pedido_servidor_ms_p50", "pedido_servidor_ms_p95",
                                    "check_ms_media", "check_ms_p95", "checks_por_pedido_media", "autorizacao_fracao_do_pedido"]})
        print("   db", v["db_ms_medio_por_chamada"])


if __name__ == "__main__":
    main()
