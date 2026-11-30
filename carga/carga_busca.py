#!/usr/bin/env python3
"""Orquestra a carga direta na busca (E7), um nível por vez, sem modelo.

Uso: python3 -I carga/carga_busca.py 5 200     (nível de concorrência e nº de requisições)

Para cada nível: espera 70 s (o exportador envia a cada 60 s), lê os contadores PromQL,
amostra `docker stats` a cada ~1 s, roda o teste `carga_direta_busca` no serviço `tests`,
espera 70 s e lê os contadores de novo. Grava em evidence/e7/carga-busca/c<N>/.
"""
import datetime
import json
import pathlib
import subprocess
import sys
import threading
import time

RAIZ = pathlib.Path(__file__).resolve().parent.parent
ESPERA_EXPORTACAO_S = 70
CONTADORES = {
    "autorizacao_checks": "sum(atlas_authorization_duracao_seconds_count)",
    "autorizacao_soma_s": "sum(atlas_authorization_duracao_seconds_sum)",
    "banco_contagem": "sum by (db_operacao) (atlas_db_duracao_seconds_count)",
    "banco_soma_s": "sum by (db_operacao) (atlas_db_duracao_seconds_sum)",
    "busca_servidor_contagem": "sum(atlas_busca_duracao_seconds_count)",
    "busca_servidor_soma_s": "sum(atlas_busca_duracao_seconds_sum)",
    "candidatos": "sum by (busca_decisao) (atlas_busca_candidatos_total)",
    "interrompidas": "sum(atlas_busca_interrompidas_total)",
}
CONTEINERES = ["case-atlas-search-api-1", "case-atlas-openfga-1", "case-atlas-postgres-1"]


def prom(q):
    s = subprocess.run(
        ["docker", "compose", "exec", "-T", "lgtm", "curl", "-s", "-m", "60", "-G",
         "localhost:9090/api/v1/query", "--data-urlencode", f"query={q}"],
        cwd=RAIZ, capture_output=True, text=True, check=True, stdin=subprocess.DEVNULL).stdout
    return {json.dumps(r["metric"], sort_keys=True): float(r["value"][1])
            for r in json.loads(s)["data"]["result"]}


def contenedor_busca():
    # Identidade do contêiner da busca: se mudar durante a rodada, a medição não vale.
    return subprocess.run(["docker", "inspect", "-f", "{{.Image}} {{.State.StartedAt}}", "case-atlas-search-api-1"],
                          cwd=RAIZ, capture_output=True, text=True, check=True, stdin=subprocess.DEVNULL).stdout.strip()


def snapshot():
    return {k: prom(q) for k, q in CONTADORES.items()}


def amostrar(parar, saida):
    with open(saida, "w", encoding="utf-8") as arq:
        while not parar.is_set():
            agora = datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="milliseconds")
            s = subprocess.run(
                ["docker", "stats", "--no-stream", "--format", "{{.Name}}|{{.CPUPerc}}|{{.MemUsage}}"] + CONTEINERES,
                cwd=RAIZ, capture_output=True, text=True, stdin=subprocess.DEVNULL).stdout
            for linha in s.splitlines():
                arq.write(f"{agora}|{linha}\n")
            arq.flush()
            time.sleep(0.2)


def main():
    nivel, total = int(sys.argv[1]), int(sys.argv[2])
    pasta = RAIZ / "evidence/e7/carga-busca" / f"c{nivel}"
    pasta.mkdir(parents=True, exist_ok=True)
    time.sleep(ESPERA_EXPORTACAO_S)
    t0 = datetime.datetime.now(datetime.timezone.utc)
    busca_antes = contenedor_busca()
    antes = snapshot()
    parar = threading.Event()
    th = threading.Thread(target=amostrar, args=(parar, pasta / "stats.log"))
    th.start()
    inicio = time.monotonic()
    env = {"CARGA_CONCORRENCIA": str(nivel), "CARGA_REQUISICOES": str(total)}
    saida = subprocess.run(
        ["docker", "compose", "--profile", "test", "run", "--rm", "-e", f"CARGA_CONCORRENCIA={nivel}",
         "-e", f"CARGA_REQUISICOES={total}", "tests", "cargo", "test", "--locked", "-p", "agent",
         "carga_direta_busca", "--", "--ignored", "--nocapture"],
        cwd=RAIZ, capture_output=True, text=True, stdin=subprocess.DEVNULL)
    duracao = time.monotonic() - inicio
    parar.set()
    th.join()
    if saida.returncode != 0:
        raise SystemExit(f"carga falhou (exit {saida.returncode})")
    linhas = [json.loads(l[len("CARGA "):]) for l in saida.stdout.splitlines() if l.startswith("CARGA ")]
    (pasta / "requisicoes.jsonl").write_text("".join(json.dumps(x, ensure_ascii=False) + "\n" for x in linhas), encoding="utf-8")
    time.sleep(ESPERA_EXPORTACAO_S)
    t1 = datetime.datetime.now(datetime.timezone.utc)
    depois = snapshot()
    busca_depois = contenedor_busca()
    valido = busca_antes == busca_depois
    delta = {k: {rot: round(depois[k].get(rot, 0.0) - antes[k].get(rot, 0.0), 6)
                 for rot in sorted(set(antes[k]) | set(depois[k]))} for k in CONTADORES}
    resumo = {"nivel": nivel, "requisicoes_pedidas": total, "requisicoes_recebidas": len(linhas),
              "duracao_cliente_s": round(duracao, 3), "inicio_utc": t0.isoformat(timespec="seconds"),
              "fim_utc": t1.isoformat(timespec="seconds"), "busca_antes": busca_antes, "busca_depois": busca_depois,
              "prometheus_valido": valido, "prometheus_delta": delta}
    (pasta / "resumo.json").write_text(json.dumps(resumo, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    ok = sum(1 for x in linhas if x["erro"] == "" and x["http"] == 200)
    print(f"nivel={nivel} recebidas={len(linhas)} ok={ok} duracao_s={duracao:.2f} prometheus_valido={valido}")


if __name__ == "__main__":
    main()
