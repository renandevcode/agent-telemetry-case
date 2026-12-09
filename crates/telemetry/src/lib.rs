//! Configuração dos três sinais OpenTelemetry: traces, métricas e logs.
//!
//! Os três são exportados por OTLP/HTTP. O endereço vem da variável padrão
//! `OTEL_EXPORTER_OTLP_ENDPOINT`, lida pelo próprio exportador. Logs saem só
//! pelo OTLP, sem stdout, para não haver dupla ingestão.
//!
//! Operações de infraestrutura (inicialização e encerramento) abrem spans
//! próprios com `ops.category = "infra"`. Assim não se misturam com tarefas.
//!
//! Módulos: `permitidos` (lista de atributos aceitos por sinal), `falhas` (detecta perda
//! de exportação) e `captura` (captura em memória para testes, com a feature `testing`).

#[cfg(feature = "testing")]
pub mod captura;
pub mod falhas;
pub mod permitidos;
pub mod privacidade;

use opentelemetry::global;
use opentelemetry::metrics::ObservableCounter;
use opentelemetry::trace::TracerProvider as _;
use opentelemetry_appender_tracing::layer::OpenTelemetryTracingBridge;
use opentelemetry_otlp::{LogExporter, MetricExporter, SpanExporter};
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::logs::SdkLoggerProvider;
use opentelemetry_sdk::metrics::{PeriodicReader, SdkMeterProvider};
use opentelemetry_sdk::propagation::TraceContextPropagator;
use opentelemetry_sdk::trace::SdkTracerProvider;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// Guarda os três providers para que sejam encerrados com `shutdown`.
pub struct Telemetry {
    tracer_provider: SdkTracerProvider,
    meter_provider: SdkMeterProvider,
    logger_provider: SdkLoggerProvider,
    // Mantido vivo: soltar o instrumento cancela a leitura da contagem de falhas.
    _falhas: ObservableCounter<u64>,
}

/// Configura os três sinais e instala o subscriber global do `tracing`.
///
/// Deve ser chamada uma única vez, dentro do runtime do Tokio.
pub fn init(service_name: &'static str) -> Result<Telemetry, Box<dyn std::error::Error>> {
    // Identidade desta execução: PID mais instante de início. Sem ela, duas execuções do mesmo
    // serviço (ex.: o agente e um teste) gravariam a mesma série de métrica e uma sobrescreveria a outra.
    let instancia = format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    // Não incorporar OTEL_RESOURCE_ATTRIBUTES: pode conter dados livres nos três sinais.
    let resource = Resource::builder_empty()
        .with_service_name(service_name)
        .with_attribute(opentelemetry::KeyValue::new(
            "service.instance.id",
            instancia,
        ))
        .build();

    // Propagação W3C (`traceparent`). Sem isto o agente não consegue levar o trace à busca.
    global::set_text_map_propagator(TraceContextPropagator::new());

    // Traces: exportação em lotes, para não bloquear a requisição.
    let span_exporter = SpanExporter::builder().with_http().build()?;
    let tracer_provider = SdkTracerProvider::builder()
        .with_batch_exporter(privacidade::SpansSeguros(span_exporter))
        .with_resource(resource.clone())
        .build();
    let tracer = tracer_provider.tracer(service_name);

    // Métricas: leitura periódica do SDK e envio por OTLP.
    let metric_exporter = MetricExporter::builder().with_http().build()?;
    let meter_provider = SdkMeterProvider::builder()
        .with_view(privacidade::vista_metricas)
        .with_reader(
            PeriodicReader::builder(metric_exporter)
                .with_interval(std::time::Duration::from_secs(10))
                .build(),
        )
        .with_resource(resource.clone())
        .build();
    global::set_meter_provider(meter_provider.clone());
    let falhas = falhas::registrar_contagem();

    // Logs: a ponte do tracing envia cada evento como LogRecord com o contexto do span atual.
    let log_exporter = LogExporter::builder().with_http().build()?;
    let logger_provider = SdkLoggerProvider::builder()
        .with_batch_exporter(privacidade::LogsSeguros(log_exporter))
        .with_resource(resource)
        .build();

    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .with(tracing_opentelemetry::layer().with_tracer(tracer))
        .with(OpenTelemetryTracingBridge::new(&logger_provider))
        .with(falhas::DetectorDeFalhas)
        .try_init()?;

    let startup = tracing::info_span!(
        "ops.startup",
        "ops.category" = "infra",
        "service.name" = service_name
    );
    startup.in_scope(|| tracing::info!("serviço iniciado"));

    Ok(Telemetry {
        tracer_provider,
        meter_provider,
        logger_provider,
        _falhas: falhas,
    })
}

impl Telemetry {
    /// Registra o encerramento e envia o que ainda está em memória.
    ///
    /// A ordem importa: o span e o log de encerramento precisam estar
    /// fechados antes de os exportadores serem desligados.
    pub fn shutdown(self) {
        let span = tracing::info_span!("ops.shutdown", "ops.category" = "infra");
        span.in_scope(|| tracing::info!("serviço encerrando"));
        drop(span);

        if self.tracer_provider.shutdown().is_err() {
            eprintln!("falha ao exportar traces no encerramento");
        }
        if self.meter_provider.shutdown().is_err() {
            eprintln!("falha ao exportar métricas no encerramento");
        }
        if self.logger_provider.shutdown().is_err() {
            eprintln!("falha ao exportar logs no encerramento");
        }
    }
}
