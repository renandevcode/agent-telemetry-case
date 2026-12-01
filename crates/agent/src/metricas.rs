// Métricas do agente. Instrumentos criados uma vez. Atributos: só conjuntos fixos (resultado,
// tipo de token, alvo de retentativa). Nunca ID de tarefa, usuário, registro ou pergunta.
//
// Custo: só é registrado quando o provedor informa `usage.cost`. Ausente significa
// indisponível, e não entra como zero no contador.

use std::sync::OnceLock;
use std::time::Duration;

use opentelemetry::metrics::{Counter, Histogram};
use opentelemetry::{KeyValue, global};

struct Instrumentos {
    tarefa_duracao: Histogram<f64>,
    tarefa_total: Counter<u64>,
    llm_duracao: Histogram<f64>,
    llm_tokens: Counter<u64>,
    llm_custo: Counter<f64>,
    llm_finalizacao: Counter<u64>,
    busca_duracao: Histogram<f64>,
    retentativas: Counter<u64>,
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
            instrumentos.tarefa_total.add(
                0,
                &[
                    KeyValue::new("ops.category", "task"),
                    KeyValue::new("task.status", status),
                ],
            );
        }
        instrumentos
    })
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
