// As análises continuam em Python. O teste fica no Cargo para verificar o método
// estatístico usado na entrega, sem rede e sem regravar as evidências.
fn verificar_python(codigo: &str) {
    let raiz = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let resultado = std::process::Command::new("python3")
        .args(["-I", "-c", codigo])
        .arg(raiz)
        .output()
        .expect("Python 3 necessário para as análises");
    assert!(
        resultado.status.success(),
        "{}",
        String::from_utf8_lossy(&resultado.stderr)
    );
}

#[test]
fn decomposicao_nao_duplica_retries_nem_intervalos_sobrepostos() {
    verificar_python(
        r#"
import base64, json, pathlib, runpy, sys
raiz = pathlib.Path(sys.argv[1])
m = runpy.run_path(str(raiz / 'carga/etapas.py'))
def span(i, nome, inicio, fim):
    return {'spanId': base64.b64encode(i.to_bytes(8, 'big')).decode(), 'name': nome,
            'startTimeUnixNano': str(inicio * 1000000), 'endTimeUnixNano': str(fim * 1000000)}
def trace(spans):
    return {'batches': [{'scopeSpans': [{'spans': spans}]}]}
spans = [span(1, 'agent.task', 0, 100), span(2, 'llm.call', 0, 40),
         span(3, 'tool.search_records', 30, 80), span(4, 'retry.wait', 45, 55),
         span(5, 'retry.wait', 85, 90)]
e = m['etapas'](trace(spans))
assert e['total_ms'] == 100 and e['llm_ms'] == 40 and e['busca_ms'] == 50
assert e['retry_wait_ms'] == 15 and e['retry_fora_etapas_ms'] == 5
assert e['llm_fora_busca_ms'] == 30 and e['sobreposicao_llm_busca_ms'] == 10
assert e['resto_ms'] == 15
assert sum(e[k] for k in ('llm_fora_busca_ms', 'busca_ms', 'retry_fora_etapas_ms', 'resto_ms')) == 100
# Retry totalmente dentro da busca não pode diminuir o residual.
sem_retry_interno = m['etapas'](trace([s for s in spans if s['name'] != 'retry.wait' or s['startTimeUnixNano'] == '85000000']))
assert e['resto_ms'] == sem_retry_interno['resto_ms']
# A união também trata intervalos contidos, adjacentes e fora da tarefa.
assert m['uniao_ns']([(0, 10), (2, 3), (10, 20)]) == 20
e = m['etapas'](trace([span(1, 'agent.task', 10, 20), span(2, 'llm.call', 0, 30)]))
assert e['llm_ms'] == 10 and e['resto_ms'] == 0
assert m['etapas'](trace([]))['sem_trace'] is True
# As tabelas recalculam em memória, sem confiar no residual histórico gravado.
tabela = runpy.run_path(str(raiz / 'carga/tabela.py'))
for rodada in ('base-c1', 'base-c5'):
    etapas = tabela['carregar_etapas'](raiz / 'evidence/e6' / rodada)
    assert len(etapas) == 25
    for e in etapas:
        assert abs(sum(e[k] for k in ('llm_fora_busca_ms', 'busca_ms', 'retry_fora_etapas_ms', 'resto_ms')) - e['total_ms']) <= .003
assert tabela['composicao_conjuntos']()['base'] == {'total': 25, 'por_tipo': {'estreita': 6, 'ampla': 7, 'sem_resultado': 5, 'multipagina': 7}}
"#,
    );
}

#[test]
fn banco_pondera_chamadas_e_nao_inventa_percentis_individuais() {
    verificar_python(
        r#"
import pathlib, runpy, sys
m = runpy.run_path(str(pathlib.Path(sys.argv[1]) / 'carga/resumo_etapas_busca.py'))
def linha(total, n):
    return {'pedido_ms': 100, 'authorization_ms': 80, 'checks_n': 0, 'checks_ms': [],
            'latencia_cliente_s': .1, 'db_ms': {'query': total}, 'db_contagem': {'query': n}}
linhas = [linha(10, 1), linha(90, 9)]
r = m['resumir_linhas'](linhas)
assert r['db_ms_medio_por_chamada']['query'] == 10
linhas = [linha(10, 1), linha(90, 3)]
r = m['resumir_linhas'](linhas)
assert r['db_ms_medio_por_chamada']['query'] == 25  # (10 + 90) / (1 + 3), não (10 + 30) / 2
assert r['db_media_por_requisicao_ms_p95']['query'] == 30
assert r['db_ms_p95_por_chamada']['query'] is None
linhas[0]['db_chamadas_ms'] = {'query': [10]}
linhas[1]['db_chamadas_ms'] = {'query': [20, 30, 40]}
assert m['resumir_linhas'](linhas)['db_ms_p95_por_chamada']['query'] == 40
vazio = m['resumir_linhas']([{'ausente': True}])
assert vazio['traces_ausentes'] == 1 and vazio['pedido_servidor_ms_p50'] is None
assert vazio['check_ms_p95'] is None
"#,
    );
}

