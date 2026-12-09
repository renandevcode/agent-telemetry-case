// Métricas do agente. Instrumentos criados uma vez. Atributos: só conjuntos fixos (resultado,
// tipo de token, alvo de retentativa). Nunca ID de tarefa, usuário, registro ou pergunta.
//
// Custo: só é registrado quando o provedor informa `usage.cost`. Ausente significa
// indisponível, e não entra como zero no contador.

use std::sync::OnceLock;
use std::time::Duration;

use opentelemetry::metrics::{Counter, Histogram, UpDownCounter};
use opentelemetry::{KeyValue, global};

struct Instrumentos {
    tarefa_duracao: Histogram<f64>,
    tarefa_total: Counter<u64>,
    llm_duracao: Histogram<f64>,
    llm_tokens: Counter<u64>,
    llm_custo: Counter<f64>,
    llm_finalizacao: Counter<u64>,
    resposta_final: Counter<u64>,
    busca_duracao: Histogram<f64>,
    retentativas: Counter<u64>,
    aceitas: Counter<u64>,
    finalizadas: Counter<u64>,
    em_andamento: UpDownCounter<i64>,
    finalizacao_nao_confirmada: Counter<u64>,
    desconhecidas: Counter<u64>,
    duracao_ciclo: Histogram<f64>,
    cobertura_uso: Counter<u64>,
}

/// Resultados de tarefa conhecidos. Cada um começa com série zerada (ver `instrumentos`).
const STATUS_DE_TAREFA: [&str; 6] = [
    "ok",
    "limite_chamadas_modelo",
    "argumento_invalido",
    "falha_dependencia",
    "timeout_total",
    "usuario_invalido",
];

/// Cria os instrumentos e as séries zeradas. Chamar uma vez no arranque.
pub fn iniciar() {
    instrumentos();
}

fn instrumentos() -> &'static Instrumentos {
    static INSTRUMENTOS: OnceLock<Instrumentos> = OnceLock::new();
    INSTRUMENTOS.get_or_init(|| {
        let medidor = global::meter("atlas");
        let instrumentos = Instrumentos {
            aceitas: medidor.u64_counter("atlas.tarefa.aceitas").with_description("Aceitações confirmadas no registro durável; não reconstruído após reinício").build(),
            finalizadas: medidor.u64_counter("atlas.tarefa.finalizadas").with_description("Conclusões confirmadas no registro durável").build(),
            em_andamento: medidor.i64_up_down_counter("atlas.tarefa.em_andamento").with_description("Handlers aceitos ainda ativos nesta instância").build(),
            finalizacao_nao_confirmada: medidor.u64_counter("atlas.tarefa.finalizacao_nao_confirmada").with_description("Handler encerrado sem confirmação da conclusão durável; não equivale a falha do modelo").build(),
            desconhecidas: medidor.u64_counter("atlas.tarefa.resultados_desconhecidos").with_description("Tarefas vencidas reconciliadas sem conclusão confirmada").build(),
            duracao_ciclo: medidor.f64_histogram("atlas.tarefa.aceita_ate_final").with_unit("s").with_description("Da aceitação até a conclusão persistidas; distinta da duração histórica do executor").build(),
            cobertura_uso: medidor.u64_counter("atlas.llm.uso_cobertura").with_description("Uma observação por campo por tentativa: disponível ou indisponível; não é quantidade de tokens").build(),
            tarefa_duracao: medidor
                .f64_histogram("atlas.tarefa.duracao")
                .with_unit("s")
                .with_description("Duração de cada tarefa do agente, por resultado")
                .build(),
            tarefa_total: medidor
                .u64_counter("atlas.tarefa.total")
                .with_description("Tarefas concluídas, por resultado")
                .build(),
            llm_duracao: medidor
                .f64_histogram("atlas.llm.duracao")
                .with_unit("s")
                .with_description("Duração de cada tentativa ao modelo, por resultado")
                .build(),
            llm_tokens: medidor
                .u64_counter("atlas.llm.tokens")
                .with_description("Tokens informados pelo provedor, por tipo")
                .build(),
            llm_finalizacao: medidor
                .u64_counter("atlas.llm.finalizacao")
                .with_description("Respostas do modelo por motivo de término (conjunto fixo)")
                .build(),
            resposta_final: medidor
                .u64_counter("atlas.resposta.final")
                .with_description("Respostas finais da tarefa, por motivo de término")
                .build(),
            llm_custo: medidor
                .f64_counter("atlas.llm.custo_usd")
                .with_unit("USD")
                .with_description("Custo cobrado informado pelo provedor; só soma quando informado")
                .build(),
            busca_duracao: medidor
                .f64_histogram("atlas.busca_cliente.duracao")
                .with_unit("s")
                .with_description(
                    "Duração de cada chamada à busca vista pelo agente, por resultado",
                )
                .build(),
            retentativas: medidor
                .u64_counter("atlas.retentativas")
                .with_description("Retentativas feitas, por alvo")
                .build(),
        };
        // Série zerada no início: sem isso, a primeira falha de cada processo some do
        // `increase()` do Prometheus (a série nasce já com valor). Não muda a contagem.
        for status in STATUS_DE_TAREFA {
            instrumentos.finalizadas.add(0, &[KeyValue::new("task.status", status)]);
            instrumentos.tarefa_total.add(
                0,
                &[
                    KeyValue::new("ops.category", "task"),
                    KeyValue::new("task.status", status),
                ],
            );
        }
        instrumentos.aceitas.add(0, &[]);
        instrumentos.em_andamento.add(0, &[]);
        instrumentos.finalizacao_nao_confirmada.add(0, &[]);
        instrumentos.desconhecidas.add(0, &[]);
        for campo in ["entrada", "saida", "cache", "raciocinio", "custo"] {
            for disponibilidade in ["disponivel", "indisponivel"] {
                for resultado in ["ok", "erro_transitorio", "erro_permanente", "interrompida"] {
                    instrumentos.cobertura_uso.add(0, &[
                        KeyValue::new("uso.campo", campo),
                        KeyValue::new("uso.disponibilidade", disponibilidade),
                        KeyValue::new("llm.outcome", resultado),
                    ]);
                }
            }
        }
        for motivo in ["stop", "length", "outro"] {
            instrumentos
                .resposta_final
                .add(0, &[KeyValue::new("llm.finish_reason", motivo)]);
        }
        instrumentos
    })
}

