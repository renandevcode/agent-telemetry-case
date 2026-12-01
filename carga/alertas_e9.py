#!/usr/bin/env python3
"""Ferramenta da E9 para os alertas em infra/lgtm/alertas-atlas.yaml.

Uso:
  python3 -I carga/alertas_e9.py --validar   consulta de intervalo no Prometheus (sem gasto),
                                             mostra quando cada condição fica verdadeira e
                                             cruza com as rodadas da evidência (grava só números)
  python3 -I carga/alertas_e9.py --aplicar   aplica o grupo pela API de provisioning do Grafana,
                                             no contêiner lgtm (credencial padrão da imagem; não é impressa)
  python3 -I carga/alertas_e9.py --conferir  compara o YAML com o que o Grafana tem (campo a campo)
  python3 -I carga/alertas_e9.py --estados   imprime o estado de cada alerta (Normal, Pending ou
                                             Firing) e acrescenta a evidence/e9/estados.jsonl

Lê as expressões do próprio YAML: o arquivo é a fonte; a API recebe o mesmo conteúdo.
PyYAML é usada só por esta ferramenta (existe no host, não é dependência do projeto).
"""
import datetime as dt
import json
import pathlib
import subprocess
import sys

import yaml

RAIZ = pathlib.Path(__file__).resolve().parent.parent
REGRAS = RAIZ / "infra/lgtm/alertas-atlas.yaml"
EVID = RAIZ / "evidence"
PROM_INICIO = "2026-11-28T23:10:00+00:00"  # início do Prometheus (uptime do lgtm)


def regras():
    return yaml.safe_load(REGRAS.read_text(encoding="utf-8"))["groups"][0]


def consulta(serie_query, inicio, fim, passo=60):
    cmd = ["docker", "compose", "exec", "-T", "lgtm", "curl", "-s", "-m", "120", "--get",
           "localhost:9090/api/v1/query_range",
           "--data-urlencode", f"query={serie_query}",
           "--data-urlencode", f"start={inicio}", "--data-urlencode", f"end={fim}",
           "--data-urlencode", f"step={passo}"]
    saida = subprocess.run(cmd, cwd=RAIZ, capture_output=True, text=True, check=True).stdout
    dados = json.loads(saida)["data"]["result"]
    return [(float(t), float(v)) for t, v in dados[0]["values"]] if dados else []


def minutos(segundos):
    return round(segundos / 60, 1)


def utc(t):
    return dt.datetime.fromtimestamp(t, dt.timezone.utc).strftime("%m-%d %H:%M")


def sequencias(pontos):
    """Intervalos contíguos (passo de 60 s) em que a condição é verdadeira."""
    out, ini, ant = [], None, None
    for t, _ in pontos:
        if ini is None:
            ini = ant = t
        elif t - ant > 90:
            out.append((ini, ant)); ini = t
        ant = t
    if ini is not None:
        out.append((ini, ant))
    return out


def rodadas():
    """Janelas das rodadas da evidência, com o rótulo e o resultado."""
    itens = []
    for base in ("e6", "e8"):
        for d in sorted((EVID / base).glob("*/resumo.json")):
            r = json.loads(d.read_text(encoding="utf-8"))
            ini = dt.datetime.fromisoformat(r["inicio_run_utc"]).timestamp()
            fim = dt.datetime.fromisoformat(r["fim_run_utc"]).timestamp()
            itens.append((ini, fim, d.parent.name, r.get("por_status", {})))
    return sorted(itens)


def validar():
    fim = int(dt.datetime.now(dt.timezone.utc).timestamp())
    ini = int(dt.datetime.fromisoformat(PROM_INICIO).timestamp())
    janelas = rodadas()
    resultado = {}
    for regra in regras()["rules"]:
        expr = regra["data"][0]["model"]["expr"]
        pontos = consulta(expr, ini, fim)
        seqs = sequencias(pontos)
        para = regra["for"]
        para_s = {"5m": 300, "10m": 600}[para]
        resumo = []
        for a, b in seqs:
            dur = b - a + 60
            rotulos = sorted({nome for (ri, rf, nome, _) in janelas if ri <= b + 60 and rf >= a})
            resumo.append({"inicio": utc(a), "fim": utc(b), "minutos": minutos(dur),
                           "dispara_apos_for": dur >= para_s, "rodadas": rotulos})
        resultado[regra["uid"]] = {"for": para, "pontos_verdadeiros": len(pontos), "intervalos": resumo}
        print(f"\n== {regra['title']}  (for {para})")
        if not resumo:
            print("   condição nunca verdadeira no período")
        for it in resumo:
            marca = "DISPARA (passa do for)" if it["dispara_apos_for"] else "curta: volta ao normal antes do for"
            print(f"   {it['inicio']} -> {it['fim']}  {it['minutos']} min  {marca}")
            print(f"      rodadas sobrepostas: {', '.join(it['rodadas']) or '-'}")
    print("\nRodadas da evidência (janela UTC, status):")
    for ri, rf, nome, st in janelas:
        print(f"   {utc(ri)} -> {utc(rf)}  {nome}  {st}")
    (EVID / "e9").mkdir(parents=True, exist_ok=True)
    (EVID / "e9/validacao-alertas.json").write_text(
        json.dumps(resultado, indent=1, ensure_ascii=False), encoding="utf-8")


