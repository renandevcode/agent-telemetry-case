// Driver de carga (executor da E6–E8), em Rust. Substitui carga/carga.py.
//
// Uso (na raiz do repositório):
//   cargo run --release -p carga --bin carga -- --conjunto base --concorrencia 5 --saida evidence/e6/base-c5
//
// Envia cada tarefa de carga/conjuntos.json ao agente (POST /tasks), com no máximo `concorrencia`
// pedidos HTTP em voo no cliente, sem taxa constante. Grava manifesto antes de enviar,
// uma linha por conclusão em tarefas.jsonl e resumo.json no término. Não guarda pergunta,
// resposta nem identificador de usuário: só
// ordem, tipo, equipe, tempos, status, trace_id, contagens e uso informado pelo provedor.

use carga::{carimbo_utc, email_da_tarefa, raiz_do_repositorio, resumir_uso};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

const CONJUNTOS: &[&str] = &["piloto", "completude", "base", "demo"];
const AGENTE_PADRAO: &str = "http://127.0.0.1:8080";
// Limite do cliente previsto no plano; o executor não verifica o deadline do servidor.
const TEMPO_LIMITE: Duration = Duration::from_secs(150);

struct Opcoes {
    conjunto: String,
    concorrencia: usize,
    saida: PathBuf,
    agente: String,
}

fn le_opcoes() -> Result<Opcoes, String> {
    let mut conjunto = None;
    let mut concorrencia = None;
    let mut saida = None;
    let mut agente = std::env::var("AGENT_PORT")
        .map(|porta| format!("http://127.0.0.1:{porta}"))
        .unwrap_or_else(|_| AGENTE_PADRAO.to_string());
    let mut args = std::env::args().skip(1);
    while let Some(nome) = args.next() {
        let valor = args
            .next()
            .ok_or_else(|| format!("falta o valor de {nome}"))?;
        match nome.as_str() {
            "--conjunto" => conjunto = Some(valor),
            "--concorrencia" => concorrencia = Some(valor),
            "--saida" => saida = Some(PathBuf::from(valor)),
            "--agente" => agente = valor,
            outro => return Err(format!("opção desconhecida: {outro}")),
        }
    }
    let conjunto = conjunto.ok_or("falta --conjunto")?;
    if !CONJUNTOS.contains(&conjunto.as_str()) {
        return Err(format!(
            "conjunto inválido: {conjunto} (use um de {CONJUNTOS:?})"
        ));
    }
    let concorrencia: usize = concorrencia
        .ok_or("falta --concorrencia")?
        .parse()
        .map_err(|_| "--concorrencia precisa ser um número inteiro".to_string())?;
    if concorrencia == 0 {
        return Err("--concorrencia precisa ser pelo menos 1".to_string());
    }
    Ok(Opcoes {
        conjunto,
        concorrencia,
        saida: saida.ok_or("falta --saida")?,
        agente,
    })
}

/// Tarefas do conjunto: lista de (tipo, pergunta), na ordem do arquivo.
fn le_conjunto(raiz: &Path, nome: &str) -> Result<Vec<(String, String)>, String> {
    let texto = std::fs::read_to_string(raiz.join("carga/conjuntos.json"))
        .map_err(|e| format!("não consegui ler carga/conjuntos.json: {e}"))?;
    let v: Value =
        serde_json::from_str(&texto).map_err(|e| format!("conjuntos.json inválido: {e}"))?;
    let lista = v["conjuntos"][nome]
        .as_array()
        .ok_or("conjunto ausente no arquivo")?;
    lista
        .iter()
        .map(|t| {
            let tipo = t["tipo"].as_str().ok_or("tarefa sem tipo")?;
            let pergunta = t["pergunta"].as_str().ok_or("tarefa sem pergunta")?;
            Ok((tipo.to_string(), pergunta.to_string()))
        })
        .collect()
}