#[test]
fn e8_explicita_falhas_exclusoes_e_limites_do_pareamento() {
    verificar_python(
        r#"
import pathlib, runpy, sys
m = runpy.run_path(str(pathlib.Path(sys.argv[1]) / 'carga/analise_e8.py'))
assert m['assinatura']({}) is None
assert m['assinatura']({'buscas': [{'retornados': 1}]}) is None
assert m['assinatura']({'buscas': []}) == ()
# Mesmas contagens colidem mesmo com filtros e registros diferentes: assinatura não é identidade.
a = {'buscas': [{'retornados': 1, 'examinados': 2, 'filtro': 'a', 'id': 'a'}]}
b = {'buscas': [{'retornados': 1, 'examinados': 2, 'filtro': 'b', 'id': 'b'}]}
assert m['assinatura'](a) == m['assinatura'](b)
for c, n, falhas in [(1, 44, 0), (5, 43, 1)]:
    r = m['analise_pareada'](c)
    assert r['candidatos_a_par'] == 50 and r['pares'] == n and r['excluidos'] == 50 - n
    assert sum(x['motivo'] == 'falha_em_um_lado' for x in r['exclusoes']) == falhas
    assert 'não comprova' in r['limite']
r = m['resumo_variante'](['B1-c5-r1', 'B1-c5-r2'])
assert r['tarefas_total'] == 50 and r['tarefas_falhas'] == 1
assert r['consumo_falhas']['soma_conhecida']['custo'] == .00175308
assert r['consumo_falhas']['completo'] is False
assert r['consumo_falhas']['chamadas_sem_campo']['custo'] == 1
assert r['consumo_todas_tarefas']['soma_conhecida']['custo'] > r['custo_usd_spans']
r = m['resumo_variante'](['A2-c5-r2-saldo-falhou'])
assert r['tarefas_falhas'] == 25 and r['tarefas_ok'] == 0
assert r['tarefa_p50_s'] is None and r['llm_ms_p50'] is None
assert r['consumo_falhas']['chamadas_sem_campo']['custo'] == 25
"#,
    );
}

#[test]
fn mediana_convencional_e_p95_por_posto_em_todos_os_analisadores() {
    let raiz = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let resultado = std::process::Command::new("python3")
        .args([
            "-I",
            "-c",
            r#"
import pathlib, runpy, sys
raiz = pathlib.Path(sys.argv[1])
for nome in ['tabela', 'analise_e7', 'analise_e7_c', 'analise_e8',
             'resumo_carga_busca', 'resumo_etapas_busca', 'etapas_busca']:
    m = runpy.run_path(str(raiz / 'carga' / (nome + '.py')))
    pct = m.get('pct', m.get('p'))
    assert pct(list(range(1, 101)), .95) == 95, nome
    assert pct(list(range(1, 51)), .5) == 25.5, nome
    assert pct([10, 0], .5) == 5, nome
    assert pct([], .5) is None, nome
    assert pct([], .95) is None, nome
    assert pct(list(range(1, 26)), .95) == 24, nome
    assert pct([7], .95) == 7, nome
    assert pct([5, 1, 3, 2, 4], 1) == 5, nome
"#,
        ])
        .arg(raiz)
        .output()
        .expect("Python 3 necessário para as análises");
    assert!(
        resultado.status.success(),
        "{}",
        String::from_utf8_lossy(&resultado.stderr)
    );
}

