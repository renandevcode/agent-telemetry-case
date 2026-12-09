//! Lista de permissão de atributos por sinal. É uma lista de permissão, não de bloqueio:
//! chave que não está aqui não sai da aplicação. O teste de privacidade do agente e o da
//! busca conferem cada chave capturada contra estas listas.
//!
//! Regras (plano, seção 7): nunca pergunta, resposta, conteúdo do CRM, ID de registro, nome
//! ou e-mail de usuário, nem valor livre de filtro. Usuário só como referência HMAC, e só
//! em trace e log. Métrica nunca tem ID de tarefa, usuário, registro ou valor livre.

/// Sinal de telemetria a que uma chave pertence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sinal {
    Span,
    Log,
    Metrica,
}

/// Atributos que as bibliotecas acrescentam sozinhas: `otel.*` do tracing-opentelemetry,
/// caminho e linha do código, ID e nome da thread, tempo ocupado e ocioso. Não carregam
/// dado de usuário; o caminho do arquivo é o do código-fonte.
pub const AUTOMATICOS: &[&str] = &[
    "otel.kind",
    "otel.status_code",
    "otel.tracing_event_count",
    "code.file.path",
    "code.module.name",
    "code.line.number",
    "thread.id",
    "busy_ns",
    "idle_ns",
    "target",
    "service.name",
    "service.instance.id",
];

/// Atributos de span: identificadores de correlação, contagens, duração e categorias.
pub const SPAN: &[&str] = &[
    "ops.category",
    "task.id",
    "task.status",
    "task.llm_calls",
    "task.search_calls",
    "task.retries",
    "llm.model",
    "llm.attempt",
    "llm.outcome",
    "llm.http_status",
    "llm.erro_categoria",
    "llm.tokens_entrada",
    "llm.tokens_saida",
    "llm.tokens_cache",
    "llm.tokens_raciocinio",
    "llm.custo",
    "llm.generation_id",
    "llm.finish_reason",
    "search.attempt",
    "search.outcome",
    "retry.target",
    "retry.number",
    "retry.delay_ms",
    "retry.reason",
    "tool.name",
    "tool.filters",
    "tool.outcome",
    "tool.result_count",
    "busca.examinados",
    "busca.retornados",
    "busca.negados",
    "busca.interrompida",
    "busca.checks",
    "busca.resultado",
    "db.operacao",
    "db.linhas",
    "authorization.resultado",
    "authorization.http_status",
    "authorization.erro_categoria",
    "openfga.operation",
    "openfga.allowed",
    "request.id",
    "modo",
    "probe.kind",
    "erro.categoria",
    "trace.origem",
];

/// Campos de log além dos de span. Mensagem fixa, nunca texto livre de usuário.
pub const LOG: &[&str] = &[
    "task.status",
    "llm.calls",
    "search.calls",
    "erro.categoria",
    "retry.target",
    "addr",
    "modo",
    "tuplas",
    "service.name",
    "request.id",
    "task.id",
    "times",
    "usuarios",
    "registros",
    "publicos",
    "divergencia",
    "crm",
    "openfga",
];

/// Atributos de métrica. Conjuntos pequenos e fixos; sem ID, usuário ou valor livre.
pub const METRICA: &[&str] = &[
    "uso.campo",
    "uso.disponibilidade",
    "ops.category",
    "task.status",
    "llm.outcome",
    "llm.token_tipo",
    "llm.finish_reason",
    "retry.target",
    "search.outcome",
    "busca.resultado",
    "busca.decisao",
    "authorization.resultado",
    "db.operacao",
    "probe.kind",
    "atlas.sinal",
    "otel.evento",
];

/// Diz se uma chave pode sair pelo sinal indicado.
pub fn permitida(sinal: Sinal, chave: &str) -> bool {
    if sinal != Sinal::Metrica && AUTOMATICOS.contains(&chave) {
        return true;
    }
    match sinal {
        Sinal::Span => SPAN.contains(&chave),
        Sinal::Log => LOG.contains(&chave),
        Sinal::Metrica => METRICA.contains(&chave),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identificador_de_usuario_nunca_entra_em_metrica() {
        for chave in [
            "user.id",
            "usuario",
            "user_id",
            "task.id",
            "record.id",
            "llm.generation_id",
        ] {
            assert!(
                !permitida(Sinal::Metrica, chave),
                "{chave} não pode ser métrica"
            );
        }
    }

    #[test]
    fn texto_livre_nunca_entra_em_nenhum_sinal() {
        for sinal in [Sinal::Span, Sinal::Log, Sinal::Metrica] {
            for chave in [
                "question",
                "pergunta",
                "resposta",
                "texto",
                "description",
                "email",
            ] {
                assert!(
                    !permitida(sinal, chave),
                    "{chave} não pode sair ({sinal:?})"
                );
            }
        }
    }
}