/// Mapa e-mail sintético -> id do usuário, lido do banco pelo serviço postgres do Compose.
/// Só o e-mail e o id saem do banco; nenhum outro dado do CRM é lido.
fn usuarios_por_email(raiz: &Path) -> Result<HashMap<String, String>, String> {
    let saida = Command::new("docker")
        .args([
            "compose",
            "exec",
            "-T",
            "postgres",
            "psql",
            "-U",
            "atlas",
            "-d",
            "crm",
            "-tAc",
            "SELECT email || '|' || id FROM users WHERE email LIKE 'usuario.t%'",
        ])
        .current_dir(raiz)
        .output()
        .map_err(|e| format!("não consegui rodar o docker compose: {e}"))?;
    if !saida.status.success() {
        return Err(format!(
            "consulta ao banco falhou (status {})",
            saida.status
        ));
    }
    let texto = String::from_utf8_lossy(&saida.stdout);
    Ok(texto
        .lines()
        .filter_map(|linha| linha.split_once('|'))
        .map(|(email, uid)| (email.trim().to_string(), uid.trim().to_string()))
        .collect())
}

/// Dados fixos de uma tarefa, antes do envio.
struct Pedido {
    ordem: u64,
    tipo: String,
    equipe: u64,
    uid: String,
    pergunta: String,
}

/// Evidência guarda só os campos numéricos do contrato, nunca objetos livres da resposta.
fn numeros_da_resposta(dados: &Value, campo: &str, chaves: &[&str]) -> Value {
    if !dados.get(campo).is_some_and(Value::is_object) {
        return Value::Null;
    }
    let mut numeros = serde_json::Map::new();
    for &chave in chaves {
        let valor = &dados[campo][chave];
        let valido = if chave == "custo" {
            valor.as_f64().is_some_and(|v| v.is_finite() && v >= 0.0)
        } else {
            valor.as_u64().is_some()
        };
        numeros.insert(
            chave.to_string(),
            if valido { valor.clone() } else { Value::Null },
        );
    }
    Value::Object(numeros)
}

/// Instantes monotônicos não são serializados: os offsets compartilham a origem da rodada.
struct Tempos {
    origem_run: Instant,
    criacao: Instant,
    criacao_utc: String,
    espera_vaga: Duration,
}

impl Tempos {
    fn novos(origem_run: Instant) -> Self {
        Self {
            origem_run,
            criacao: Instant::now(),
            criacao_utc: carimbo_utc(now_ms(), true),
            espera_vaga: Duration::ZERO,
        }
    }
}

#[cfg(test)]
async fn enviar(cliente: reqwest::Client, agente: String, p: Pedido) -> Value {
    enviar_medido(
        cliente,
        agente,
        p,
        uuid::Uuid::new_v4().to_string(),
        Tempos::novos(Instant::now()),
    )
    .await
}