#[test]
fn analise_preserva_uso_indisponivel_e_reproduz_pareamento_historico() {
    let raiz = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let resultado = std::process::Command::new("python3")
        .args(["-I", "-c", r#"
import pathlib, runpy, sys, statistics, tempfile, json
raiz = pathlib.Path(sys.argv[1])
m = runpy.run_path(str(raiz / 'carga/analise_e8.py'))
for campo in ('entrada', 'saida', 'cache', 'custo'):
    try:
        m['numero']({campo: None}, campo)
    except ValueError:
        pass
    else:
        raise AssertionError('ausência virou zero: ' + campo)
assert m['numero']({'saida': '0'}, 'saida') == 0
assert m['numero']({'custo': '0.00012'}, 'custo', float) == 0.00012
# IC usa o mesmo posto mais próximo dos percentis descritivos.
assert m['bootstrap_ic']([1], statistics.mean) == (1, 1)
for variante, rodadas in m['RODADAS'].items():
    resumo = m['resumo_variante'](rodadas)
    duracoes = []
    for rodada in rodadas:
        tarefas = [json.loads(l) for l in (raiz / 'evidence/e8' / rodada / 'tarefas.jsonl').read_text().splitlines()]
        duracoes.extend(t['duracao_cliente_s'] for t in tarefas if t['status'] == 'ok')
    import math
    assert resumo['tarefa_p95_s'] == round(sorted(duracoes)[math.ceil(.95 * len(duracoes)) - 1], 3)
    assert resumo['tarefa_p50_s'] == round(statistics.median(duracoes), 3)
assert m['analise_pareada'](1)['pares'] == 44
assert m['analise_pareada'](5)['pares'] == 43
assert m['custo_equivalente_pareado'](1)['d_eq_usd_media_por_tarefa'] < 0
assert m['custo_equivalente_pareado'](5)['d_eq_usd_media_por_tarefa'] < 0
# Correspondência não pode esconder duplicatas nem traces de outra tarefa.
with tempfile.TemporaryDirectory() as pasta:
    p = pathlib.Path(pasta)
    (p / 'fixture').mkdir()
    tarefa = {'ordem': 0, 'status': 'ok', 'trace_id': 'a'}
    etapa = dict(tarefa, llm=[{'saida': '1'}])
    globals_carregar = m['carregar'].__globals__
    original_e8 = globals_carregar['E8']
    globals_carregar['E8'] = p
    try:
        for tarefas, etapas in [([tarefa, tarefa], [etapa]),
                                ([tarefa], [dict(etapa, trace_id='b')]),
                                ([tarefa], []),
                                ([tarefa], [dict(etapa, llm=[])])]:
            for nome, linhas in [('tarefas', tarefas), ('etapas', etapas)]:
                (p / 'fixture' / (nome + '.jsonl')).write_text(''.join(json.dumps(x) + '\n' for x in linhas))
            try:
                m['carregar']('fixture')
            except ValueError:
                pass
            else:
                raise AssertionError('evidência inconsistente foi aceita')
    finally:
        globals_carregar['E8'] = original_e8
# Um corpo completo de exatamente 512 tokens não comprova truncamento.
originais = m['resumo_variante'].__globals__['carregar']
def fixture(_):
    return {0: {'llm': [{'ms': 1, 'entrada': '0', 'cache': '0', 'saida': '512', 'custo': '0', 'finish_reason': 'stop'}]}}, {0: {'status': 'ok', 'duracao_cliente_s': 1}}
m['resumo_variante'].__globals__['carregar'] = fixture
assert m['resumo_variante'](['fixture'])['finais_truncadas'] == 0
m['resumo_variante'].__globals__['carregar'] = originais
# Picos de memória são comparados em bytes, inclusive na troca de unidade.
s = runpy.run_path(str(raiz / 'carga/resumo_carga_busca.py'))
assert s['memoria_em_bytes']('1GiB') > s['memoria_em_bytes']('999MiB')
assert s['memoria_em_bytes']('100MiB') > s['memoria_em_bytes']('99MiB')
with tempfile.TemporaryDirectory() as pasta:
    p = pathlib.Path(pasta)
    (p / 'stats.log').write_text('0|agent|1%|99MiB / 2GiB\n1|agent|2%|100MiB / 2GiB\n2|agent|1%|1GiB / 2GiB\n3|agent|1%|999MiB / 2GiB\n')
    assert s['stats'](p)['agent']['mem_max'] == '1GiB'
"#])
        .arg(raiz)
        .output()
        .expect("Python 3 necessário para as análises");
    assert!(
        resultado.status.success(),
        "{}",
        String::from_utf8_lossy(&resultado.stderr)
    );
}
