#!/usr/bin/env python3
"""Revisão de cobertura da E8: imprime no terminal ~12 respostas estratificadas.

Uso: python3 -I carga/revisao_e8.py  (não grava nada em disco: o texto da resposta não é salvo).
Estratos: listagem (ampla), sem resultado (sem_resultado), multipágina (multipagina).
Usa as mesmas tarefas e usuários sintéticos do driver de carga (carga/carga.py).
O revisor registra só as contagens, no WORKLOG.
"""
import json
import pathlib
import sys
import urllib.request

RAIZ = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(RAIZ / "carga"))
import carga  # noqa: E402  (reusa usuarios_por_email e email_da_tarefa)

AGENTE = "http://127.0.0.1:8090"
ESTRATOS = [("listagem", "ampla", 4), ("sem resultado", "sem_resultado", 4), ("multipágina", "multipagina", 4)]


def pergunta_por_estrato():
    base = json.loads((RAIZ / "carga/conjuntos.json").read_text(encoding="utf-8"))["conjuntos"]["base"]
    escolhidas = []
    for rotulo, tipo, n in ESTRATOS:
        candidatas = [(ordem, x) for ordem, x in enumerate(base) if x["tipo"] == tipo][:n]
        escolhidas += [(rotulo, ordem, x) for ordem, x in candidatas]
    return escolhidas


def perguntar(uid, pergunta):
    corpo = json.dumps({"user_id": uid, "question": pergunta}).encode()
    pedido = urllib.request.Request(f"{AGENTE}/tasks", data=corpo, method="POST",
                                    headers={"content-type": "application/json"})
    with urllib.request.urlopen(pedido, timeout=300) as resp:
        return json.loads(resp.read())


def main():
    mapa = carga.usuarios_por_email()
    for numero, (rotulo, ordem, item) in enumerate(pergunta_por_estrato(), 1):
        email, equipe = carga.email_da_tarefa(ordem)
        dados = perguntar(mapa[email], item["pergunta"])
        print("=" * 78)
        print(f"#{numero:02d}  estrato={rotulo}  equipe={equipe}  status={dados.get('status')}")
        print(f"PERGUNTA: {item['pergunta']}")
        print("RESPOSTA:")
        print(dados.get("resposta") or "(sem texto de resposta)")
        print(f"[buscas={dados.get('metricas', {}).get('buscas')}  "
              f"chamadas={dados.get('metricas', {}).get('chamadas_modelo')}]")
    print("=" * 78)
    print("Revisão: marque por resposta (só contagens vão para o WORKLOG):")
    print("  responde ao pedido? | diz quantos achou? | avisa mais páginas? | inventa campo?")


if __name__ == "__main__":
    main()
