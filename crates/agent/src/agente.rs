// Loop de tool calling. Envia a conversa ao modelo, executa as ferramentas que ele pede e
// devolve cada resultado associado ao `tool_call_id`, até uma resposta final ou um limite.
//
// Dinheiro e tempo são contados aqui: cada tentativa ao modelo e cada busca conta, mesmo
// as que falham, porque podem ter custado. Os limites vêm de `Config`.

use std::time::Instant;

use serde_json::{Value, json};
use tracing::Instrument;
use uuid::Uuid;

use crate::config::{self, Config};
use crate::ferramenta::{self, Argumentos, ErroBusca};
use crate::metricas;
use crate::openrouter::{self, ErroModelo, RespostaModelo, Totais};
use crate::rede;

pub const PROMPT_SISTEMA: &str = "Você responde perguntas sobre registros do CRM. Para isso use a ferramenta search_records. Responda só com o que a ferramenta devolver; se não houver registros, diga isso. Responda em português, de forma curta: diga quantos registros vieram nesta página, nunca o total, porque a busca não informa o total; resuma os principais em uma ou duas frases e, se houver mais páginas, diga que há mais e qual é o próximo passo.";

#[derive(Clone)]
pub struct Estado {
    pub http: reqwest::Client,
    pub config: Config,
    // None só nos testes locais do loop; a inicialização de produção exige o banco.
    pub registro: Option<crate::registro::Registro>,
}

/// Resultado final da tarefa. Os códigos são os que a API expõe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    LimiteChamadasModelo,
    ArgumentoInvalido,
    FalhaDependencia,
    TimeoutTotal,
    UsuarioInvalido,
}

impl Status {
    pub fn codigo(self) -> &'static str {
        match self {
            Status::Ok => "ok",
            Status::LimiteChamadasModelo => "limite_chamadas_modelo",
            Status::ArgumentoInvalido => "argumento_invalido",
            Status::FalhaDependencia => "falha_dependencia",
            Status::TimeoutTotal => "timeout_total",
            Status::UsuarioInvalido => "usuario_invalido",
        }
    }

    pub fn mensagem(self) -> &'static str {
        match self {
            Status::Ok => "",
            Status::LimiteChamadasModelo => {
                "limite de chamadas ao modelo atingido antes da resposta final"
            }
            Status::ArgumentoInvalido => "o modelo enviou argumentos inválidos mais de uma vez",
            Status::FalhaDependencia => "dependência indisponível; nenhuma resposta foi inventada",
            Status::TimeoutTotal => "tempo total da tarefa esgotado",
            Status::UsuarioInvalido => "usuário inválido",
        }
    }
}

/// Contadores da tarefa. Ficam em `&mut` para sobreviver ao timeout total.
#[derive(Debug)]
pub struct Contagem {
    pub chamadas_modelo: u64,
    pub buscas: u64,
    pub argumentos_invalidos: u64,
    pub retentativas: u64,
    pub totais: Totais,
    modelo_em_voo: bool,
    /// IDs de registros que a busca devolveu ao modelo. Existe só para o teste de isolamento
    /// verificar a permissão. Nunca vai para a resposta, para log ou para a telemetria.
    pub ids_devolvidos: Vec<Uuid>,
}

impl Contagem {
    fn nova() -> Self {
        Contagem {
            chamadas_modelo: 0,
            buscas: 0,
            argumentos_invalidos: 0,
            retentativas: 0,
            totais: Totais::zerado(),
            modelo_em_voo: false,
            ids_devolvidos: Vec::new(),
        }
    }
}

pub struct Execucao {
    pub status: Status,
    pub resposta: Option<String>,
    /// Motivo curto e sem conteúdo, quando houve falha de dependência.
    pub motivo: Option<String>,
    pub contagem: Contagem,
}

// Como a tarefa terminou. Vira `Execucao` no fim de `executar`.
enum Fim {
    Resposta(String),
    Limite,
    ArgumentoInvalido,
    Dependencia(String),
    Usuario,
    Tempo,
}

