#!/usr/bin/env python3
"""Lê o uso da chave do OpenRouter (GET /key) e acrescenta uma linha em evidence/e8/gasto.jsonl.

Uso: python3 -I carga/uso_chave.py <rotulo>. Nunca imprime a chave: só uso e limite, em número.
A chave vem da variável de ambiente ou do .env (lido aqui, não mostrado).
"""
import datetime
import json
import os
import pathlib
import sys
import urllib.request

RAIZ = pathlib.Path(__file__).resolve().parent.parent


def chave():
    if os.environ.get("OPENROUTER_API_KEY"):
        return os.environ["OPENROUTER_API_KEY"]
    for linha in (RAIZ / ".env").read_text(encoding="utf-8").splitlines():
        if linha.startswith("OPENROUTER_API_KEY="):
            return linha.split("=", 1)[1].strip().strip('"')
    raise SystemExit("OPENROUTER_API_KEY ausente")


def main():
    rotulo = sys.argv[1] if len(sys.argv) > 1 else "sem_rotulo"
    req = urllib.request.Request("https://openrouter.ai/api/v1/key", headers={"Authorization": "Bearer " + chave()})
    d = json.loads(urllib.request.urlopen(req, timeout=30).read())["data"]
    registro = {"quando_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds"),
                "rotulo": rotulo, "uso_usd": d.get("usage"), "limite_usd": d.get("limit")}
    destino = RAIZ / "evidence/e8/gasto.jsonl"
    destino.parent.mkdir(parents=True, exist_ok=True)
    with destino.open("a", encoding="utf-8") as arq:
        arq.write(json.dumps(registro, ensure_ascii=False) + "\n")
    print(json.dumps(registro, ensure_ascii=False))


if __name__ == "__main__":
    main()