/// Envia uma tarefa e monta o registro. O status vem do agente (ok, limite, falha...).
/// Erro de rede ou tempo esgotado vira `falha_transporte`, sem mensagem de erro (que poderia
/// trazer URL ou texto da pergunta).
async fn enviar_medido(
    cliente: reqwest::Client,
    agente: String,
    p: Pedido,
    request_id: String,
    tempos: Tempos,
) -> Value {
    let corpo = json!({ "user_id": p.uid, "question": p.pergunta });
    let agora_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let inicio = Instant::now();
    let (http, dados, erro_categoria) = match cliente
        .post(format!("{agente}/tasks"))
        .header("x-request-id", &request_id)
        .json(&corpo)
        .send()
        .await
    {
        Err(erro) => (
            0u16,
            Value::Null,
            Some(if erro.is_timeout() {
                "timeout_cliente"
            } else {
                "transporte"
            }),
        ),
        Ok(resp) => {
            let codigo = resp.status().as_u16();
            // Não guarda mensagens do servidor nem do cliente HTTP: só categorias fixas.
            match resp.json::<Value>().await {
                Ok(dados) => (codigo, dados, None),
                Err(erro) => (
                    codigo,
                    Value::Null,
                    Some(if erro.is_timeout() {
                        "timeout_cliente"
                    } else if erro.is_decode() {
                        "resposta_invalida"
                    } else {
                        "leitura_resposta"
                    }),
                ),
            }
        }
    };
    let fim = Instant::now();
    let fim_utc = carimbo_utc(now_ms(), true);
    let duracao = fim.duration_since(inicio).as_secs_f64();
    let status_recebido = dados.get("status").and_then(Value::as_str).filter(|s| {
        matches!(
            (*s, http),
            ("ok", 200)
                | ("limite_chamadas_modelo" | "argumento_invalido", 422)
                | ("falha_dependencia", 503)
                | ("timeout_total", 504)
                | ("usuario_invalido", 400 | 403)
                | ("pedido_invalido" | "pergunta_invalida", 400)
        )
    });
    let status = match status_recebido {
        Some(s) => s.to_string(),
        None if http == 0 => "falha_transporte".to_string(),
        None => format!("http_{http}"),
    };
    // O registro durável pode ter confirmado a escrita sem conseguir devolver
    // a confirmação ao handler. Preserve o 503 observado, mas não invente um
    // resultado definitivo de execução. Ausência do campo aceita servidores antigos.
    let registro_nao_confirmado = dados.get("resultado_servidor_confirmado") == Some(&json!(false));
    let resultado_conhecido = status_recebido.is_some()
        && dados
            .get("resultado_servidor_confirmado")
            .is_none_or(|v| v == true);
    let classificacao = match status_recebido.filter(|_| resultado_conhecido) {
        Some("ok") => "sucesso_confirmado",
        Some(_) => "falha_confirmada_servidor",
        None => "resultado_desconhecido",
    };
    let uso = numeros_da_resposta(
        &dados,
        "uso",
        &[
            "tokens_entrada",
            "tokens_saida",
            "tokens_cache",
            "tokens_raciocinio",
            "custo",
        ],
    );
    json!({
        "versao_registro": 2,
        "ordem": p.ordem,
        "tipo": p.tipo,
        "equipe": p.equipe,
        "inicio_utc": carimbo_utc(agora_ms, true),
        "criacao_utc": tempos.criacao_utc,
        "inicio_envio_utc": carimbo_utc(agora_ms, true),
        "fim_utc": fim_utc,
        "criacao_desde_inicio_run_s": tempos.criacao.duration_since(tempos.origem_run).as_secs_f64(),
        "inicio_envio_desde_inicio_run_s": inicio.duration_since(tempos.origem_run).as_secs_f64(),
        "fim_desde_inicio_run_s": fim.duration_since(tempos.origem_run).as_secs_f64(),
        "espera_vaga_s": tempos.espera_vaga.as_secs_f64(),
        "duracao_http_s": duracao,
        "duracao_cliente_s": duracao,
        "duracao_total_s": fim.duration_since(tempos.criacao).as_secs_f64(),
        "classificacao_resultado": classificacao,
        "pendente_reconciliacao": !resultado_conhecido,
        "tokens_basicos_conhecidos": uso["tokens_entrada"].is_u64() && uso["tokens_saida"].is_u64(),
        "custo_conhecido": uso["custo"].is_number(),
        "http": http,
        "status": status,
        "trace_id": dados.get("trace_id").and_then(Value::as_str).filter(|id| {
            id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) && id.bytes().any(|b| b != b'0')
        }),
        "request_id": request_id,
        "erro_categoria": erro_categoria.or_else(|| {
            if registro_nao_confirmado { Some("registro_nao_confirmado") }
            else { (!resultado_conhecido).then_some("resposta_invalida") }
        }),
        "resultado_conhecido": resultado_conhecido,
        "metricas": numeros_da_resposta(&dados, "metricas", &["chamadas_modelo", "buscas", "argumentos_invalidos", "retentativas"]),
        "uso": uso,
    })
}

/// Reserva manifesto, JSONL e resumo sem truncar evidências, inclusive sob concorrência.
fn reservar_saida(pasta: &Path) -> Result<(std::fs::File, std::fs::File, std::fs::File), String> {
    std::fs::create_dir_all(pasta).map_err(|e| format!("não criei a pasta de saída: {e}"))?;
    if ["tarefas.jsonl", "resumo.json", "manifesto.json"]
        .iter()
        .any(|nome| pasta.join(nome).exists())
    {
        return Err("destino já contém evidências; use uma pasta nova".into());
    }
    let tarefas = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(pasta.join("tarefas.jsonl"))
        .map_err(|_| "destino indisponível ou já reservado; use uma pasta nova".to_string())?;
    let resumo = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(pasta.join("resumo.json"))
        .map_err(|_| "resumo indisponível ou já reservado; use uma pasta nova".to_string())?;
    let manifesto = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(pasta.join("manifesto.json"))
        .map_err(|_| "manifesto indisponível ou já reservado; use uma pasta nova".to_string())?;
    // Arquivos vazios após interrupção indicam rodada incompleta; não são reutilizados.
    Ok((tarefas, resumo, manifesto))
}