/// Executa uma tarefa de ponta a ponta, respeitando o tempo total.
pub async fn executar(estado: &Estado, usuario: Uuid, pergunta: &str) -> Execucao {
    let mut contagem = Contagem::nova();
    let limite = estado.config.timeout_total;
    let inicio = Instant::now();
    let fim =
        match tokio::time::timeout(limite, rodar(estado, usuario, pergunta, &mut contagem)).await {
            Ok(fim) => fim,
            Err(_) => {
                if contagem.modelo_em_voo {
                    contagem.totais.marcar_indisponivel();
                }
                Fim::Tempo
            }
        };

    let (status, resposta, motivo) = match fim {
        Fim::Resposta(texto) => (Status::Ok, Some(texto), None),
        Fim::Limite => (Status::LimiteChamadasModelo, None, None),
        Fim::ArgumentoInvalido => (Status::ArgumentoInvalido, None, None),
        Fim::Dependencia(m) => (Status::FalhaDependencia, None, Some(m)),
        Fim::Usuario => (Status::UsuarioInvalido, None, None),
        Fim::Tempo => (Status::TimeoutTotal, None, None),
    };
    // O span da tarefa (criado em http.rs) leva o resultado e as contagens. Dependência
    // indisponível e timeout são erro operacional; limite e argumento inválido não são.
    let span_tarefa = tracing::Span::current();
    span_tarefa.record("task.status", status.codigo());
    span_tarefa.record("task.llm_calls", contagem.chamadas_modelo);
    span_tarefa.record("task.search_calls", contagem.buscas);
    span_tarefa.record("task.retries", contagem.retentativas);
    if matches!(status, Status::FalhaDependencia | Status::TimeoutTotal) {
        span_tarefa.record("otel.status_code", "ERROR");
    }
    metricas::tarefa(status.codigo(), inicio.elapsed());

    // Log de conclusão: estado e contagens, nunca pergunta, resposta ou conteúdo do CRM.
    if status == Status::Ok {
        tracing::info!(
            task.status = status.codigo(),
            llm.calls = contagem.chamadas_modelo,
            search.calls = contagem.buscas,
            "tarefa concluída"
        );
    } else {
        tracing::warn!(
            task.status = status.codigo(),
            llm.calls = contagem.chamadas_modelo,
            search.calls = contagem.buscas,
            "tarefa não concluída"
        );
    }
    Execucao {
        status,
        resposta,
        motivo,
        contagem,
    }
}

