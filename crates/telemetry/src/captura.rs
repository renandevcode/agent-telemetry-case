//! Captura em memória dos três sinais, só para testes automáticos. Compilada apenas com a
//! feature `testing`, que nenhum binário de produção ativa.
//!
//! Serve para provar, sem custo e sem rede, o que de fato sairia para o Grafana: a árvore de
//! spans, os atributos, os logs e as métricas. Os testes conferem cada chave com a lista de
//! permissão e procuram marcadores sensíveis em todos os sinais.

use std::sync::OnceLock;

use opentelemetry::global;
use opentelemetry::trace::TracerProvider as _;
use opentelemetry_appender_tracing::layer::OpenTelemetryTracingBridge;
use opentelemetry_sdk::logs::{InMemoryLogExporter, SdkLoggerProvider};
use opentelemetry_sdk::metrics::{InMemoryMetricExporter, PeriodicReader, SdkMeterProvider};
use opentelemetry_sdk::propagation::TraceContextPropagator;
use opentelemetry_sdk::trace::{InMemorySpanExporter, SdkTracerProvider};
use tracing_subscriber::layer::SubscriberExt;

use crate::permitidos::{self, Sinal};

/// Spans e logs da thread de teste. Métricas ficam num provedor global do processo.
pub struct Captura {
    pub spans: InMemorySpanExporter,
    pub logs: InMemoryLogExporter,
    // Mantidos vivos: os exportadores só recebem dados enquanto os provedores existirem.
    _tracer_provider: SdkTracerProvider,
    _logger_provider: SdkLoggerProvider,
}

// O provedor global de métricas só pode ser definido uma vez por processo. Por isso é
// compartilhado: quem lê as métricas filtra pelos atributos que o próprio teste gerou.
static METRICAS: OnceLock<(SdkMeterProvider, InMemoryMetricExporter)> = OnceLock::new();

fn metricas() -> &'static (SdkMeterProvider, InMemoryMetricExporter) {
    METRICAS.get_or_init(|| {
        let exportador = InMemoryMetricExporter::default();
        let provedor = SdkMeterProvider::builder()
            .with_view(crate::privacidade::vista_metricas)
            .with_reader(PeriodicReader::builder(exportador.clone()).build())
            .build();
        global::set_meter_provider(provedor.clone());
        (provedor, exportador)
    })
}

impl Captura {
    /// Instala a captura para a thread atual. O guard devolvido desfaz a instalação ao sair do escopo.
    pub fn iniciar() -> (Captura, tracing::subscriber::DefaultGuard) {
        Self::iniciar_com_filtro(true)
    }

    /// Apenas controle positivo do detector de vazamentos: ignora a fronteira de produção.
    pub fn iniciar_sem_filtro() -> (Captura, tracing::subscriber::DefaultGuard) {
        Self::iniciar_com_filtro(false)
    }

    fn iniciar_com_filtro(filtrar: bool) -> (Captura, tracing::subscriber::DefaultGuard) {
        metricas();
        // Mesmo propagador do `init` de produção, para o `traceparent` sair nos testes também.
        global::set_text_map_propagator(TraceContextPropagator::new());
        let spans = InMemorySpanExporter::default();
        let builder = SdkTracerProvider::builder();
        let tracer_provider = if filtrar {
            builder
                .with_simple_exporter(crate::privacidade::SpansSeguros(spans.clone()))
                .build()
        } else {
            builder.with_simple_exporter(spans.clone()).build()
        };
        let logs = InMemoryLogExporter::default();
        let builder = SdkLoggerProvider::builder();
        let logger_provider = if filtrar {
            builder
                .with_simple_exporter(crate::privacidade::LogsSeguros(logs.clone()))
                .build()
        } else {
            builder.with_simple_exporter(logs.clone()).build()
        };
        let tracer = tracer_provider.tracer("teste");
        let assinante = tracing_subscriber::registry()
            .with(tracing_opentelemetry::layer().with_tracer(tracer))
            .with(OpenTelemetryTracingBridge::new(&logger_provider))
            .with(crate::falhas::DetectorDeFalhas);
        let guard = tracing::subscriber::set_default(assinante);
        (
            Captura {
                spans,
                logs,
                _tracer_provider: tracer_provider,
                _logger_provider: logger_provider,
            },
            guard,
        )
    }

    /// Soma dos valores de um contador, nos pontos cujo atributo tem o valor dado.
    /// Os testes olham a diferença antes/depois, porque o provedor é do processo inteiro.
    pub fn soma(&self, metrica: &str, atributo: Option<(&str, &str)>) -> f64 {
        let (provedor, exportador) = metricas();
        let _ = provedor.force_flush();
        let Ok(recursos) = exportador.get_finished_metrics() else {
            return 0.0;
        };
        let mut total = 0.0;
        // Cada exportação guarda o acumulado completo: somar lotes contaria o mesmo valor várias vezes.
        for recurso in recursos.iter().rev().take(1) {
            for escopo in recurso.scope_metrics() {
                for metrica_lida in escopo.metrics() {
                    if metrica_lida.name() == metrica {
                        total += soma_do_dado(metrica_lida.data(), atributo);
                    }
                }
            }
        }
        total
    }