async fn roda(opcoes: Opcoes, raiz: PathBuf) -> Result<(), String> {
    let tarefas = le_conjunto(&raiz, &opcoes.conjunto)?;
    // Reserva antes de qualquer envio: uma nova execução nunca sobrescreve medições.
    let manifesto = manifesto_do_executor(&opcoes, &raiz)?;
    let arquivos = reservar_saida(&opcoes.saida)?;
    let mapa = usuarios_por_email(&raiz)?;

    // Monta todos os pedidos antes de enviar: se um usuário estiver ausente, nada é enviado.
    let mut pedidos = Vec::with_capacity(tarefas.len());
    for (indice, (tipo, pergunta)) in tarefas.into_iter().enumerate() {
        let ordem = indice as u64;
        let (email, equipe) = email_da_tarefa(ordem);
        let uid = mapa
            .get(&email)
            .cloned()
            .ok_or_else(|| format!("usuário sintético ausente no banco: equipe {equipe}"))?;
        pedidos.push(Pedido {
            ordem,
            tipo,
            equipe,
            uid,
            pergunta,
        });
    }

    let cliente = cliente_http(TEMPO_LIMITE)?;
    executar_pedidos(&opcoes, pedidos, cliente, manifesto, arquivos).await?;
    Ok(())
}

fn cliente_http(timeout: Duration) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()
        .map_err(|_| "cliente HTTP não criado".into())
}

/// O checkout descrito é o do executor, não a imagem ou configuração do servidor.
fn manifesto_do_executor(opcoes: &Opcoes, raiz: &Path) -> Result<Value, String> {
    let url = reqwest::Url::parse(&opcoes.agente).map_err(|_| "URL do agente inválida")?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("URL do agente deve ser HTTP(S), sem credenciais, query ou fragmento".into());
    }
    Ok(json!({
        "versao_registro": 2,
        "run_id": uuid::Uuid::new_v4().to_string(),
        "revisao_git": Command::new("git").args(["rev-parse", "HEAD"]).current_dir(raiz)
            .output().ok().filter(|r| r.status.success())
            .map(|r| String::from_utf8_lossy(&r.stdout).trim().to_string()),
        "alteracoes_locais": Command::new("git").args(["status", "--porcelain", "--untracked-files=normal"]).current_dir(raiz)
            .output().ok().filter(|r| r.status.success()).map(|r| !r.stdout.is_empty()),
        "revisao_git_escopo": "checkout_do_executor_no_inicio; nao_identifica_binario_ou_servidor",
        "versao_pacote_executor": env!("CARGO_PKG_VERSION"),
        "destino_origem": url.origin().ascii_serialization(),
        "timeout_cliente_s": TEMPO_LIMITE.as_secs(),
        "conjunto": opcoes.conjunto,
        "conjunto_fonte": "carga/conjuntos.json",
        "concorrencia": opcoes.concorrencia,
        "modelo_carga": "lote_com_ate_n_pedidos_http_em_voo_sem_taxa_constante",
        "concorrencia_escopo": "HTTP no cliente; servidor pode continuar trabalhando apos perda de resposta ou timeout",
        "redirecionamentos_http": false,
        "retentativas_http": false,
        "configuracao_servidor_verificada": false,
        "aquecimento_verificado": false,
        "manifesto_fase": "planejamento_antes_dos_envios; resumo.json so e preenchido ao concluir",
        "request_id_semantica": "correlacao para reconciliacao; nao confirma recebimento nem garante idempotencia",
        "relogio_duracoes": "monotonico; offsets relativos ao inicio da rodada",
        "duracao_http_semantica": "construcao e envio HTTP ate leitura e decodificacao JSON; nao e duracao do servidor",
        "inicio_utc_semantica": "alias de inicio_envio_utc; duracao_cliente_s e alias de duracao_http_s",
        "espera_vaga_semantica": "tempo aguardando acquire_owned; duracao_total_s inclui tambem agendamento e preparacao",
        "uso_semantica": "por tarefa; null indisponivel; tokens_totais = entrada + saida sem somar cache ou raciocinio novamente",
        "persistencia": "flush por conclusao; manifesto sincronizado antes dos envios; nao garante JSONL contra queda de energia",
    }))
}

