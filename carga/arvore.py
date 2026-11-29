#!/usr/bin/env python3
"""Árvore de spans de um trace da E6 (texto), com serviço, duração e status.

Uso: python3 -I carga/arvore.py evidence/e6/base-c1/traces/<trace_id>.json
"""
import base64
import json
import sys


def arvore(trace):
    nos = []
    for rs in trace["batches"]:
        svc = next((a["value"].get("stringValue") for a in rs["resource"]["attributes"]
                    if a["key"] == "service.name"), "?")
        for ss in rs["scopeSpans"]:
            for s in ss["spans"]:
                nos.append({"id": base64.b64decode(s["spanId"]).hex(),
                            "pai": base64.b64decode(s["parentSpanId"]).hex() if s.get("parentSpanId") else "",
                            "svc": svc, "nome": s["name"],
                            "ms": (int(s["endTimeUnixNano"]) - int(s["startTimeUnixNano"])) / 1e6,
                            "ini": int(s["startTimeUnixNano"]),
                            "status": s.get("status", {}).get("code", "UNSET").replace("STATUS_CODE_", "")})
    ids = {n["id"] for n in nos}
    filhos = {}
    for n in nos:
        filhos.setdefault(n["pai"] if n["pai"] in ids else "", []).append(n)
    linhas = []

    def rec(n, prof):
        linhas.append(f'{"  " * prof}{n["nome"]} [{n["svc"]}] {n["ms"]:.2f} ms {n["status"]}')
        for c in sorted(filhos.get(n["id"], []), key=lambda x: x["ini"]):
            rec(c, prof + 1)

    for raiz in filhos.get("", []):
        rec(raiz, 0)
    return "\n".join(linhas)


if __name__ == "__main__":
    print(arvore(json.load(open(sys.argv[1], encoding="utf-8"))))
