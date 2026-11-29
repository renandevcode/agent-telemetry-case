//! Propagação de contexto entre serviços pelo cabeçalho W3C `traceparent`.
//!
//! O agente injeta o contexto do span atual no pedido à busca; a busca lê o cabeçalho e faz
//! o span do pedido filho daquele. Assim um único trace_id cobre agente e busca.

use axum::http::{HeaderMap, HeaderName, HeaderValue};
use opentelemetry::propagation::{Extractor, Injector};
use opentelemetry::{Context, global};
use tracing::Span;
use tracing_opentelemetry::OpenTelemetrySpanExt;

// Leitura dos cabeçalhos de entrada, do jeito que o propagador espera.
struct Entrada<'a>(&'a HeaderMap);

impl Extractor for Entrada<'_> {
    fn get(&self, chave: &str) -> Option<&str> {
        self.0.get(chave)?.to_str().ok()
    }

    fn keys(&self) -> Vec<&str> {
        self.0.keys().map(HeaderName::as_str).collect()
    }
}

// Escrita dos cabeçalhos de saída.
struct Saida<'a>(&'a mut HeaderMap);

impl Injector for Saida<'_> {
    fn set(&mut self, chave: &str, valor: String) {
        // Valores do propagador W3C são hexadecimais: sempre válidos como cabeçalho. Um
        // valor inválido seria descartado sem quebrar o pedido, e o trace apenas não se liga.
        if let (Ok(nome), Ok(valor)) = (
            HeaderName::from_bytes(chave.as_bytes()),
            HeaderValue::from_str(&valor),
        ) {
            self.0.insert(nome, valor);
        }
    }
}

/// Contexto remoto contido nos cabeçalhos de um pedido recebido. Vazio se não houver `traceparent`.
pub fn contexto_do_pedido(cabecalhos: &HeaderMap) -> Context {
    global::get_text_map_propagator(|propagador| propagador.extract(&Entrada(cabecalhos)))
}

/// Cria o span de um pedido recebido, como filho do contexto que veio no cabeçalho.
pub fn span_do_pedido(span: &Span, cabecalhos: &HeaderMap) {
    // O erro só ocorre quando o span não está ativo (sem telemetria): o pedido segue normalmente.
    let _ = span.set_parent(contexto_do_pedido(cabecalhos));
}

/// Escreve no pedido de saída o `traceparent` do span atual.
pub fn injetar_contexto_atual(cabecalhos: &mut HeaderMap) {
    let contexto = Span::current().context();
    global::get_text_map_propagator(|propagador| {
        propagador.inject_context(&contexto, &mut Saida(cabecalhos));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use opentelemetry::trace::TraceContextExt;

    #[test]
    fn cabecalho_traceparent_e_lido_como_contexto_remoto() {
        global::set_text_map_propagator(
            opentelemetry_sdk::propagation::TraceContextPropagator::new(),
        );
        let mut cabecalhos = HeaderMap::new();
        cabecalhos.insert(
            "traceparent",
            HeaderValue::from_static("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"),
        );
        let contexto = contexto_do_pedido(&cabecalhos);
        assert_eq!(
            contexto.span().span_context().trace_id().to_string(),
            "4bf92f3577b34da6a3ce929d0e0e4736"
        );
    }

    #[test]
    fn pedido_sem_traceparent_nao_tem_contexto() {
        global::set_text_map_propagator(
            opentelemetry_sdk::propagation::TraceContextPropagator::new(),
        );
        let contexto = contexto_do_pedido(&HeaderMap::new());
        assert!(!contexto.span().span_context().is_valid());
    }
}
