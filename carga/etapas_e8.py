#!/usr/bin/env python3
"""Extrai, por tarefa, os dados de modelo e de busca de um trace do Tempo (E8). Sem trace bruto.

Uso: python3 -I carga/etapas_e8.py <pasta-da-rodada> [--guardar-trace-ordem N ...]

Lê `tarefas.jsonl` da rodada e grava `etapas.jsonl` (uma linha por tarefa):
- cada llm.call: duração, entrada, cache, saída, raciocínio, custo, outcome e finish_reason;
- cada busca: retornados, nº de checks, tempo de autorização e de banco por operação;
- contagens retornados/examinados, na ordem; não comprovam filtros ou IDs iguais.
Não grava texto de pergunta ou resposta. Para o trace bruto, só das ordens pedidas.
Para antes de atingir o piso de memória (1,2 GB) e grava o que tem.
"""
import json
import pathlib
import subprocess
import sys
import time

RAIZ = pathlib.Path(__file__).resolve().parent.parent
MEMORIA_MINIMA_MB = 1200


def memoria_mb():
    for linha in subprocess.run(["free", "-m"], capture_output=True, text=True, stdin=subprocess.DEVNULL).stdout.splitlines():
        if linha.split()[0] in ("Mem:", "Mem.:"):
            return int(linha.split()[6])
    raise RuntimeError("free sem Mem")


def buscar(trace_id, tentativas=3):
    for n in range(tentativas):
        r = subprocess.run(["docker", "compose", "exec", "-T", "lgtm", "curl", "-s", "-m", "60",
                            f"localhost:3200/api/traces/{trace_id}"],
                           cwd=RAIZ, capture_output=True, text=True, stdin=subprocess.DEVNULL)
        if r.returncode == 0 and r.stdout.strip().startswith("{"):
            return json.loads(r.stdout)
        time.sleep(5 * (n + 1))
    return None


def atributos(s):
    return {a["key"]: list(a["value"].values())[0] for a in s.get("attributes", [])}


def resumir(trace):
    llm, buscas, db = [], [], {}
    spans = []
    for rs in trace.get("batches", []):
        for ss in rs.get("scopeSpans", []):
            spans.extend(ss.get("spans", []))
    spans.sort(key=lambda s: int(s["startTimeUnixNano"]))
    ms = lambda s: (int(s["endTimeUnixNano"]) - int(s["startTimeUnixNano"])) / 1e6
    checks, auth = 0, 0.0
    checks_ms, db_chamadas_ms = [], {}
    for s in spans:
        at = atributos(s)
        nome = s["name"]
        if nome == "llm.call":
            llm.append({"ms": round(ms(s), 2), "entrada": at.get("llm.tokens_entrada"), "cache": at.get("llm.tokens_cache"),
                        "saida": at.get("llm.tokens_saida"), "raciocinio": at.get("llm.tokens_raciocinio"),
                        "custo": at.get("llm.custo"), "outcome": at.get("llm.outcome"),
                        "finish_reason": at.get("llm.finish_reason")})
        elif nome == "busca.registros":
            buscas.append({k: int(at[f"busca.{k}"]) if f"busca.{k}" in at else None
                           for k in ("retornados", "examinados", "negados")})
        elif nome == "tool.search_records":
            pass
        elif nome == "openfga.check":
            checks += 1
            checks_ms.append(round(ms(s), 4))
        elif nome == "authorization.phase":
            auth += ms(s)
        elif nome in ("db.acquire", "db.query"):
            op = at.get("db.operacao", nome)
            db[op] = db.get(op, 0.0) + ms(s)
            db_chamadas_ms.setdefault(op, []).append(round(ms(s), 4))
    return {"llm": llm, "buscas": buscas, "checks": checks, "autorizacao_ms": round(auth, 3),
            "db_ms": {k: round(v, 3) for k, v in db.items()},
            "checks_ms": checks_ms, "db_chamadas_ms": db_chamadas_ms}


def main():
    pasta = RAIZ / sys.argv[1]
    guardar = set()
    if "--guardar-trace-ordem" in sys.argv:
        i = sys.argv.index("--guardar-trace-ordem")
        guardar = {int(x) for x in sys.argv[i + 1:]}
    tarefas = [json.loads(l) for l in (pasta / "tarefas.jsonl").read_text(encoding="utf-8").splitlines()]
    (pasta / "traces-guardados").mkdir(exist_ok=True)
    destino = pasta / "etapas.jsonl"
    parou = False
    with destino.open("w", encoding="utf-8") as arq:
        for t in tarefas:
            if memoria_mb() < MEMORIA_MINIMA_MB:
                parou = True
                break
            trace = buscar(t["trace_id"])
            linha = {"ordem": t["ordem"], "tipo": t["tipo"], "status": t["status"], "trace_id": t["trace_id"],
                     "duracao_cliente_s": t["duracao_cliente_s"], "uso_resposta": t.get("uso"), "metricas": t.get("metricas")}
            if trace is None:
                linha["ausente"] = True
            else:
                linha.update(resumir(trace))
                if t["ordem"] in guardar:
                    (pasta / "traces-guardados" / f"{t['trace_id']}.json").write_text(json.dumps(trace, ensure_ascii=False), encoding="utf-8")
            arq.write(json.dumps(linha, ensure_ascii=False) + "\n")
            arq.flush()
    print(json.dumps({"rodada": sys.argv[1], "tarefas": len(tarefas), "parou_por_memoria": parou}))


if __name__ == "__main__":
    main()
