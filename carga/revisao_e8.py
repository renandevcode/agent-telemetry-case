#!/usr/bin/env python3
"""Revisão de cobertura da E8. Nada é gravado em arquivo.

Uso:
  python3 -I carga/revisao_e8.py              imprime, por resposta: pergunta, filtros,
                                              o que cada busca devolveu e a resposta.
  python3 -I carga/revisao_e8.py --contagens  imprime só números (sem texto de resposta):
                                              número sem fonte e "encontrei N" igual ao
                                              tamanho de página.

Estratos: listagem (ampla), sem resultado (sem_resultado), multipágina (multipagina).
Fonte dos números: o trace da tarefa (busca.registros e tool.search_records), não a
resposta do modelo. A busca não informa total; "página cheia" (20 registros, limite padrão)
é só indício de que pode haver mais.
"""
import json
import pathlib
import re
import subprocess
import sys
import time
import urllib.error
import urllib.request

RAIZ = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(RAIZ / "carga"))
import etapas_e8  # noqa: E402  (buscar: trace do Tempo pelo ID)

AGENTE = "http://127.0.0.1:8090"

# Cópias das duas funções do antigo carga/carga.py (removido ao migrar o driver para Rust).
# A regra é a mesma do crate carga (email_da_tarefa): 5 equipes e 10 posições.
def usuarios_por_email():
    saida = subprocess.run(
        ["docker", "compose", "exec", "-T", "postgres", "psql", "-U", "atlas", "-d", "crm", "-tAc",
         "SELECT email || '|' || id FROM users WHERE email LIKE 'usuario.t%'"],
        cwd=RAIZ, capture_output=True, text=True, check=True,
    ).stdout
    mapa = {}
    for linha in saida.splitlines():
        if "|" in linha:
            email, uid = linha.split("|", 1)
            mapa[email.strip()] = uid.strip()
    return mapa


