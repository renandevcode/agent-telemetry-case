//! Fronteira de exportação: remove atributos desconhecidos de spans, rejeita logs
//! fora do contrato e filtra labels antes de agregar métricas. Os wrappers usam o
//! trait do SDK e um parâmetro de tipo para aplicar EXATAMENTE a mesma política ao
//! OTLP de produção e aos exportadores em memória dos testes.

use crate::permitidos::{self, Sinal};
use opentelemetry::{Key, logs::AnyValue};
use opentelemetry_sdk::logs::{LogBatch, LogExporter};
use opentelemetry_sdk::metrics::{Aggregation, Instrument, InstrumentKind, Stream};
use opentelemetry_sdk::trace::{SpanData, SpanExporter};
use opentelemetry_sdk::{Resource, error::OTelSdkResult};
use std::time::Duration;

#[derive(Debug)]
pub struct SpansSeguros<E>(pub E);

impl<E: SpanExporter> SpanExporter for SpansSeguros<E> {
    async fn export(&self, mut lote: Vec<SpanData>) -> OTelSdkResult {
        for span in &mut lote {
            // `otel.name` pode trocar o nome por texto livre antes do exportador.
            // Conservamos o span e seus IDs mesmo quando a biblioteca usa nome dinâmico.
            if !NOMES_DE_SPAN.contains(&span.name.as_ref()) {
                span.name = "operacao.externa".into();
            }
            span.attributes
                .retain(|kv| permitidos::permitida(Sinal::Span, kv.key.as_str()));
            // Eventos podem repetir mensagens livres. Os logs estruturados já registram
            // conclusões e erros; não exportamos essa segunda cópia nem atributos de links.
            span.events.events.clear();
            span.links.links.clear();
            if matches!(span.status, opentelemetry::trace::Status::Error { .. }) {
                span.status = opentelemetry::trace::Status::error("");
            }
        }
        self.0.export(lote).await
    }
    fn set_resource(&mut self, recurso: &Resource) {
        self.0.set_resource(recurso);
    }
    fn force_flush(&self) -> OTelSdkResult {
        self.0.force_flush()
    }
    fn shutdown_with_timeout(&self, prazo: Duration) -> OTelSdkResult {
        self.0.shutdown_with_timeout(prazo)
    }
}

const NOMES_DE_SPAN: &[&str] = &[
    "registro.aceitar",
    "registro.concluir",
    "ops.registro",
    "agent.task",
    "llm.call",
    "tool.search_records",
    "search.request",
    "busca.requisicao",
    "busca.registros",
    "db.acquire",
    "db.query",
    "authorization.phase",
    "authorization.check",
    "openfga.check",
    "retry.wait",
    "ops.startup",
    "ops.shutdown",
    "ops.listen",
    "ops.probe",
    "ops.seed",
];

// Corpos são mensagens literais da aplicação, não textos livres de bibliotecas/usuários.
const MENSAGENS: &[&str] = &[
    "serviço iniciado",
    "serviço encerrando",
    "escutando HTTP",
    "tarefa concluída",
    "tarefa não concluída",
    "search-api terminou com erro",
    "autorização indisponível; busca abortada",
    "falha de banco na busca",
    "seed terminou com erro",
    "carga do CRM concluída",
    "relações gravadas no OpenFGA",
    "conjunto de acesso divergente",
    "log sem shutdown",
    "registro de tarefa indisponível",
];

#[derive(Debug)]
pub struct LogsSeguros<E>(pub E);

impl<E: LogExporter> LogExporter for LogsSeguros<E> {
    async fn export(&self, lote: LogBatch<'_>) -> OTelSdkResult {
        // O SDK 0.33 não permite remover atributos de SdkLogRecord. Falha fechada:
        // um registro com campo desconhecido é rejeitado inteiro, preservando os demais.
        let seguros: Vec<_> = lote
            .iter()
            .filter(|(registro, _)| {
                let corpo_permitido = match registro.body() {
                    Some(AnyValue::String(texto)) => MENSAGENS.contains(&texto.as_str()),
                    _ => false,
                };
                corpo_permitido
                    && registro
                        .attributes_iter()
                        .all(|(chave, _)| permitidos::permitida(Sinal::Log, chave.as_str()))
            })
            .collect();
        if seguros.is_empty() {
            return Ok(());
        }
        self.0.export(LogBatch::new(&seguros)).await
    }
    fn set_resource(&mut self, recurso: &Resource) {
        self.0.set_resource(recurso);
    }
    fn shutdown_with_timeout(&self, prazo: Duration) -> OTelSdkResult {
        self.0.shutdown_with_timeout(prazo)
    }
}

pub fn vista_metricas(instrumento: &Instrument) -> Option<Stream> {
    let mut stream = Stream::builder().with_allowed_attribute_keys(
        permitidos::METRICA
            .iter()
            .copied()
            .map(Key::from_static_str),
    );
    if instrumento.kind() == InstrumentKind::Histogram && instrumento.unit() == "s" {
        // Inclui exatamente o SLO de 6 s. Antes só havia buckets de 5 e 10 s.
        stream = stream.with_aggregation(Aggregation::ExplicitBucketHistogram {
            boundaries: vec![
                0.001, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0,
                10.0, 15.0, 30.0, 60.0, 120.0,
            ],
            record_min_max: true,
        });
    }
    stream.build().ok()
}

#[cfg(all(test, feature = "testing"))]
mod testes {
    use super::*;
    use opentelemetry::{KeyValue, metrics::MeterProvider};
    use opentelemetry_sdk::metrics::data::{AggregatedMetrics, MetricData};
    use opentelemetry_sdk::metrics::{InMemoryMetricExporter, PeriodicReader, SdkMeterProvider};

    #[test]
    fn histograma_exportado_separa_valores_no_limite_de_seis_segundos() {
        let exportador = InMemoryMetricExporter::default();
        let provedor = SdkMeterProvider::builder()
            .with_view(vista_metricas)
            .with_reader(PeriodicReader::builder(exportador.clone()).build())
            .build();
        let histograma = provedor
            .meter("teste")
            .f64_histogram("atlas.tarefa.duracao")
            .with_unit("s")
            .build();
        for valor in [5.9, 6.0, 6.1] {
            histograma.record(
                valor,
                &[
                    KeyValue::new("task.status", "ok"),
                    KeyValue::new("question", "MARCA-PERGUNTA"),
                    KeyValue::new("task.id", "MARCA-ID"),
                ],
            );
        }
        provedor.force_flush().expect("exportação local");
        let lotes = exportador.get_finished_metrics().expect("métricas");
        let metrica = lotes
            .last()
            .expect("lote")
            .scope_metrics()
            .next()
            .expect("escopo")
            .metrics()
            .next()
            .expect("histograma");
        let AggregatedMetrics::F64(MetricData::Histogram(histograma)) = metrica.data() else {
            panic!("esperado histograma explícito");
        };
        let pontos: Vec<_> = histograma.data_points().collect();
        assert_eq!(
            pontos.len(),
            1,
            "labels proibidas removidas antes da agregação"
        );
        let ponto = pontos[0];
        let indice = ponto
            .bounds()
            .position(|limite| limite == 6.0)
            .expect("bucket 6 s");
        let contagens: Vec<_> = ponto.bucket_counts().collect();
        assert_eq!(contagens[..=indice].iter().sum::<u64>(), 2);
        assert_eq!(ponto.count(), 3);
        assert!(
            ponto
                .attributes()
                .all(|kv| kv.key.as_str() == "task.status")
        );
        assert!(!format!("{lotes:?}").contains("MARCA-"));
    }
}