/// O guard mede handlers locais; uma queda abrupta é reconciliada pelo registro,
/// não por Drop. IDs ficam fora de todas as labels.
pub struct TarefaAceita {
    finalizada: bool,
}

impl TarefaAceita {
    pub fn nova() -> Self {
        instrumentos().aceitas.add(1, &[]);
        instrumentos().em_andamento.add(1, &[]);
        Self { finalizada: false }
    }

    pub fn concluir(&mut self, status: &'static str, segundos: f64) {
        self.finalizada = true;
        instrumentos()
            .finalizadas
            .add(1, &[KeyValue::new("task.status", status)]);
        instrumentos()
            .duracao_ciclo
            .record(segundos, &[KeyValue::new("task.status", status)]);
    }
}

impl Drop for TarefaAceita {
    fn drop(&mut self) {
        instrumentos().em_andamento.add(-1, &[]);
        if !self.finalizada {
            instrumentos().finalizacao_nao_confirmada.add(1, &[]);
        }
    }
}

pub fn desconhecidas(n: u64) {
    if n > 0 {
        instrumentos().desconhecidas.add(n, &[]);
    }
}

/// Inclui cancelamento por deadline: cada tentativa iniciada contribui uma vez
/// para o denominador, mesmo se o future for descartado antes de receber usage.
pub struct CoberturaTentativa {
    pub uso: crate::openrouter::Uso,
    pub resultado: &'static str,
}

impl CoberturaTentativa {
    pub fn nova() -> Self {
        Self {
            uso: crate::openrouter::Uso::default(),
            resultado: "interrompida",
        }
    }
}

impl Drop for CoberturaTentativa {
    fn drop(&mut self) {
        for (campo, presente) in [
            ("entrada", self.uso.tokens_entrada.is_some()),
            ("saida", self.uso.tokens_saida.is_some()),
            ("cache", self.uso.tokens_cache.is_some()),
            ("raciocinio", self.uso.tokens_raciocinio.is_some()),
            ("custo", self.uso.custo.is_some()),
        ] {
            instrumentos().cobertura_uso.add(
                1,
                &[
                    KeyValue::new("uso.campo", campo),
                    KeyValue::new(
                        "uso.disponibilidade",
                        if presente {
                            "disponivel"
                        } else {
                            "indisponivel"
                        },
                    ),
                    KeyValue::new("llm.outcome", self.resultado),
                ],
            );
        }
    }
}

/// Uma tarefa terminou. `ops.category=task` separa das operações de infraestrutura.
pub fn tarefa(status: &'static str, duracao: Duration) {
    let i = instrumentos();
    let atributos = [
        KeyValue::new("ops.category", "task"),
        KeyValue::new("task.status", status),
    ];
    i.tarefa_duracao.record(duracao.as_secs_f64(), &atributos);
    i.tarefa_total.add(1, &atributos);
}

/// Uma tentativa ao modelo terminou.
pub fn llm(resultado: &'static str, duracao: Duration) {
    instrumentos().llm_duracao.record(
        duracao.as_secs_f64(),
        &[KeyValue::new("llm.outcome", resultado)],
    );
}

/// Tokens de uma resposta, só quando o provedor informou o valor.
pub fn tokens(tipo: &'static str, quantos: Option<u64>) {
    if let Some(quantos) = quantos {
        instrumentos()
            .llm_tokens
            .add(quantos, &[KeyValue::new("llm.token_tipo", tipo)]);
    }
}

/// Motivo de término de uma resposta do modelo: stop, length, tool_calls ou outro.
pub fn finalizacao(motivo: &'static str) {
    instrumentos()
        .llm_finalizacao
        .add(1, &[KeyValue::new("llm.finish_reason", motivo)]);
}

pub fn resposta_final(motivo: &'static str) {
    instrumentos()
        .resposta_final
        .add(1, &[KeyValue::new("llm.finish_reason", motivo)]);
}

/// Custo cobrado de uma resposta, quando informado.
pub fn custo(usd: Option<f64>) {
    if let Some(usd) = usd {
        instrumentos().llm_custo.add(usd, &[]);
    }
}

/// Uma chamada à busca terminou.
pub fn busca(resultado: &'static str, duracao: Duration) {
    instrumentos().busca_duracao.record(
        duracao.as_secs_f64(),
        &[KeyValue::new("search.outcome", resultado)],
    );
}

/// Uma retentativa foi feita, para `llm` ou `search`.
pub fn retentativa(alvo: &'static str) {
    instrumentos()
        .retentativas
        .add(1, &[KeyValue::new("retry.target", alvo)]);
}
