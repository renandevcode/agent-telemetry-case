#!/usr/bin/env python3
"""Resumo da carga direta na busca (E7): vazão, latência, erros e métricas por check e por banco.

Uso: python3 -I carga/resumo_carga_busca.py   -> grava evidence/e7/carga_busca_resumo.json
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



def media(delta, soma, cont):
    s = sum(delta[soma].values()); c = sum(delta[cont].values())
    return s / c if c else None


def memoria_em_bytes(texto):
    unidades = {"B": 1, "kB": 1000, "MB": 1000**2, "GB": 1000**3,
                "KiB": 1024, "MiB": 1024**2, "GiB": 1024**3}
    for unidade in sorted(unidades, key=len, reverse=True):
        if texto.endswith(unidade):
            return float(texto[:-len(unidade)].strip()) * unidades[unidade]
    raise ValueError(f"unidade de memória desconhecida: {texto}")


def stats(pasta):
    # Linhas: instante|contêiner|CPU%|uso de memória. Pega pico de CPU e memória por contêiner.
    if not (pasta / "stats.log").exists():
        return None
    picos = {}
    n = 0
    for linha in (pasta / "stats.log").read_text(encoding="utf-8").splitlines():
        _, nome, cpu, mem = linha.split("|", 3)
        n += 1
        c = float(cpu.rstrip("%"))
        m = mem.split("/")[0].strip()
        pico = picos.setdefault(nome, {"cpu_max_pct": 0.0, "mem_max": m, "amostras": 0})
        pico["amostras"] += 1
        pico["cpu_max_pct"] = max(pico["cpu_max_pct"], c)
        if memoria_em_bytes(m) > memoria_em_bytes(pico["mem_max"]):
            pico["mem_max"] = m
    return picos


def main():
    out = {}
    metodos = runpy.run_path(str(RAIZ / "carga/tabela.py"))["METODOS"]
    for pasta in sorted((p for p in PASTA.glob("c*") if (p / "resumo.json").exists()), key=lambda p: int(p.name[1:])):
        res = json.loads((pasta / "resumo.json").read_text(encoding="utf-8"))
        linhas = [json.loads(l) for l in (pasta / "requisicoes.jsonl").read_text(encoding="utf-8").splitlines()]
        lat = [x["latencia_s"] for x in linhas if x["erro"] == "" and x["http"] == 200]
        erros = {}
        for x in linhas:
            if x["erro"] or x["http"] != 200:
                erros[x["erro"] or f"http_{x['http']}"] = erros.get(x["erro"] or f"http_{x['http']}", 0) + 1
        d = res["prometheus_delta"]
        checks = sum(d["autorizacao_checks"].values())
        bancos = {}
        for op, n in d["banco_contagem"].items():
            s = d["banco_soma_s"].get(op, 0.0)
            bancos[op] = {"n": n, "media_ms": round(1000 * s / n, 3) if n else None}
        cand = d["candidatos"]
        nperm = sum(v for k, v in cand.items() if "permitido" in k)
        nneg = sum(v for k, v in cand.items() if "negado" in k)
        out[f"c{res['nivel']}"] = {
            "metodos": metodos,
            "unidades": "latência por requisição HTTP 200 sem erro; média por check calculada de soma/contagem Prometheus; falhas fora dos quantis",
            "latencia_amostras": len(lat), "excluidas_latencia": len(linhas) - len(lat),
            "nivel": res["nivel"], "requisicoes": len(linhas),
            "requisicoes_informadas_resumo": res["requisicoes_recebidas"],
            "ok": sum(1 for x in linhas if x["erro"] == "" and x["http"] == 200),
            "erros": erros, "duracao_s": res["duracao_cliente_s"],
            "vazao_req_s": round(len(linhas) / res["duracao_cliente_s"], 2),
            "latencia_p50_s": round(statistics.median(lat), 4) if lat else None,
            "latencia_p95_s": round(pct(lat, .95), 4) if lat else None,
            "latencia_max_s": round(max(lat), 4) if lat else None,
            "checks_openfga": checks,
            "media_ms_por_check": round(1000 * sum(d["autorizacao_soma_s"].values()) / checks, 4) if checks else None,
            "bancos": bancos,
            "candidatos_permitidos": nperm, "candidatos_negados": nneg,
            "fracao_negados": round(nneg / (nperm + nneg), 4) if nperm + nneg else None,
            "buscas_servidor": sum(d["busca_servidor_contagem"].values()),
            "interrompidas": sum(d["interrompidas"].values()),
            "registros_retornados_medio": round(statistics.mean(x["registros"] for x in linhas if x["erro"] == "" and x["http"] == 200), 2) if lat else None,
            "docker_stats_pico": stats(pasta),
        }
    (RAIZ / "evidence/e7/carga_busca_resumo.json").write_text(json.dumps(out, indent=1, ensure_ascii=False), encoding="utf-8")
    for k, v in out.items():
        print(k, {x: v[x] for x in v if x not in ("bancos",)})
        print("   bancos", v["bancos"])


if __name__ == "__main__":
    main()
