-- Registro operacional, sem pergunta, resposta, usuário ou conteúdo do CRM.
-- request_id é correlação, não chave de idempotência: pedidos repetidos continuam distintos.
CREATE TABLE IF NOT EXISTS agent_task_runs (
    id UUID PRIMARY KEY,
    request_id UUID NOT NULL,
    instance_id UUID NOT NULL,
    trace_id TEXT,
    aceita_em TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    prazo_em TIMESTAMPTZ NOT NULL,
    finalizada_em TIMESTAMPTZ,
    estado TEXT NOT NULL DEFAULT 'em_andamento'
        CHECK (estado IN ('em_andamento', 'concluida', 'resultado_desconhecido')),
    resultado TEXT CHECK (resultado IN (
        'ok', 'limite_chamadas_modelo', 'argumento_invalido',
        'falha_dependencia', 'timeout_total', 'usuario_invalido'
    )),
    uso JSONB,
    CHECK (prazo_em >= aceita_em),
    CHECK (finalizada_em IS NULL OR finalizada_em >= aceita_em),
    CHECK (uso IS NULL OR (jsonb_typeof(uso) = 'object' AND
        uso - ARRAY['tokens_entrada','tokens_saida','tokens_cache','tokens_raciocinio','custo']::text[] = '{}'::jsonb)),
    CHECK (trace_id IS NULL OR trace_id ~ '^[0-9a-f]{32}$'),
    CHECK (
        (estado = 'em_andamento' AND finalizada_em IS NULL AND resultado IS NULL AND uso IS NULL)
        OR (estado = 'concluida' AND finalizada_em IS NOT NULL AND resultado IS NOT NULL AND uso IS NOT NULL)
        OR (estado = 'resultado_desconhecido' AND finalizada_em IS NOT NULL AND resultado IS NULL AND uso IS NULL)
    )
);
CREATE INDEX IF NOT EXISTS agent_task_runs_request_idx ON agent_task_runs (request_id);
CREATE INDEX IF NOT EXISTS agent_task_runs_coorte_idx ON agent_task_runs (aceita_em);
CREATE INDEX IF NOT EXISTS agent_task_runs_pendentes_idx ON agent_task_runs (prazo_em)
    WHERE estado = 'em_andamento';
