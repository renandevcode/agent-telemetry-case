#!/usr/bin/env python3
"""Extrai o tempo por etapa de cada trace da E6. Dados brutos, sem interpretação.

Uso: python3 -I carga/etapas.py evidence/e6/base-c1

Lê `tarefas.jsonl` da rodada, busca cada trace por ID no Tempo (GET /api/traces/<id>,
dentro do contêiner lgtm) e grava `etapas.jsonl` e `traces/<trace_id>.json` na mesma pasta.
"""
import base64
import json
import pathlib
import subprocess
import sys

RAIZ = pathlib.Path(__file__).resolve().parent.parent


def buscar_trace(trace_id):
    # GET por ID: o caminho que nunca falhou nas provas da E5.
    saida = subprocess.run(
        ["docker", "compose", "exec", "-T", "lgtm", "curl", "-s", "-m", "60",
         f"localhost:3200/api/traces/{trace_id}"],
        cwd=RAIZ, capture_output=True, text=True, check=True, stdin=subprocess.DEVNULL,
    ).stdout
    return json.loads(saida)


def spans(trace):
    for rs in trace.get("batches", []):
        for ss in rs.get("scopeSpans", []):
            for s in ss.get("spans", []):
                inicio, fim = int(s["startTimeUnixNano"]), int(s["endTimeUnixNano"])
                yield {
                    "nome": s["name"],
                    "ms": (fim - inicio) / 1e6,
                    "id": base64.b64decode(s["spanId"]).hex(),
                    "pai": base64.b64decode(s.get("parentSpanId", "")).hex() if s.get("parentSpanId") else "",
                    "status": s.get("status", {}).get("code", "UNSET"),
                }


def etapas(trace):
    lista = list(spans(trace))
    soma = lambda nome: sum(s["ms"] for s in lista if s["nome"] == nome)
    conta = lambda nome: sum(1 for s in lista if s["nome"] == nome)
    total = soma("agent.task")
    llm = soma("llm.call")
    busca = soma("tool.search_records")
    retry = soma("retry.wait")
    return {
        "total_ms": round(total, 3),
        "llm_ms": round(llm, 3),
        "llm_n": conta("llm.call"),
        "busca_ms": round(busca, 3),
        "busca_n": conta("tool.search_records"),
        "paginas_n": conta("search.request"),
        "authorization_ms": round(soma("authorization.phase"), 3),
        "authorization_n": conta("authorization.phase"),
        "openfga_ms": round(soma("openfga.check"), 3),
        "candidatos_n": conta("openfga.check"),
        "db_ms": round(soma("db.acquire") + soma("db.query"), 3),
        "retry_wait_ms": round(retry, 3),
        "retry_wait_n": conta("retry.wait"),
        "resto_ms": round(total - llm - busca - retry, 3),
        "spans_n": len(lista),
    }


def main():
    rodada = RAIZ / sys.argv[1]
    (rodada / "traces").mkdir(exist_ok=True)
    linhas = [json.loads(l) for l in (rodada / "tarefas.jsonl").read_text(encoding="utf-8").splitlines()]
    with open(rodada / "etapas.jsonl", "w", encoding="utf-8") as saida:
        for r in linhas:
            tid = r.get("trace_id")
            if not tid:
                saida.write(json.dumps({"ordem": r["ordem"], "sem_trace": True}) + "\n")
                continue
            trace = buscar_trace(tid)
            (rodada / "traces" / f"{tid}.json").write_text(json.dumps(trace, ensure_ascii=False), encoding="utf-8")
            e = etapas(trace)
            e.update({"ordem": r["ordem"], "tipo": r["tipo"], "trace_id": tid, "status": r["status"]})
            saida.write(json.dumps(e, ensure_ascii=False) + "\n")
    print(f"etapas gravadas: {len(linhas)} tarefas em {rodada.relative_to(RAIZ)}")


if __name__ == "__main__":
    main()
