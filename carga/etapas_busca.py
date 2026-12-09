#!/usr/bin/env python3
"""Tempos por etapa da carga direta na busca (E7), a partir dos traces do Tempo.

Uso: python3 -I carga/etapas_busca.py   -> para cada nível em evidence/e7/carga-busca/c*:
grava etapas.jsonl (uma linha por requisição, sem trace bruto) e resumo_etapas.json.

Cada requisição da carga envia seu próprio traceparent; a busca abre o span `busca.requisicao`
como filho dele. Daí saem: duração do pedido, cada `openfga.check` (um por candidato) e cada
operação de banco (`db.acquire`, `db.query` com `db.operacao`). Sem chamada de modelo.
"""
import base64
import json
import math
import pathlib
import statistics
import subprocess
import time

RAIZ = pathlib.Path(__file__).resolve().parent.parent
PASTA = RAIZ / "evidence/e7/carga-busca"


def buscar(trace_id, tentativas=3):
    # Tempo pode demorar a indexar ou estourar o timeout sob carga: tenta de novo e, se não
    # voltar, devolve None (o trace fica registrado como ausente, sem interpretação).
    for n in range(tentativas):
        r = subprocess.run(
            ["docker", "compose", "exec", "-T", "lgtm", "curl", "-s", "-m", "60",
             f"localhost:3200/api/traces/{trace_id}"],
            cwd=RAIZ, capture_output=True, text=True, stdin=subprocess.DEVNULL,
        )
        if r.returncode == 0 and r.stdout.strip().startswith("{"):
            try:
                return json.loads(r.stdout)
            except json.JSONDecodeError:
                pass
        time.sleep(5 * (n + 1))
    return None


def spans(trace):
    for rs in trace.get("batches", []):
        for ss in rs.get("scopeSpans", []):
            for s in ss.get("spans", []):
                at = {a["key"]: list(a["value"].values())[0] for a in s.get("attributes", [])}
                yield s["name"], (int(s["endTimeUnixNano"]) - int(s["startTimeUnixNano"])) / 1e6, at


def resumir(trace):
    pedido = None
    checks, db = [], {}
    auth_ms = 0.0
    for nome, ms, at in spans(trace):
        if nome == "busca.requisicao":
            pedido = ms
        elif nome == "openfga.check":
            checks.append(ms)
        elif nome == "authorization.phase":
            auth_ms += ms
        elif nome in ("db.acquire", "db.query"):
            op = at.get("db.operacao", nome)
            db.setdefault(op, []).append(ms)
    return {"pedido_ms": pedido, "authorization_ms": auth_ms, "checks_n": len(checks),
            "checks_ms": checks, "db": db}


def pct(valores, q):
    """p50 = mediana convencional; demais quantis = posto mais próximo (ceil(q*n))."""
    v = sorted(valores)
    if not v:
        return None
    if q == .5:
        return statistics.median(v)
    return v[max(0, min(len(v) - 1, math.ceil(q * len(v)) - 1))]



MEMORIA_MINIMA_MB = 1200  # abaixo disso, para, salva o que tem e sai (não deixa o sistema matar o processo)


def memoria_disponivel_mb():
    for linha in subprocess.run(["free", "-m"], capture_output=True, text=True, stdin=subprocess.DEVNULL).stdout.splitlines():
        if linha.split()[0] in ("Mem:", "Mem.:"):
            return int(linha.split()[6])
    raise RuntimeError("free -m sem linha Mem")


def processar_nivel(pasta):
    """Um trace por vez, gravando cada requisição assim que sai. Não guarda os traces na memória."""
    linhas = [json.loads(l) for l in (pasta / "requisicoes.jsonl").read_text(encoding="utf-8").splitlines()]
    destino = pasta / "etapas.jsonl"
    feitos = ausentes = 0
    parou_memoria = False
    with destino.open("w", encoding="utf-8") as arq:
        for k, x in enumerate(linhas):
            if k % 10 == 0 and memoria_disponivel_mb() < MEMORIA_MINIMA_MB:
                parou_memoria = True
                break
            t = buscar(x["trace_id"])
            if t is None:
                ausentes += 1
                arq.write(json.dumps({"i": x["i"], "perfil": x["perfil"], "trace_id": x["trace_id"], "ausente": True}) + "\n")
            else:
                r = resumir(t)
                arq.write(json.dumps({"i": x["i"], "perfil": x["perfil"], "trace_id": x["trace_id"],
                                      "latencia_cliente_s": x["latencia_s"], "pedido_ms": r["pedido_ms"],
                                      "authorization_ms": round(r["authorization_ms"], 3), "checks_n": r["checks_n"],
                                      "checks_ms": [round(c, 4) for c in r["checks_ms"]],
                                      "db_contagem": {k2: len(v) for k2, v in r["db"].items()},
                                      "db_chamadas_ms": {k2: [round(ms, 4) for ms in v] for k2, v in r["db"].items()},
                                      "db_ms": {k2: round(sum(v), 3) for k2, v in r["db"].items()}}, ensure_ascii=False) + "\n")
            arq.flush()
            feitos += 1
    return {"feitos": feitos, "ausentes": ausentes, "parou_por_memoria": parou_memoria, "total": len(linhas)}


def main():
    import sys
    for nome in sys.argv[1:]:
        pasta = PASTA / nome
        print(nome, "memoria_inicio_mb", memoria_disponivel_mb(), flush=True)
        r = processar_nivel(pasta)
        print(nome, r, "memoria_fim_mb", memoria_disponivel_mb(), flush=True)
        if r["parou_por_memoria"]:
            break


if __name__ == "__main__":
    main()
