// Driver de carga (executor da E6–E8), em Rust. Substitui carga/carga.py.
//
// Uso (na raiz do repositório):
//   cargo run --release -p carga --bin carga -- --conjunto base --concorrencia 5 --saida evidence/e6/base-c5
//
// Envia cada tarefa de carga/conjuntos.json ao agente (POST /tasks), com no máximo `concorrencia`
// pedidos em voo. Grava uma linha JSON por tarefa em <saida>/tarefas.jsonl e um resumo em
// <saida>/resumo.json. O registro NÃO contém pergunta nem resposta: só ordem, tipo, equipe, hash
// do e-mail sintético, tempos, status, trace_id, contagens e uso informado pelo provedor.

use carga::{carimbo_utc, email_da_tarefa, hash_usuario, raiz_do_repositorio};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

const CONJUNTOS: &[&str] = &["piloto", "completude", "base", "demo"];
const AGENTE_PADRAO: &str = "http://127.0.0.1:8090";
// Mesmo limite do driver Python: um pedido que passa de 5 minutos conta como falha de transporte.
const TEMPO_LIMITE: Duration = Duration::from_secs(300);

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
    let mut agente = AGENTE_PADRAO.to_string();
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
    hash: String,
    uid: String,
    pergunta: String,
}

/// Envia uma tarefa e monta o registro. O status vem do agente (ok, limite, falha...).
/// Erro de rede ou tempo esgotado vira `falha_transporte`, sem mensagem de erro (que poderia
/// trazer URL ou texto da pergunta).
async fn enviar(cliente: reqwest::Client, agente: String, p: Pedido) -> Value {
    let corpo = json!({ "user_id": p.uid, "question": p.pergunta });
    let agora_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let inicio = Instant::now();
    let (http, dados) = match cliente
        .post(format!("{agente}/tasks"))
        .json(&corpo)
        .send()
        .await
    {
        Err(_) => (0u16, Value::Null),
        Ok(resp) => {
            let codigo = resp.status().as_u16();
            // Corpo que não é JSON (ou não chega) não derruba a medição: vira objeto vazio.
            let texto = resp.text().await.unwrap_or_default();
            (
                codigo,
                serde_json::from_str::<Value>(&texto).unwrap_or(Value::Null),
            )
        }
    };
    let duracao = (inicio.elapsed().as_secs_f64() * 10_000.0).round() / 10_000.0;
    let status = match dados.get("status").and_then(Value::as_str) {
        Some(s) => s.to_string(),
        None if http == 0 => "falha_transporte".to_string(),
        None => format!("http_{http}"),
    };
    json!({
        "ordem": p.ordem,
        "tipo": p.tipo,
        "equipe": p.equipe,
        "usuario_hash": p.hash,
        "inicio_utc": carimbo_utc(agora_ms, true),
        "duracao_cliente_s": duracao,
        "http": http,
        "status": status,
        "trace_id": dados.get("trace_id").cloned().unwrap_or(Value::Null),
        "metricas": dados.get("metricas").cloned().unwrap_or(Value::Null),
        "uso": dados.get("uso").cloned().unwrap_or(Value::Null),
    })
}

async fn roda(opcoes: Opcoes, raiz: PathBuf) -> Result<(), String> {
    let tarefas = le_conjunto(&raiz, &opcoes.conjunto)?;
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
            hash: hash_usuario(&email),
            uid,
            pergunta,
        });
    }

    let inicio_run = carimbo_utc(now_ms(), false);
    let cliente = reqwest::Client::builder()
        .timeout(TEMPO_LIMITE)
        .build()
        .map_err(|e| format!("cliente HTTP não criado: {e}"))?;
    // Concorrência limitada por permissões do semáforo: no máximo `concorrencia` pedidos em voo.
    let limite = Arc::new(Semaphore::new(opcoes.concorrencia));
    let mut tarefas_em_voo = JoinSet::new();
    for pedido in pedidos {
        let permissao = Arc::clone(&limite);
        let cliente = cliente.clone();
        let agente = opcoes.agente.clone();
        tarefas_em_voo.spawn(async move {
            let _permissao = permissao.acquire_owned().await.map_err(|e| e.to_string())?;
            Ok::<Value, String>(enviar(cliente, agente, pedido).await)
        });
    }
    let mut resultados = Vec::new();
    while let Some(resultado) = tarefas_em_voo.join_next().await {
        resultados.push(resultado.map_err(|e| format!("tarefa interrompida: {e}"))??);
    }
    resultados.sort_by_key(|r| r["ordem"].as_u64().unwrap_or(0));
    let fim_run = carimbo_utc(now_ms(), false);

    std::fs::create_dir_all(&opcoes.saida)
        .map_err(|e| format!("não criei a pasta de saída: {e}"))?;
    let mut linhas = String::new();
    for r in &resultados {
        linhas.push_str(&r.to_string());
        linhas.push('\n');
    }
    std::fs::write(opcoes.saida.join("tarefas.jsonl"), linhas)
        .map_err(|e| format!("não gravei tarefas.jsonl: {e}"))?;

    // Contagem por status, em ordem alfabética (BTreeMap), como o driver Python.
    let mut por_status: BTreeMap<String, u64> = BTreeMap::new();
    for r in &resultados {
        let status = r["status"].as_str().unwrap_or("").to_string();
        *por_status.entry(status).or_insert(0) += 1;
    }
    let resumo = json!({
        "conjunto": opcoes.conjunto,
        "concorrencia": opcoes.concorrencia,
        "tarefas": resultados.len(),
        "inicio_run_utc": inicio_run,
        "fim_run_utc": fim_run,
        "por_status": por_status,
    });
    let texto = serde_json::to_string_pretty(&resumo).map_err(|e| e.to_string())?;
    std::fs::write(opcoes.saida.join("resumo.json"), format!("{texto}\n"))
        .map_err(|e| format!("não gravei resumo.json: {e}"))?;
    println!("{resumo}");
    Ok(())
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
