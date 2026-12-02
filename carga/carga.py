#!/usr/bin/env python3
"""Driver de carga da E6. Biblioteca padrão apenas.

Uso (na raiz do repositório):
  python3 -I carga/carga.py --conjunto base --concorrencia 5 --saida evidence/e6/base-c5

Envia cada tarefa de `carga/conjuntos.json` ao agente (POST /tasks) com a concorrência
pedida. Grava uma linha JSON por tarefa em `<saida>/tarefas.jsonl`. O resultado NÃO
contém pergunta nem resposta: só ordem, tipo, equipe, resumo do usuário (hash), tempos,
status, trace_id, contagens e uso informado pelo provedor.
"""
import argparse
import concurrent.futures
import datetime
import hashlib
import json
import os
import pathlib
import subprocess
import time
import urllib.error
import urllib.request

RAIZ = pathlib.Path(__file__).resolve().parent.parent


def usuarios_por_email():
    # Lê só e-mail e id dos usuários sintéticos, pelo serviço postgres do Compose.
    saida = subprocess.run(
        ["docker", "compose", "exec", "-T", "postgres", "psql", "-U", "atlas", "-d", "crm",
         "-tAc", "SELECT email || '|' || id FROM users WHERE email LIKE 'usuario.t%'"],
        cwd=RAIZ, capture_output=True, text=True, check=True,
    ).stdout
    mapa = {}
    for linha in saida.splitlines():
        if "|" in linha:
            email, uid = linha.split("|", 1)
            mapa[email.strip()] = uid.strip()
    return mapa


def email_da_tarefa(ordem):
    # 5 equipes e 10 posições: a tarefa de ordem k cai sempre no mesmo usuário.
    equipe = ordem % 5 + 1
    posicao = (ordem // 5) % 10 + 1
    return f"usuario.t{equipe:02d}.u{posicao:02d}@example.invalid", equipe


def enviar(agente, uid, pergunta, ordem, tipo, equipe, email, inicio_run):
    corpo = json.dumps({"user_id": uid, "question": pergunta}).encode()
    pedido = urllib.request.Request(
        f"{agente}/tasks", data=corpo, method="POST",
        headers={"content-type": "application/json"},
    )
    inicio = time.monotonic()
    marca = datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="milliseconds")
    registro = {
        "ordem": ordem, "tipo": tipo, "equipe": equipe,
        "usuario_hash": hashlib.sha256(email.encode()).hexdigest()[:12],
        "inicio_utc": marca,
    }
    try:
        with urllib.request.urlopen(pedido, timeout=300) as resp:
            http, dados = resp.status, json.loads(resp.read())
    except urllib.error.HTTPError as erro:
        http = erro.code
        try:
            dados = json.loads(erro.read())
        except (ValueError, json.JSONDecodeError):
            dados = {}
    except (urllib.error.URLError, TimeoutError, OSError):
        http, dados = 0, {}
    registro["duracao_cliente_s"] = round(time.monotonic() - inicio, 4)
    registro["http"] = http
    # O status vem do agente (ok, limite, falha...). Sem mensagem de erro e sem texto.
    registro["status"] = dados.get("status", "falha_transporte" if http == 0 else f"http_{http}")
    registro["trace_id"] = dados.get("trace_id")
    registro["metricas"] = dados.get("metricas")
    registro["uso"] = dados.get("uso")
    return registro


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--conjunto", required=True, choices=["piloto", "completude", "base", "demo"])
    p.add_argument("--concorrencia", required=True, type=int)
    p.add_argument("--saida", required=True)
    p.add_argument("--agente", default="http://127.0.0.1:8090")
    a = p.parse_args()

    conjunto = json.loads((RAIZ / "carga" / "conjuntos.json").read_text(encoding="utf-8"))
    tarefas = conjunto["conjuntos"][a.conjunto]
    mapa = usuarios_por_email()
    saida = RAIZ / a.saida
    saida.mkdir(parents=True, exist_ok=True)

    inicio_run = datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")
    trabalho = []
    for ordem, t in enumerate(tarefas):
        email, equipe = email_da_tarefa(ordem)
        if email not in mapa:
            raise SystemExit(f"usuário sintético ausente no banco: equipe {equipe}")
        trabalho.append((ordem, t["tipo"], equipe, email, mapa[email], t["pergunta"]))

    with concurrent.futures.ThreadPoolExecutor(max_workers=a.concorrencia) as pool:
        futuros = [
            pool.submit(enviar, a.agente, uid, pergunta, ordem, tipo, equipe, email, inicio_run)
            for (ordem, tipo, equipe, email, uid, pergunta) in trabalho
        ]
        resultados = [f.result() for f in futuros]

    with open(saida / "tarefas.jsonl", "w", encoding="utf-8") as arq:
        for r in sorted(resultados, key=lambda r: r["ordem"]):
            arq.write(json.dumps(r, ensure_ascii=False) + "\n")
    fim_run = datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")
    resumo = {
        "conjunto": a.conjunto, "concorrencia": a.concorrencia, "tarefas": len(resultados),
        "inicio_run_utc": inicio_run, "fim_run_utc": fim_run,
        "por_status": {s: sum(1 for r in resultados if r["status"] == s)
                       for s in sorted({r["status"] for r in resultados})},
    }
    (saida / "resumo.json").write_text(json.dumps(resumo, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(json.dumps(resumo, ensure_ascii=False))


if __name__ == "__main__":
    main()