    /// Todo o texto que sai pelos três sinais: nomes, chaves e valores. Procura-se nele marcador.
    pub fn texto_exportado(&self) -> String {
        let mut texto = String::new();
        for span in self.spans.get_finished_spans().unwrap_or_default() {
            // Inclui status, eventos, links e escopo: só olhar atributos esconderia vazamentos.
            texto.push_str(&format!("{span:?}"));
        }
        for log in self.logs.get_emitted_logs().unwrap_or_default() {
            texto.push_str(&format!("{log:?}"));
        }
        for (nome, chave, valor) in self.atributos_de_metricas() {
            texto.push_str(&format!(" {nome} {chave}={valor}"));
        }
        let (_, exportador) = metricas();
        // Também cobre instrumentos sem labels, recursos e escopos das métricas.
        texto.push_str(&format!("{:?}", exportador.get_finished_metrics()));
        texto
    }

    /// Chaves exportadas que a lista de permissão não autoriza, com o sinal de origem.
    pub fn chaves_fora_da_lista(&self) -> Vec<String> {
        let mut fora = Vec::new();
        for span in self.spans.get_finished_spans().unwrap_or_default() {
            for kv in &span.attributes {
                if !permitidos::permitida(Sinal::Span, kv.key.as_str()) {
                    fora.push(format!("span:{}", kv.key.as_str()));
                }
            }
        }
        for log in self.logs.get_emitted_logs().unwrap_or_default() {
            for (chave, _) in log.record.attributes_iter() {
                if !permitidos::permitida(Sinal::Log, chave.as_str()) {
                    fora.push(format!("log:{}", chave.as_str()));
                }
            }
        }
        for (_, chave, _) in self.atributos_de_metricas() {
            if !permitidos::permitida(Sinal::Metrica, &chave) {
                fora.push(format!("metrica:{chave}"));
            }
        }
        fora.sort();
        fora.dedup();
        fora
    }

    /// Todos os pares (instrumento, chave, valor) exportados até agora.
    pub fn atributos_de_metricas(&self) -> Vec<(String, String, String)> {
        let (provedor, exportador) = metricas();
        let _ = provedor.force_flush();
        let mut saida = Vec::new();
        let Ok(recursos) = exportador.get_finished_metrics() else {
            return saida;
        };
        // Cada exportação guarda o acumulado completo: o último lote basta.
        for recurso in recursos.iter().rev().take(1) {
            for escopo in recurso.scope_metrics() {
                for metrica in escopo.metrics() {
                    let nome = metrica.name().to_string();
                    for par in pares_do_dado(metrica.data()) {
                        saida.push((nome.clone(), par.0, par.1));
                    }
                }
            }
        }
        saida
    }
}

// Pares chave/valor de todos os pontos de dados de uma métrica, qualquer que seja o tipo.
fn pares_do_dado(
    dado: &opentelemetry_sdk::metrics::data::AggregatedMetrics,
) -> Vec<(String, String)> {
    use opentelemetry_sdk::metrics::data::{AggregatedMetrics, MetricData};
    fn de<T>(md: &MetricData<T>) -> Vec<(String, String)> {
        let mut pares = Vec::new();
        let mut acrescentar = |atributos: &mut dyn Iterator<Item = &opentelemetry::KeyValue>| {
            for kv in atributos {
                pares.push((kv.key.as_str().to_string(), kv.value.as_str().to_string()));
            }
        };
        match md {
            MetricData::Gauge(g) => {
                for p in g.data_points() {
                    acrescentar(&mut p.attributes());
                }
            }
            MetricData::Sum(s) => {
                for p in s.data_points() {
                    acrescentar(&mut p.attributes());
                }
            }
            MetricData::Histogram(h) => {
                for p in h.data_points() {
                    acrescentar(&mut p.attributes());
                }
            }
            MetricData::ExponentialHistogram(e) => {
                for p in e.data_points() {
                    acrescentar(&mut p.attributes());
                }
            }
        }
        pares
    }
    match dado {
        AggregatedMetrics::F64(md) => de(md),
        AggregatedMetrics::U64(md) => de(md),
        AggregatedMetrics::I64(md) => de(md),
    }
}

fn soma_do_dado(
    dado: &opentelemetry_sdk::metrics::data::AggregatedMetrics,
    filtro: Option<(&str, &str)>,
) -> f64 {
    use opentelemetry_sdk::metrics::data::{AggregatedMetrics, MetricData};
    // Sem filtro, soma todos os pontos; com filtro, só os que têm o atributo com o valor dado.
    fn de_u64(md: &MetricData<u64>, filtro: Option<(&str, &str)>) -> f64 {
        match md {
            MetricData::Sum(soma) => soma
                .data_points()
                .filter(|p| casa(p.attributes(), filtro))
                .map(|p| p.value() as f64)
                .sum(),
            _ => 0.0,
        }
    }
    fn de_f64(md: &MetricData<f64>, filtro: Option<(&str, &str)>) -> f64 {
        match md {
            MetricData::Sum(soma) => soma
                .data_points()
                .filter(|p| casa(p.attributes(), filtro))
                .map(|p| p.value())
                .sum(),
            _ => 0.0,
        }
    }
    match dado {
        AggregatedMetrics::U64(md) => de_u64(md, filtro),
        AggregatedMetrics::F64(md) => de_f64(md, filtro),
        AggregatedMetrics::I64(MetricData::Sum(soma)) => soma
            .data_points()
            .filter(|p| casa(p.attributes(), filtro))
            .map(|p| p.value() as f64)
            .sum(),
        AggregatedMetrics::I64(_) => 0.0,
    }
}

// Verdadeiro se não há filtro, ou se algum atributo tem a chave e o valor pedidos.
fn casa<'a>(
    atributos: impl Iterator<Item = &'a opentelemetry::KeyValue>,
    filtro: Option<(&str, &str)>,
) -> bool {
    match filtro {
        None => true,
        Some((chave, valor)) => atributos
            .into_iter()
            .any(|kv| kv.key.as_str() == chave && kv.value.as_str() == valor),
    }
}
