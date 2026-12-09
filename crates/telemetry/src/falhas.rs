//! Detecta perda de telemetria. Quando um exportador não consegue enviar, ou quando o lote
//! de spans estoura a fila e descarta, o SDK emite um evento `tracing` de nível WARN/ERROR
//! com alvo `opentelemetry*` e um nome fixo (ex.: `Export.Failed.NonRetryable`,
//! `BatchSpanProcessor.SpanDroppingStarted`). Este módulo conta esses eventos por sinal e
//! expõe a contagem como métrica. Não lê o conteúdo do evento: só o nome.

use std::sync::atomic::{AtomicU64, Ordering};

use opentelemetry::metrics::ObservableCounter;
use opentelemetry::{KeyValue, global};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer};

/// Sinais contados. A última posição é para eventos cujo nome não diz de qual sinal são.
pub const SINAIS: [&str; 4] = ["traces", "logs", "metricas", "desconhecido"];

// Um contador por sinal. Atômico porque o evento pode vir de qualquer thread.
static FALHAS: [AtomicU64; 4] = [
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
];

/// Contagem acumulada de falhas de um sinal, pelo índice de `SINAIS`.
pub fn contagem(indice: usize) -> u64 {
    FALHAS[indice].load(Ordering::Relaxed)
}

/// Índice do sinal, ou `None` se o evento não é de exportação, descarte ou envio.
fn classificar(nome: &str) -> Option<usize> {
    // "ExportSucceeded" também contém "Export": por isso o critério é a palavra de falha.
    let falha = nome.contains("Failed")
        || nome.contains("Error")
        || nome.contains("Dropping")
        || nome.contains("Dropped")
        || nome.contains("SendResultError");
    if !falha {
        return None;
    }
    Some(if nome.contains("Span") {
        0
    } else if nome.contains("Log") {
        1
    } else if nome.contains("Metric") || nome.contains("PeriodicReader") {
        2
    } else {
        3
    })
}

/// Camada do `tracing` que conta os eventos de falha do SDK. Não altera nada no fluxo.
pub struct DetectorDeFalhas;

impl<S: Subscriber> Layer<S> for DetectorDeFalhas {
    fn on_event(&self, evento: &Event<'_>, _contexto: Context<'_, S>) {
        let metadados = evento.metadata();
        if !metadados.target().starts_with("opentelemetry") {
            return;
        }
        // Em `tracing`, ERROR é menor que WARN: `<= WARN` pega os dois.
        if *metadados.level() > Level::WARN {
            return;
        }
        if let Some(indice) = classificar(metadados.name()) {
            FALHAS[indice].fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Expõe a contagem como contador observável, lido a cada exportação de métricas.
pub fn registrar_contagem() -> ObservableCounter<u64> {
    global::meter("atlas")
        .u64_observable_counter("atlas.telemetry.falhas_exportacao")
        .with_description("Falhas de exportação ou descartes do SDK, por sinal")
        .with_callback(|observador| {
            for (indice, sinal) in SINAIS.iter().enumerate() {
                observador.observe(contagem(indice), &[KeyValue::new("atlas.sinal", *sinal)]);
            }
        })
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nomes_de_falha_do_sdk_sao_classificados_por_sinal() {
        assert_eq!(
            classificar("BatchSpanProcessor.SpanDroppingStarted"),
            Some(0)
        );
        assert_eq!(classificar("BatchLogProcessor.Export.Error"), Some(1));
        assert_eq!(classificar("PeriodicReader.Export.Failed"), Some(2));
        assert_eq!(classificar("Export.Failed.NonRetryable"), Some(3));
        assert_eq!(classificar("SimpleLogProcessor.Emit.ExportError"), Some(1));
    }

    #[test]
    fn eventos_comuns_nao_contam_como_falha() {
        assert_eq!(classificar("TonicTracesClient.ExportSucceeded"), None);
        assert_eq!(classificar("TonicLogsClient.ExportStarted"), None);
        assert_eq!(classificar("SpanExporterBuilt"), None);
    }
}

#[cfg(test)]
mod exportacao {
    use super::*;
    use opentelemetry::trace::TracerProvider as _;
    use opentelemetry_sdk::error::{OTelSdkError, OTelSdkResult};
    use opentelemetry_sdk::trace::{SdkTracerProvider, SpanData, SpanExporter};
    use tracing_subscriber::layer::SubscriberExt;

    // Destino que recusa todo lote. O caminho até o detector é o do SDK de produção: o
    // processador em lote (o mesmo de `init`) recebe a falha e registra o evento de erro.
    #[derive(Debug)]
    struct DestinoRecusado;

    impl SpanExporter for DestinoRecusado {
        async fn export(&self, _lote: Vec<SpanData>) -> OTelSdkResult {
            Err(OTelSdkError::InternalFailure(
                "destino recusou o lote".into(),
            ))
        }
    }

    // Único teste deste módulo que instala assinante global: o worker do lote emite o evento
    // de falha em outra thread, onde um assinante da thread não chegaria.
    #[test]
    fn lote_recusado_pelo_destino_e_contado_como_perda_de_traces() {
        let provedor = SdkTracerProvider::builder()
            .with_batch_exporter(crate::privacidade::SpansSeguros(DestinoRecusado))
            .build();
        let assinante = tracing_subscriber::registry()
            .with(DetectorDeFalhas)
            .with(tracing_opentelemetry::layer().with_tracer(provedor.tracer("teste")));
        tracing::subscriber::set_global_default(assinante).expect("assinante global deste teste");

        let antes = contagem(0);
        tracing::info_span!("perda_de_teste").in_scope(|| {});
        let descarga = provedor.force_flush();
        assert!(descarga.is_err(), "o destino recusou o lote");
        assert!(
            contagem(0) > antes,
            "a falha de exportação de traces deveria ser contada"
        );
    }
}