async fn executar_pedidos(
    opcoes: &Opcoes,
    pedidos: Vec<Pedido>,
    cliente: reqwest::Client,
    mut manifesto: Value,
    (mut arquivo, mut arquivo_resumo, mut arquivo_manifesto): (
        std::fs::File,
        std::fs::File,
        std::fs::File,
    ),
) -> Result<Value, String> {
    let origem_run = Instant::now();
    // Resumo mantém a precisão legada; cada tarefa tem UTC em ms e offsets monotônicos.
    let inicio_run = carimbo_utc(now_ms(), false);
    let quantidade_prevista = pedidos.len();
    let prontos: Vec<_> = pedidos
        .into_iter()
        .map(|p| {
            (
                p,
                uuid::Uuid::new_v4().to_string(),
                Tempos::novos(origem_run),
            )
        })
        .collect();
    manifesto["inicio_run_utc"] = json!(inicio_run);
    manifesto["tarefas_previstas"] = json!(quantidade_prevista);
    // IDs persistem antes da rede, inclusive se o executor for interrompido sem resposta.
    // Não há consulta automática de reconciliação nem reenvio de tarefas desconhecidas.
    manifesto["pedidos"] = json!(prontos.iter().map(|(p, id, tempos)| json!({
        "ordem": p.ordem, "tipo": p.tipo, "equipe": p.equipe, "request_id": id,
        "criacao_utc": tempos.criacao_utc,
        "criacao_desde_inicio_run_s": tempos.criacao.duration_since(origem_run).as_secs_f64(),
    })).collect::<Vec<_>>());
    serde_json::to_writer_pretty(&mut arquivo_manifesto, &manifesto)
        .map_err(|_| "não gravei manifesto")?;
    arquivo_manifesto
        .flush()
        .map_err(|_| "não descarreguei manifesto")?;
    arquivo_manifesto
        .sync_all()
        .map_err(|_| "não sincronizei manifesto")?;
    let limite = Arc::new(Semaphore::new(opcoes.concorrencia));
    let mut tarefas_em_voo = JoinSet::new();
    for (pedido, request_id, mut tempos) in prontos {
        let permissao = Arc::clone(&limite);
        let cliente = cliente.clone();
        let agente = opcoes.agente.clone();
        tarefas_em_voo.spawn(async move {
            let inicio_espera = Instant::now();
            let _permissao = permissao
                .acquire_owned()
                .await
                .map_err(|_| "semáforo encerrado".to_string())?;
            tempos.espera_vaga = inicio_espera.elapsed();
            Ok::<Value, String>(enviar_medido(cliente, agente, pedido, request_id, tempos).await)
        });
    }
    let mut resultados = Vec::new();
    while let Some(resultado) = tarefas_em_voo.join_next().await {
        let registro = resultado.map_err(|e| format!("tarefa interrompida: {e}"))??;
        // Cada conclusão é preservada antes de esperar as demais. O campo ordem permite
        // reconstruir a sequência, mesmo com conclusões fora de ordem em c=5.
        writeln!(arquivo, "{registro}").map_err(|e| format!("não gravei tarefa: {e}"))?;
        arquivo
            .flush()
            .map_err(|e| format!("não descarreguei tarefas: {e}"))?;
        resultados.push(registro);
    }
    resultados.sort_by_key(|r| r["ordem"].as_u64().unwrap_or(0));
    let duracao_run = origem_run.elapsed().as_secs_f64();
    let fim_run = carimbo_utc(now_ms(), false);

    // Contagem por status, em ordem alfabética (BTreeMap), como o driver Python.
    let mut por_status: BTreeMap<String, u64> = BTreeMap::new();
    for r in &resultados {
        let status = r["status"].as_str().unwrap_or("").to_string();
        *por_status.entry(status).or_insert(0) += 1;
    }
    let resumo = json!({
        "versao_registro": 2,
        "run_id": manifesto["run_id"],
        "revisao_git": manifesto["revisao_git"],
        "alteracoes_locais": manifesto["alteracoes_locais"],
        "manifesto": "manifesto.json",
        "tarefas_previstas": quantidade_prevista,
        "duracao_run_s": duracao_run,
        "sucessos_confirmados": resultados.iter().filter(|r| r["classificacao_resultado"] == "sucesso_confirmado").count(),
        "falhas_confirmadas_servidor": resultados.iter().filter(|r| r["classificacao_resultado"] == "falha_confirmada_servidor").count(),
        "cobertura_uso": resumir_uso(&resultados),
        "timeout_cliente_s": TEMPO_LIMITE.as_secs(),
        "conjunto": opcoes.conjunto,
        "concorrencia": opcoes.concorrencia,
        "tarefas": resultados.len(),
        "resultados_desconhecidos": resultados.iter().filter(|r| r["resultado_conhecido"] != true).count(),
        "inicio_run_utc": inicio_run,
        "fim_run_utc": fim_run,
        "por_status": por_status,
    });
    let texto = serde_json::to_string_pretty(&resumo).map_err(|e| e.to_string())?;
    writeln!(arquivo_resumo, "{texto}").map_err(|e| format!("não gravei resumo.json: {e}"))?;
    arquivo_resumo
        .flush()
        .map_err(|e| format!("não descarreguei resumo: {e}"))?;
    println!("{resumo}");
    Ok(resumo)
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[tokio::main]
async fn main() {
    let resultado = async {
        let opcoes = le_opcoes()?;
        let raiz = raiz_do_repositorio()?;
        roda(opcoes, raiz).await
    }
    .await;
    if let Err(erro) = resultado {
        eprintln!("carga: {erro}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn destino_existente_e_rejeitado_antes_de_qualquer_chamada() {
        let pasta = std::env::temp_dir().join(format!("atlas-teste-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&pasta).expect("pasta de teste");
        let caminho = pasta.join("tarefas.jsonl");
        std::fs::write(&caminho, "evidência anterior\n").expect("fixture");
        let opcoes = Opcoes {
            conjunto: "piloto".into(),
            concorrencia: 1,
            saida: pasta.clone(),
            agente: "http://127.0.0.1:9".into(),
        };
        let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        assert!(roda(opcoes, raiz).await.unwrap_err().contains("pasta nova"));
        assert_eq!(
            std::fs::read_to_string(&caminho).expect("fixture"),
            "evidência anterior\n"
        );
        std::fs::remove_file(caminho).expect("limpar fixture");
        std::fs::remove_dir(pasta).expect("limpar pasta");
    }

    #[tokio::test]
    async fn perda_de_resposta_preserva_request_id_sem_inventar_resultado() {
        let registro = enviar(
            reqwest::Client::new(),
            "http://127.0.0.1:9".into(),
            Pedido {
                ordem: 0,
                tipo: "teste".into(),
                equipe: 1,
                uid: "MARCA-USUARIO".into(),
                pergunta: "MARCA-PERGUNTA".into(),
            },
        )
        .await;
        assert_eq!(registro["status"], "falha_transporte");
        assert_eq!(registro["resultado_conhecido"], false);
        assert_eq!(registro["erro_categoria"], "transporte");
        assert!(
            uuid::Uuid::parse_str(registro["request_id"].as_str().expect("request id")).is_ok()
        );
        assert!(registro["trace_id"].is_null());
        assert!(!registro.to_string().contains("MARCA-"));
    }

    #[tokio::test]
    async fn request_id_e_enviado_e_corpo_de_erro_nao_e_guardado() {
        use axum::{Json, Router, http::HeaderMap, routing::post};
        let app = Router::new().route(
            "/tasks",
            post(|headers: HeaderMap| async move {
                assert!(
                    uuid::Uuid::parse_str(headers["x-request-id"].to_str().expect("id")).is_ok()
                );
                (
                    axum::http::StatusCode::SERVICE_UNAVAILABLE,
                    Json(json!({
                        "status": "falha_dependencia", "trace_id": "trace-de-teste",
                        "metricas": {"buscas": 1, "retentativas": "MARCA-CONTADOR", "extra": "MARCA-EXTRA"},
                        "uso": {"custo": 0.001, "tokens_saida": null, "extra": "MARCA-USO"},
                        "error": {"detail": "MARCA-ERRO-PRIVADO"}
                    })),
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("porta");
        let endereco = listener.local_addr().expect("endereço");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let registro = enviar(
            reqwest::Client::new(),
            format!("http://{endereco}"),
            Pedido {
                ordem: 0,
                tipo: "teste".into(),
                equipe: 1,
                uid: "x".into(),
                pergunta: "x".into(),
            },
        )
        .await;
        assert_eq!(registro["resultado_conhecido"], true);
        assert_eq!(registro["status"], "falha_dependencia");
        assert_eq!(registro["metricas"]["buscas"], 1);
        assert!(registro["metricas"]["retentativas"].is_null());
        assert_eq!(registro["uso"]["custo"], 0.001);
        assert!(registro["uso"]["tokens_saida"].is_null());
        assert!(registro["trace_id"].is_null());
        assert!(!registro.to_string().contains("MARCA-"));
    }

    #[test]
    fn resumo_existente_e_reserva_concorrente_nao_sao_sobrescritos() {
        let pasta = std::env::temp_dir().join(format!("atlas-teste-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&pasta).expect("pasta");
        let resumo = pasta.join("resumo.json");
        std::fs::write(&resumo, "medição anterior").expect("fixture");
        assert!(reservar_saida(&pasta).is_err());
        assert!(!pasta.join("tarefas.jsonl").exists());
        assert_eq!(
            std::fs::read_to_string(&resumo).expect("ler"),
            "medição anterior"
        );
        std::fs::remove_file(&resumo).expect("limpar fixture");
        let (mut tarefas, mut resumo, manifesto) = reservar_saida(&pasta).expect("reserva");
        assert!(reservar_saida(&pasta).is_err());
        writeln!(tarefas, "tarefa preservada").expect("gravar");
        writeln!(resumo, "resumo preservado").expect("gravar");
        drop((tarefas, resumo, manifesto));
        assert!(reservar_saida(&pasta).is_err());
        assert_eq!(
            std::fs::read_to_string(pasta.join("resumo.json")).expect("ler"),
            "resumo preservado\n"
        );
        std::fs::remove_dir_all(pasta).expect("limpar fixture");
    }

    #[tokio::test]
    async fn timeout_e_resposta_fora_do_contrato_ficam_com_resultado_desconhecido() {
        use axum::{Router, routing::post};
        for modo in [
            "timeout",
            "json_invalido",
            "status_invalido",
            "http_incoerente",
            "registro_nao_confirmado",
        ] {
            let app = Router::new().route(
                "/tasks",
                post(move || async move {
                    if modo == "timeout" {
                        tokio::time::sleep(Duration::from_millis(200)).await;
                    }
                    let corpo = match modo {
                        "registro_nao_confirmado" => r#"{"status":"falha_dependencia","resultado_servidor_confirmado":false,"uso":{"custo":0.01}}"#,
                        "json_invalido" => "MARCA-RESPOSTA-PRIVADA",
                        "status_invalido" => r#"{"status":"MARCA-STATUS-PRIVADO"}"#,
                        _ => r#"{"status":"ok"}"#,
                    };
                    (if modo == "registro_nao_confirmado" {
                        axum::http::StatusCode::SERVICE_UNAVAILABLE
                    } else {
                        axum::http::StatusCode::INTERNAL_SERVER_ERROR
                    }, corpo)
                }),
            );
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .expect("porta");
            let endereco = listener.local_addr().expect("endereço");
            let servidor = tokio::spawn(async move { axum::serve(listener, app).await });
            let cliente = reqwest::Client::builder()
                .timeout(Duration::from_millis(50))
                .build()
                .expect("cliente");
            let registro = enviar(
                cliente,
                format!("http://{endereco}"),
                Pedido {
                    ordem: 0,
                    tipo: "teste".into(),
                    equipe: 1,
                    uid: "x".into(),
                    pergunta: "x".into(),
                },
            )
            .await;
            servidor.abort();
            assert_eq!(registro["resultado_conhecido"], false, "{modo}");
            assert_eq!(
                registro["erro_categoria"],
                if modo == "timeout" {
                    "timeout_cliente"
                } else if modo == "registro_nao_confirmado" {
                    "registro_nao_confirmado"
                } else {
                    "resposta_invalida"
                },
                "{modo}"
            );
            assert_ne!(registro["status"], "ok");
            assert_eq!(
                registro["classificacao_resultado"],
                "resultado_desconhecido"
            );
            assert_eq!(registro["pendente_reconciliacao"], true);
            if modo == "registro_nao_confirmado" {
                assert_eq!(registro["uso"]["custo"], 0.01);
                assert_eq!(registro["status"], "falha_dependencia");
            }
            assert!(uuid::Uuid::parse_str(registro["request_id"].as_str().expect("id")).is_ok());
            assert!(!registro.to_string().contains("MARCA-"));
        }
    }
}

#[cfg(test)]
#[path = "../../tests/executor/cenarios.rs"]
mod testes_executor;