def email_da_tarefa(ordem):
    equipe = ordem % 5 + 1
    posicao = (ordem // 5) % 10 + 1
    return f"usuario.t{equipe:02d}.u{posicao:02d}@example.invalid", equipe
LIMITE_PADRAO = 20
LIMITES_DE_PAGINA = (20, 100)  # limite padrão e máximo; o modelo pode escolher outro
ESTRATOS = [("listagem", "ampla", 4), ("sem resultado", "sem_resultado", 4), ("multipágina", "multipagina", 4)]
# Número (algarismo ou por extenso até cem) seguido de substantivo de contagem.
NUMEROS_EXTENSO = {w: n for n, w in enumerate(
    "zero um dois três quatro cinco seis sete oito nove dez onze doze treze quatorze quinze "
    "dezesseis dezessete dezoito dezenove vinte".split())}
NUMEROS_EXTENSO.update({"três": 3, "tres": 3, "quatorze": 14, "catorze": 14, "trinta": 30, "quarenta": 40,
                        "cinquenta": 50, "sessenta": 60, "setenta": 70, "oitenta": 80, "noventa": 90, "cem": 100})
CONTAGEM = re.compile(r"\b(\d+|" + "|".join(NUMEROS_EXTENSO) + r")\b\**\s*(?:registros|oportunidades|resultados|itens|casos)", re.I)
# Aviso de que há mais, em qualquer redação usual.
MAIS = re.compile(r"há mais|existem mais|ainda (?:há|existem)|mais (?:registros|páginas|resultados|oportunidades)|"
                  r"pr[óo]xim[ao]s? (?:p[áa]gina|registros|resultados)|pr[óo]xima p[áa]gina|cursor|restantes", re.I)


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
    try:
        with urllib.request.urlopen(pedido, timeout=300) as resp:
            return json.loads(resp.read())
    except urllib.error.HTTPError as erro:
        # O agente responde o status da falha no corpo (sem texto de resposta).
        try:
            corpo_erro = json.loads(erro.read())
        except ValueError:
            corpo_erro = {}
        return {"status": corpo_erro.get("status", f"http_{erro.code}"), "http": erro.code}


def buscas_do_trace(trace_id, esperado):
    """Por busca: filtros (só tipos, sem valores) e registros devolvidos.

    O trace pode chegar incompleto logo após a resposta: relê até bater com o número de
    buscas que a própria resposta informa (`esperado`). Se não bater, devolve None.
    """
    for _ in range(4):
        buscas = _ler_trace(trace_id)
        if buscas is not None and len(buscas) == esperado:
            return buscas
        time.sleep(5)
    return None


def _ler_trace(trace_id):
    trace = etapas_e8.buscar(trace_id) if trace_id else None
    if not trace:
        return None
    spans = []
    for rs in trace.get("batches", []):
        for ss in rs.get("scopeSpans", []):
            spans.extend(ss.get("spans", []))
    spans.sort(key=lambda s: int(s["startTimeUnixNano"]))
    buscas = []
    for s in spans:
        at = etapas_e8.atributos(s)
        if s["name"] == "tool.search_records":
            buscas.append({"filtros": at.get("tool.filters", ""), "resultado": int(at.get("tool.result_count", 0) or 0)})
        elif s["name"] == "busca.registros":
            if buscas and "retornados" not in buscas[-1]:
                buscas[-1]["retornados"] = int(at.get("busca.retornados", 0))
    return [{"filtros": b["filtros"], "retornados": b.get("retornados", b["resultado"])} for b in buscas]


def contagens_da_resposta(texto, buscas):
    """Números declarados (sem texto) comparados com o que as buscas devolveram."""
    declarados = [int(n) if n.isdigit() else NUMEROS_EXTENSO[n.lower()] for n in CONTAGEM.findall(texto or "")]
    devolvidos = [b["retornados"] for b in buscas]
    soma = sum(devolvidos)
    fontes = set(devolvidos) | {soma, 0}
    sem_fonte = sum(1 for n in declarados if n not in fontes)
    tamanho_pagina = sum(1 for n in declarados if n in LIMITES_DE_PAGINA and n in devolvidos)
    ha_mais = bool(MAIS.search(texto or ""))
    return {"numeros_no_texto": len(declarados), "declarados": declarados, "devolvidos": devolvidos, "sem_fonte": sem_fonte,
            "tamanho_de_pagina_como_total": tamanho_pagina, "diz_que_ha_mais": ha_mais}


def main():
    contagens = "--contagens" in sys.argv
    mapa = usuarios_por_email()
    totais = {"respostas": 0, "numero_sem_fonte": 0, "tamanho_de_pagina_como_total": 0, "respostas_com_busca_cheia_sem_aviso": 0}
    for numero, (rotulo, ordem, item) in enumerate(pergunta_por_estrato(), 1):
        email, equipe = email_da_tarefa(ordem)
        dados = perguntar(mapa[email], item["pergunta"])
        if "resposta" not in dados:
            totais["falhas"] = totais.get("falhas", 0) + 1
            print(f"#{numero:02d} estrato={rotulo} FALHA status={dados.get('status')} http={dados.get('http')}")
            continue
        buscas = buscas_do_trace(dados.get("trace_id"), dados.get("metricas", {}).get("buscas", 0))
        texto = dados.get("resposta") or ""
        if buscas is None:
            # Sem trace não há fonte para conferir: não conta como número sem fonte.
            totais["trace_indisponivel"] = totais.get("trace_indisponivel", 0) + 1
            if contagens:
                print(f"#{numero:02d} estrato={rotulo} trace_indisponivel buscas_informadas={dados.get('metricas', {}).get('buscas')}")
            continue
        c = contagens_da_resposta(texto, buscas)
        totais["respostas"] += 1
        totais["numero_sem_fonte"] += c["sem_fonte"]
        totais["tamanho_de_pagina_como_total"] += c["tamanho_de_pagina_como_total"]
        cheia = any(d in LIMITES_DE_PAGINA for d in c["devolvidos"]) and not c["diz_que_ha_mais"]
        totais["respostas_com_busca_cheia_sem_aviso"] += int(cheia)
        if contagens:
            print(f"#{numero:02d} estrato={rotulo} status={dados.get('status')} buscas={len(buscas)} numeros_no_texto={c['numeros_no_texto']} "
                  f"devolvidos={c['devolvidos']} declarados={c['declarados']} "
                  f"sem_fonte={c['sem_fonte']} tamanho_pagina_como_total={c['tamanho_de_pagina_como_total']} "
                  f"diz_ha_mais={c['diz_que_ha_mais']}")
            continue
        print("=" * 78)
        print(f"#{numero:02d}  estrato={rotulo}  equipe={equipe}  status={dados.get('status')}")
        print(f"PERGUNTA: {item['pergunta']}")
        for i, b in enumerate(buscas, 1):
            print(f"  busca {i}: filtros={b['filtros'] or '(nenhum)'}  registros devolvidos={b['retornados']}"
                  f"{'  (página cheia: pode haver mais)' if b['retornados'] in LIMITES_DE_PAGINA else ''}")
        print("RESPOSTA:")
        print(texto or "(sem texto de resposta)")
    print("=" * 78)
    print("Totais:", json.dumps(totais, ensure_ascii=False))
    if not contagens:
        print("Revisão: marque por resposta: responde ao pedido? | diz quantos achou? | "
              "avisa mais páginas? | inventa campo ou número?")


if __name__ == "__main__":
    main()
