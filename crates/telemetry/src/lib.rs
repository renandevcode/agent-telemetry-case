//! Configuração dos três sinais OpenTelemetry: traces, métricas e logs.
//!
//! Os três são exportados por OTLP/HTTP. O endereço vem da variável padrão
//! `OTEL_EXPORTER_OTLP_ENDPOINT`, lida pelo próprio exportador. Logs saem só
//! pelo OTLP, sem stdout, para não haver dupla ingestão.
//!
//! Operações de infraestrutura (inicialização e encerramento) abrem spans
//! próprios com `ops.category = "infra"`. Assim não se misturam com tarefas.

use opentelemetry::global;
use opentelemetry::trace::TracerProvider as _;
use opentelemetry_appender_tracing::layer::OpenTelemetryTracingBridge;
use opentelemetry_otlp::{LogExporter, MetricExporter, SpanExporter};
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::logs::SdkLoggerProvider;
use opentelemetry_sdk::metrics::SdkMeterProvider;
use opentelemetry_sdk::trace::SdkTracerProvider;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// Guarda os três providers para que sejam encerrados com `shutdown`.
pub struct Telemetry {
    tracer_provider: SdkTracerProvider,
    meter_provider: SdkMeterProvider,
    logger_provider: SdkLoggerProvider,
}

/// Configura os três sinais e instala o subscriber global do `tracing`.
///
/// Deve ser chamada uma única vez, dentro do runtime do Tokio.
pub fn init(service_name: &'static str) -> Result<Telemetry, Box<dyn std::error::Error>> {
    let resource = Resource::builder().with_service_name(service_name).build();

    // Traces: exportação em lotes, para não bloquear a requisição.
    let span_exporter = SpanExporter::builder().with_http().build()?;
    let tracer_provider = SdkTracerProvider::builder()
        .with_batch_exporter(span_exporter)
        .with_resource(resource.clone())
        .build();
    let tracer = tracer_provider.tracer(service_name);

    // Métricas: leitura periódica do SDK e envio por OTLP.
    let metric_exporter = MetricExporter::builder().with_http().build()?;
    let meter_provider = SdkMeterProvider::builder()
        .with_periodic_exporter(metric_exporter)
        .with_resource(resource.clone())
        .build();
    global::set_meter_provider(meter_provider.clone());

    // Logs: a ponte do tracing envia cada evento como LogRecord com o contexto do span atual.
    let log_exporter = LogExporter::builder().with_http().build()?;
    let logger_provider = SdkLoggerProvider::builder()
        .with_batch_exporter(log_exporter)
        .with_resource(resource)
        .build();

    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .with(tracing_opentelemetry::layer().with_tracer(tracer))
        .with(OpenTelemetryTracingBridge::new(&logger_provider))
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

        if let Err(error) = self.tracer_provider.shutdown() {
            eprintln!("falha ao exportar traces no encerramento: {error}");
        }
        if let Err(error) = self.meter_provider.shutdown() {
            eprintln!("falha ao exportar métricas no encerramento: {error}");
        }
        if let Err(error) = self.logger_provider.shutdown() {
            eprintln!("falha ao exportar logs no encerramento: {error}");
        }
    }
}
