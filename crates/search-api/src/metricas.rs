// Métricas da busca. Os instrumentos são criados uma vez (OnceLock). Os atributos usam só
// conjuntos pequenos e fixos: nunca ID de usuário, de registro, de tarefa ou valor de filtro.

use std::sync::OnceLock;
use std::time::Duration;

use opentelemetry::metrics::{Counter, Histogram};
use opentelemetry::{KeyValue, global};

struct Instrumentos {
    busca: Histogram<f64>,
    banco: Histogram<f64>,
    candidatos: Counter<u64>,
    interrompidas: Counter<u64>,
}

fn instrumentos() -> &'static Instrumentos {
    static INSTRUMENTOS: OnceLock<Instrumentos> = OnceLock::new();
    INSTRUMENTOS.get_or_init(|| {
        let medidor = global::meter("atlas");
        Instrumentos {
            busca: medidor
                .f64_histogram("atlas.busca.duracao")
                .with_unit("s")
                .with_description("Duração da busca no servidor, por resultado")
                .build(),
            banco: medidor
                .f64_histogram("atlas.db.duracao")
                .with_unit("s")
                .with_description("Duração de cada operação de banco da busca")
                .build(),
            candidatos: medidor
                .u64_counter("atlas.busca.candidatos")
                .with_description("Candidatos examinados, por decisão de autorização")
                .build(),
            interrompidas: medidor
                .u64_counter("atlas.busca.interrompidas")
                .with_description("Buscas interrompidas pelo orçamento de candidatos")
                .build(),
        }
    })
}

/// Duração de uma busca, com o resultado (ok ou o nome do erro).
pub fn duracao_busca(resultado: &'static str, duracao: Duration) {
    instrumentos().busca.record(
        duracao.as_secs_f64(),
        &[KeyValue::new("busca.resultado", resultado)],
    );
}

/// Duração de uma operação de banco. `operacao` é um nome fixo: acquire, usuario_existe ou candidatos.
pub fn duracao_banco(operacao: &'static str, duracao: Duration) {
    instrumentos().banco.record(
        duracao.as_secs_f64(),
        &[KeyValue::new("db.operacao", operacao)],
    );
}

/// Quantos candidatos foram decididos, separados entre permitidos e negados.
pub fn candidatos(permitidos: u64, negados: u64) {
    let i = instrumentos();
    i.candidatos
        .add(permitidos, &[KeyValue::new("busca.decisao", "permitido")]);
    i.candidatos
        .add(negados, &[KeyValue::new("busca.decisao", "negado")]);
}

pub fn interrompida() {
    instrumentos().interrompidas.add(1, &[]);
}