def aplicar():
    grupo = regras()
    pasta = "Atlas"
    # Pasta: cria se faltar (a credencial é a padrão da imagem; não é impressa).
    cabecalho = ["-u", "admin:admin", "-H", "Content-Type: application/json"]
    ver = subprocess.run(["docker", "compose", "exec", "-T", "lgtm", "curl", "-s", "-m", "30", *cabecalho,
                          "localhost:3000/api/folders"], cwd=RAIZ, capture_output=True, text=True, check=True).stdout
    uid = next((f["uid"] for f in json.loads(ver) if f["title"] == pasta), None)
    if uid is None:
        criada = subprocess.run(["docker", "compose", "exec", "-T", "lgtm", "curl", "-s", "-m", "30", *cabecalho,
                                 "-d", json.dumps({"title": pasta}), "localhost:3000/api/folders"],
                                cwd=RAIZ, capture_output=True, text=True, check=True).stdout
        uid = json.loads(criada)["uid"]
    corpo = {"title": grupo["name"], "interval": 60, "rules": []}
    for r in grupo["rules"]:
        corpo["rules"].append({
            "uid": r["uid"], "title": r["title"], "condition": r["condition"], "data": r["data"],
            "noDataState": r["noDataState"], "execErrState": r["execErrState"], "for": r["for"],
            "labels": r["labels"], "annotations": r["annotations"], "folderUID": uid,
            "ruleGroup": grupo["name"], "orgID": 1,
        })
    envio = subprocess.run(["docker", "compose", "exec", "-T", "lgtm", "curl", "-s", "-m", "60", "-X", "PUT",
                            *cabecalho, "--data-binary", "@-",
                            f"localhost:3000/api/v1/provisioning/folder/{uid}/rule-groups/{grupo['name']}"],
                           cwd=RAIZ, input=json.dumps(corpo), capture_output=True, text=True, check=True).stdout
    print("grupo aplicado:", grupo["name"], "pasta:", pasta, "| resposta:", envio[:200])


def conferir():
    """Compara regra a regra: título, expressão, for, rótulos, anotações e noData/execErr."""
    cab = ["-u", "admin:admin"]
    lido = subprocess.run(["docker", "compose", "exec", "-T", "lgtm", "curl", "-s", "-m", "30", *cab,
                           "localhost:3000/api/v1/provisioning/alert-rules"],
                          cwd=RAIZ, capture_output=True, text=True, check=True).stdout
    no_grafana = {r["uid"]: r for r in json.loads(lido)}
    erros = 0
    for r in regras()["rules"]:
        g = no_grafana.get(r["uid"])
        if g is None:
            print("FALTA no Grafana:", r["uid"]); erros += 1; continue
        pares = {
            "title": (r["title"], g["title"]),
            "expr": (r["data"][0]["model"]["expr"], g["data"][0]["model"]["expr"]),
            "for": (r["for"], g["for"]),
            "labels": (r["labels"], g["labels"]),
            "annotations": (r["annotations"], g["annotations"]),
            "noDataState": (r["noDataState"], g["noDataState"]),
            "execErrState": (r["execErrState"], g["execErrState"]),
        }
        for campo, (yaml_v, graf_v) in pares.items():
            if yaml_v != graf_v:
                erros += 1
                print(f"DIFERENTE {r['uid']} {campo}")
        print(f"{r['uid']}: {'igual' if all(a == b for a, b in pares.values()) else 'divergente'}")
    print("divergências:", erros)
    return erros


def estados():
    """Estado atual de cada regra no Grafana. Grava só nome, estado e horário."""
    lido = subprocess.run(["docker", "compose", "exec", "-T", "lgtm", "curl", "-s", "-m", "30", "-u", "admin:admin",
                           "localhost:3000/api/prometheus/grafana/api/v1/rules"],
                          cwd=RAIZ, capture_output=True, text=True, check=True).stdout
    agora = dt.datetime.now(dt.timezone.utc).isoformat(timespec="seconds")
    linhas = []
    for grupo in json.loads(lido)["data"]["groups"]:
        for r in grupo["rules"]:
            if not r["name"].startswith("A"):
                continue
            linhas.append({"quando_utc": agora, "alerta": r["name"][:2], "estado": r["state"],
                           "ativo_desde": r.get("activeAt", "")})
    for l in linhas:
        print(f"{l['quando_utc']}  {l['alerta']}  {l['estado']}  desde {l['ativo_desde'] or '-'}")
    (EVID / "e9").mkdir(parents=True, exist_ok=True)
    with (EVID / "e9/estados.jsonl").open("a", encoding="utf-8") as f:
        for l in linhas:
            f.write(json.dumps(l, ensure_ascii=False) + "\n")


if __name__ == "__main__":
    if "--estados" in sys.argv:
        estados()
    elif "--aplicar" in sys.argv:
        aplicar()
    elif "--conferir" in sys.argv:
        sys.exit(1 if conferir() else 0)
    else:
        validar()