async fn rodar(estado: &Estado, usuario: Uuid, pergunta: &str, contagem: &mut Contagem) -> Fim {
    let mut mensagens = vec![
        json!({"role": "system", "content": PROMPT_SISTEMA}),
        json!({"role": "user", "content": pergunta}),
    ];
    loop {
        let corpo = openrouter::corpo(&estado.config, &mensagens);
        let resposta = match chamar_modelo(estado, contagem, &corpo).await {
            Ok(r) => r,
            Err(fim) => return fim,
        };
        let RespostaModelo { mensagem, .. } = resposta;
        // Guarda a mensagem como veio: as tool_calls precisam estar no histórico.
        let chamadas: Vec<Value> = mensagem["tool_calls"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        mensagens.push(mensagem.clone());

        if chamadas.is_empty() {
            return match mensagem["content"].as_str() {
                Some(texto) if !texto.trim().is_empty() => {
                    metricas::resposta_final(resposta.motivo_fim);
                    Fim::Resposta(texto.to_string())
                }
                _ => Fim::Dependencia("modelo não devolveu texto".into()),
            };
        }

        // Várias tool calls na mesma resposta: cada uma recebe seu próprio resultado.
        for chamada in &chamadas {
            let Some(id) = chamada["id"].as_str() else {
                return Fim::Dependencia("tool call sem id".into());
            };
            let conteudo = match executar_ferramenta(estado, usuario, chamada, contagem).await {
                Ok(valor) => valor,
                Err(fim) => return fim,
            };
            mensagens.push(json!({
                "role": "tool",
                "tool_call_id": id,
                "content": conteudo.to_string(),
            }));
        }
    }
}

// Uma tentativa ao modelo por vez. Falha transitória tenta de novo até o limite de
// retentativas; o limite de chamadas vale para tentativas também.
async fn chamar_modelo(
    estado: &Estado,
    contagem: &mut Contagem,
    corpo: &Value,
) -> Result<RespostaModelo, Fim> {
    let mut retentativas = 0;
    loop {
        if contagem.chamadas_modelo >= estado.config.max_chamadas_modelo {
            return Err(Fim::Limite);
        }
        contagem.chamadas_modelo += 1;
        let span = tracing::info_span!(
            "llm.call",
            "llm.model" = config::MODELO,
            "llm.attempt" = contagem.chamadas_modelo,
            "llm.outcome" = tracing::field::Empty,
            "llm.tokens_entrada" = tracing::field::Empty,
            "llm.tokens_saida" = tracing::field::Empty,
            "llm.tokens_cache" = tracing::field::Empty,
            "llm.tokens_raciocinio" = tracing::field::Empty,
            "llm.custo" = tracing::field::Empty,
            "llm.generation_id" = tracing::field::Empty,
            "llm.finish_reason" = tracing::field::Empty,
            "llm.http_status" = tracing::field::Empty,
            "llm.erro_categoria" = tracing::field::Empty,
            "otel.status_code" = tracing::field::Empty
        );
        let inicio = Instant::now();
        let mut cobertura = metricas::CoberturaTentativa::nova();
        contagem.modelo_em_voo = true;
        let resultado = openrouter::chamar(&estado.http, &estado.config, corpo)
            .instrument(span.clone())
            .await;
        contagem.modelo_em_voo = false;
        cobertura.resultado = match &resultado {
            Ok(resposta) => {
                cobertura.uso = resposta.uso;
                "ok"
            }
            Err(ErroModelo::Transitorio(..)) => "erro_transitorio",
            Err(ErroModelo::Permanente(..)) => "erro_permanente",
        };
        drop(cobertura);
        let duracao = inicio.elapsed();
        if let Err(erro) = &resultado {
            contagem.totais.marcar_indisponivel();
            registrar_erro(&span, erro);
        }
        match resultado {
            Ok(resposta) => {
                span.record("llm.outcome", "ok");
                span.record("llm.finish_reason", resposta.motivo_fim);
                metricas::finalizacao(resposta.motivo_fim);
                metricas::llm("ok", duracao);
                metricas::tokens("entrada", resposta.uso.tokens_entrada);
                metricas::tokens("saida", resposta.uso.tokens_saida);
                metricas::tokens("cache", resposta.uso.tokens_cache);
                metricas::tokens("raciocinio", resposta.uso.tokens_raciocinio);
                metricas::custo(resposta.uso.custo);
                span.record(
                    "llm.generation_id",
                    resposta.id.as_deref().unwrap_or("indisponível"),
                );
                span.record(
                    "llm.tokens_entrada",
                    openrouter::texto_u64(resposta.uso.tokens_entrada).as_str(),
                );
                span.record(
                    "llm.tokens_saida",
                    openrouter::texto_u64(resposta.uso.tokens_saida).as_str(),
                );
                span.record(
                    "llm.tokens_cache",
                    openrouter::texto_u64(resposta.uso.tokens_cache).as_str(),
                );
                span.record(
                    "llm.tokens_raciocinio",
                    openrouter::texto_u64(resposta.uso.tokens_raciocinio).as_str(),
                );
                span.record(
                    "llm.custo",
                    openrouter::texto_f64(resposta.uso.custo).as_str(),
                );
                contagem.totais.somar(&resposta.uso);
                return Ok(resposta);
            }
            Err(ErroModelo::Permanente(motivo, _)) => {
                span.record("llm.outcome", "erro_permanente");
                span.record("otel.status_code", "ERROR");
                metricas::llm("erro_permanente", duracao);
                return Err(Fim::Dependencia(motivo));
            }
            Err(ErroModelo::Transitorio(motivo, _)) => {
                span.record("llm.outcome", "erro_transitorio");
                span.record("otel.status_code", "ERROR");
                metricas::llm("erro_transitorio", duracao);
                if retentativas >= estado.config.retentativas {
                    return Err(Fim::Dependencia(motivo));
                }
                retentativas += 1;
                contagem.retentativas += 1;
                esperar(estado, retentativas, "llm", &motivo).await;
            }
        }
    }
}

// Busca com as mesmas regras de retentativa do modelo.
async fn buscar_com_retentativas(
    estado: &Estado,
    usuario: Uuid,
    corpo: &Value,
    contagem: &mut Contagem,
) -> Result<Value, Fim> {
    let mut retentativas = 0;
    loop {
        let span = tracing::info_span!(
            "search.request",
            "search.attempt" = retentativas + 1,
            "search.outcome" = tracing::field::Empty,
            "otel.status_code" = tracing::field::Empty
        );
        let inicio = Instant::now();
        let resultado = ferramenta::buscar(&estado.http, &estado.config, usuario, corpo)
            .instrument(span.clone())
            .await;
        let duracao = inicio.elapsed();
        match resultado {
            Ok(valor) => {
                span.record("search.outcome", "ok");
                metricas::busca("ok", duracao);
                return Ok(valor);
            }
            // Negar acesso não é erro operacional: a busca respondeu como deveria.
            Err(ErroBusca::UsuarioInvalido) => {
                span.record("search.outcome", "usuario_invalido");
                metricas::busca("usuario_invalido", duracao);
                return Err(Fim::Usuario);
            }
            Err(ErroBusca::Permanente(motivo)) => {
                span.record("search.outcome", "erro_permanente");
                span.record("otel.status_code", "ERROR");
                metricas::busca("erro_permanente", duracao);
                return Err(Fim::Dependencia(motivo));
            }
            Err(ErroBusca::Transitorio(motivo)) => {
                span.record("search.outcome", "erro_transitorio");
                span.record("otel.status_code", "ERROR");
                metricas::busca("erro_transitorio", duracao);
                if retentativas >= estado.config.retentativas {
                    return Err(Fim::Dependencia(motivo));
                }
                retentativas += 1;
                contagem.retentativas += 1;
                esperar(estado, retentativas, "search", &motivo).await;
            }
        }
    }
}

/// Grava no span do `llm.call` só o código HTTP e a categoria fixa do erro, nunca o texto
/// do provedor. Sem código (rede, formato), o campo fica vazio.
fn registrar_erro(span: &tracing::Span, erro: &ErroModelo) {
    span.record("llm.erro_categoria", erro.categoria());
    if let Some(codigo) = erro.codigo_http() {
        span.record("llm.http_status", u64::from(codigo));
    }
}

// Espera entre retentativas, em span próprio, com o atraso registrado.
async fn esperar(estado: &Estado, numero: u64, alvo: &'static str, motivo: &str) {
    metricas::retentativa(alvo);
    let atraso = rede::espera_da_retentativa(estado.config.espera_base, numero);
    let span = tracing::info_span!(
        "retry.wait",
        "retry.target" = alvo,
        "retry.number" = numero,
        "retry.delay_ms" = u64::try_from(atraso.as_millis()).unwrap_or(u64::MAX),
        "retry.reason" = %motivo
    );
    async {
        tokio::time::sleep(atraso).await;
    }
    .instrument(span)
    .await;
}

// Executa uma tool call. Argumento inválido recebe erro estruturado uma vez; na segunda
// vez, a tarefa termina com `argumento_invalido`.
async fn executar_ferramenta(
    estado: &Estado,
    usuario: Uuid,
    chamada: &Value,
    contagem: &mut Contagem,
) -> Result<Value, Fim> {
    let nome = chamada["function"]["name"].as_str().unwrap_or("");
    let span = tracing::info_span!(
        "tool.search_records",
        "tool.name" = if nome == ferramenta::NOME {
            nome
        } else {
            "desconhecida"
        },
        "tool.filters" = tracing::field::Empty,
        "tool.outcome" = tracing::field::Empty,
        "tool.result_count" = tracing::field::Empty
    );
    let resultado = executar_ferramenta_dentro(estado, usuario, chamada, contagem, &span)
        .instrument(span.clone())
        .await;
    if resultado.is_err() {
        span.record("tool.outcome", "encerrou_tarefa");
    }
    resultado
}

async fn executar_ferramenta_dentro(
    estado: &Estado,
    usuario: Uuid,
    chamada: &Value,
    contagem: &mut Contagem,
    span: &tracing::Span,
) -> Result<Value, Fim> {
    let nome = chamada["function"]["name"].as_str().unwrap_or("");
    if nome != ferramenta::NOME {
        return falha_de_argumento(contagem, span, "ferramenta desconhecida");
    }
    let bruto = chamada["function"]["arguments"].as_str().unwrap_or("");
    let args: Argumentos = match serde_json::from_str(bruto) {
        Ok(args) => args,
        Err(_) => {
            return falha_de_argumento(
                contagem,
                span,
                "argumentos devem ser um objeto JSON com campos conhecidos",
            );
        }
    };
    if let Err(motivo) = ferramenta::validar(&args) {
        return falha_de_argumento(contagem, span, motivo);
    }
    span.record("tool.filters", ferramenta::tipos_de_filtro(&args).as_str());

    if contagem.buscas >= estado.config.max_buscas {
        span.record("tool.outcome", "limite_buscas");
        return Ok(
            json!({"erro": {"codigo": "limite_buscas", "detalhe": "limite de buscas da tarefa atingido"}}),
        );
    }
    contagem.buscas += 1;
    let corpo = ferramenta::corpo(&args);
    let valor = buscar_com_retentativas(estado, usuario, &corpo, contagem).await?;
    let registros = valor["registros"].as_array();
    let quantos = registros.map_or(0, Vec::len);
    if let Some(lista) = registros {
        contagem.ids_devolvidos.extend(
            lista
                .iter()
                .filter_map(|r| r["id"].as_str()?.parse::<Uuid>().ok()),
        );
    }
    span.record("tool.result_count", quantos as u64);
    span.record("tool.outcome", "ok");
    Ok(valor)
}

// Primeiro erro de argumento: devolve ao modelo, que pode corrigir. Segundo: encerra.
fn falha_de_argumento(
    contagem: &mut Contagem,
    span: &tracing::Span,
    motivo: &str,
) -> Result<Value, Fim> {
    contagem.argumentos_invalidos += 1;
    span.record("tool.outcome", "argumento_invalido");
    if contagem.argumentos_invalidos > 1 {
        return Err(Fim::ArgumentoInvalido);
    }
    Ok(
        json!({"erro": {"codigo": "argumento_invalido", "detalhe": motivo, "instrucao": "corrija os argumentos; esta é a única correção permitida"}}),
    )
}
