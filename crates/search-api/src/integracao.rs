// Testes de integração da busca. Rodam contra o PostgreSQL e o OpenFGA reais, com a carga
// do `seed load` já feita. Marcados com #[ignore]; ver README, seção "Testes de integração".
//
// O resultado esperado vem do SQL do CRM (regra: público ou do próprio time), não do
// OpenFGA. Assim o teste compara a busca contra uma referência independente.

use std::env;
use std::time::Duration;

use common::openfga::Client;
use sqlx::PgPool;
use uuid::Uuid;

use crate::busca::{self, ErroBusca, Estado, Filtros, Resposta};

async fn ambiente() -> (Estado, PgPool) {
    let database_url = env::var("DATABASE_URL").expect("DATABASE_URL precisa estar definido");
    let openfga_url = env::var("OPENFGA_URL").expect("OPENFGA_URL precisa estar definido");
    let store = env::var("OPENFGA_STORE_ID").expect("OPENFGA_STORE_ID precisa estar definido");
    let modelo = env::var("OPENFGA_MODEL_ID").expect("OPENFGA_MODEL_ID precisa estar definido");
    let chave = env::var("CURSOR_HMAC_KEY").expect("CURSOR_HMAC_KEY precisa estar definida");
    let pool = crate::db::connect_with_retry(&database_url, 5, Duration::from_secs(1))
        .await
        .expect("conexão com o PostgreSQL");
    let fga = Client::new(&openfga_url).expect("cliente do OpenFGA");
    fga.wait_ready(10, Duration::from_secs(1))
        .await
        .expect("OpenFGA deve estar pronto");
    let estado = Estado {
        pool: pool.clone(),
        fga,
        store,
        modelo,
        chave: chave.into_bytes(),
    };
    (estado, pool)
}

// Usuário do seed pelo e-mail sintético. `t` e `u` são índices a partir de 0, como no
// gerador; o e-mail usa rótulos a partir de 1 (t01, u01).
async fn usuario(pool: &PgPool, t: usize, u: usize) -> Uuid {
    let email = format!("usuario.t{:02}.u{:02}@example.invalid", t + 1, u + 1);
    sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind(email)
        .fetch_one(pool)
        .await
        .expect("usuário do seed deve existir")
}

// Referência independente: registros que o CRM diz que o usuário pode ver, do filtro de status, em ordem por id.
async fn esperado(pool: &PgPool, usuario: Uuid, status: Option<&str>) -> Vec<Uuid> {
    sqlx::query_scalar(
        "SELECT r.id FROM crm_records r
         JOIN users u ON u.id = $1
         WHERE (r.visibility = 'public' OR r.team_id = u.team_id)
           AND ($2::text IS NULL OR r.status = $2)
         ORDER BY r.id",
    )
    .bind(usuario)
    .bind(status)
    .fetch_all(pool)
    .await
    .expect("consulta de referência")
}

fn filtro_status(status: &str) -> Filtros {
    Filtros {
        status: Some(status.to_string()),
        ..Filtros::default()
    }
}

// Percorre todas as páginas. Devolve os IDs na ordem recebida.
async fn todas_as_paginas(
    estado: &Estado,
    usuario: Uuid,
    filtros: &Filtros,
    limite: usize,
    orcamento: usize,
) -> Vec<Uuid> {
    let mut ids = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let resp: Resposta = busca::buscar(
            estado,
            usuario,
            filtros,
            limite,
            cursor.as_deref(),
            orcamento,
        )
        .await
        .expect("busca deve funcionar");
        ids.extend(resp.registros.iter().map(|r| r.id));
        match resp.proximo_cursor {
            Some(c) => cursor = Some(c),
            None => break,
        }
    }
    ids
}

#[tokio::test]
#[ignore = "integração: requer PostgreSQL e OpenFGA com a carga do seed"]
async fn resultados_somente_autorizados() {
    let (estado, pool) = ambiente().await;
    let u = usuario(&pool, 0, 0).await;
    let obtidos = todas_as_paginas(&estado, u, &Filtros::default(), 100, 100_000).await;
    let referencia = esperado(&pool, u, None).await;
    assert_eq!(
        referencia.len(),
        1_400,
        "usuário do time-01 deve ter 1.400 acessos"
    );
    assert_eq!(
        obtidos, referencia,
        "busca deve devolver exatamente o conjunto autorizado, em ordem"
    );
}

#[tokio::test]
#[ignore = "integração: requer PostgreSQL e OpenFGA com a carga do seed"]
async fn paginacao_sem_perda_nem_duplicacao_atravessa_negados() {
    let (estado, pool) = ambiente().await;
    let u = usuario(&pool, 1, 3).await;
    let filtros = filtro_status("open");
    let obtidos = todas_as_paginas(&estado, u, &filtros, 7, 100_000).await;
    let referencia = esperado(&pool, u, Some("open")).await;

    let unicos: std::collections::BTreeSet<_> = obtidos.iter().collect();
    assert_eq!(
        unicos.len(),
        obtidos.len(),
        "nenhum registro pode repetir entre páginas"
    );
    assert_eq!(
        obtidos, referencia,
        "nenhum autorizado pode se perder nas páginas"
    );

    // Prova de que a paginação atravessou negados: há mais candidatos com esse status do que o usuário vê.
    let candidatos: i64 =
        sqlx::query_scalar("SELECT count(*) FROM crm_records WHERE status = 'open'")
            .fetch_one(&pool)
            .await
            .expect("contagem");
    assert!(
        candidatos as usize > referencia.len(),
        "o cenário precisa ter negados no meio"
    );
}

#[tokio::test]
#[ignore = "integração: requer PostgreSQL e OpenFGA com a carga do seed"]
async fn orcamento_interrompe_e_o_cursor_continua() {
    let (estado, pool) = ambiente().await;
    let u = usuario(&pool, 2, 5).await;
    let filtros = filtro_status("won");

    // Orçamento pequeno: a primeira chamada deve reportar interrupção, com cursor para continuar.
    let primeira = busca::buscar(&estado, u, &filtros, 50, None, 10)
        .await
        .expect("busca");
    assert!(
        primeira.interrompido_por_orcamento,
        "orçamento de 10 deve interromper"
    );
    assert!(
        primeira.proximo_cursor.is_some(),
        "interrompida deve devolver cursor"
    );

    let obtidos = todas_as_paginas(&estado, u, &filtros, 50, 10).await;
    let referencia = esperado(&pool, u, Some("won")).await;
    assert_eq!(
        obtidos, referencia,
        "continuar com cursor deve completar o conjunto sem perda"
    );
}

// Interrupção por orçamento: em todas as páginas, uma resposta interrompida tem cursor. Nunca
// encerra a busca com cara de "sem mais resultados".
#[tokio::test]
#[ignore = "integração: requer PostgreSQL e OpenFGA com a carga do seed"]
async fn orcamento_nunca_declara_fim_com_interrupcao() {
    let (estado, pool) = ambiente().await;
    let u = usuario(&pool, 2, 5).await;
    let filtros = filtro_status("won");
    let mut cursor: Option<String> = None;
    let mut interrupcoes = 0;
    loop {
        let resp = busca::buscar(&estado, u, &filtros, 50, cursor.as_deref(), 10)
            .await
            .expect("busca");
        if resp.interrompido_por_orcamento {
            interrupcoes += 1;
            assert!(
                resp.proximo_cursor.is_some(),
                "interrupção não pode vir sem cursor"
            );
        }
        match resp.proximo_cursor {
            Some(c) => cursor = Some(c),
            None => break,
        }
    }
    assert!(
        interrupcoes > 0,
        "o cenário precisa exercitar a interrupção"
    );
}

// Retentativa: o mesmo cursor devolve a mesma página (sem uso único nem estado no servidor).
#[tokio::test]
#[ignore = "integração: requer PostgreSQL e OpenFGA com a carga do seed"]
async fn retentativa_com_mesmo_cursor_devolve_a_mesma_pagina() {
    let (estado, pool) = ambiente().await;
    let u = usuario(&pool, 0, 1).await;
    let filtros = filtro_status("open");
    let primeira = busca::buscar(&estado, u, &filtros, 5, None, 100_000)
        .await
        .expect("busca");
    let cursor = primeira.proximo_cursor.clone().expect("precisa de cursor");

    let a = busca::buscar(&estado, u, &filtros, 5, Some(&cursor), 100_000)
        .await
        .expect("primeira tentativa");
    let b = busca::buscar(&estado, u, &filtros, 5, Some(&cursor), 100_000)
        .await
        .expect("retentativa");
    assert_eq!(a, b, "mesmo cursor deve devolver a mesma página");
    assert_ne!(
        a.registros, primeira.registros,
        "o cursor deve avançar em relação à primeira página"
    );
}

#[tokio::test]
#[ignore = "integração: requer PostgreSQL e OpenFGA com a carga do seed"]
async fn cursor_de_outros_filtros_e_de_outro_usuario_sao_rejeitados() {
    let (estado, pool) = ambiente().await;
    let ana = usuario(&pool, 0, 1).await;
    let bruno = usuario(&pool, 3, 2).await;
    let resp = busca::buscar(&estado, ana, &filtro_status("open"), 5, None, 100_000)
        .await
        .expect("busca");
    let cursor = resp.proximo_cursor.expect("precisa de cursor para testar");

    let outros_filtros = busca::buscar(
        &estado,
        ana,
        &filtro_status("won"),
        5,
        Some(&cursor),
        100_000,
    )
    .await;
    assert!(
        matches!(outros_filtros, Err(ErroBusca::CursorInvalido)),
        "cursor de outros filtros"
    );

    let outro_usuario = busca::buscar(
        &estado,
        bruno,
        &filtro_status("open"),
        5,
        Some(&cursor),
        100_000,
    )
    .await;
    assert!(
        matches!(outro_usuario, Err(ErroBusca::CursorInvalido)),
        "cursor de outro usuário"
    );
}

#[tokio::test]
#[ignore = "integração: requer PostgreSQL e OpenFGA com a carga do seed"]
async fn falha_do_openfga_nao_libera_registros() {
    let (mut estado, pool) = ambiente().await;
    // Aponta para uma porta fechada: qualquer check falha.
    estado.fga = Client::new("http://127.0.0.1:9").expect("cliente");
    let u = usuario(&pool, 0, 0).await;
    let resultado = busca::buscar(&estado, u, &Filtros::default(), 10, None, 100).await;
    assert!(
        matches!(resultado, Err(ErroBusca::Autorizacao)),
        "falha de autorização deve abortar"
    );
}

// Chama o roteador HTTP direto (sem porta). `usuario` é o cabeçalho x-user-id, se enviado.
async fn post_busca(estado: Estado, usuario: Option<&str>, corpo: &str) -> axum::http::StatusCode {
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    let mut pedido = Request::builder()
        .method("POST")
        .uri("/records/search")
        .header("content-type", "application/json");
    if let Some(valor) = usuario {
        pedido = pedido.header("x-user-id", valor);
    }
    let pedido = pedido
        .body(Body::from(corpo.to_string()))
        .expect("pedido montado");
    crate::http::rotas(estado)
        .oneshot(pedido)
        .await
        .expect("roteador não falha")
        .status()
}

// Sem x-user-id, a identidade não existe: a API recusa com 403 antes de qualquer consulta.
#[tokio::test]
#[ignore = "integração: requer PostgreSQL e OpenFGA com a carga do seed"]
async fn http_sem_x_user_id_retorna_403() {
    let (estado, _pool) = ambiente().await;
    assert_eq!(
        post_busca(estado, None, "{}").await,
        axum::http::StatusCode::FORBIDDEN
    );
}

#[tokio::test]
#[ignore = "integração: requer PostgreSQL e OpenFGA com a carga do seed"]
async fn http_usuario_inexistente_retorna_403() {
    let (estado, _pool) = ambiente().await;
    let nil = Uuid::nil().to_string();
    assert_eq!(
        post_busca(estado, Some(&nil), "{}").await,
        axum::http::StatusCode::FORBIDDEN
    );
}

#[tokio::test]
#[ignore = "integração: requer PostgreSQL e OpenFGA com a carga do seed"]
async fn usuario_inexistente_e_rejeitado() {
    let (estado, _pool) = ambiente().await;
    let resultado = busca::buscar(&estado, Uuid::nil(), &Filtros::default(), 10, None, 100).await;
    assert!(matches!(resultado, Err(ErroBusca::UsuarioInvalido)));
}

// Entrada impossível ou perigosa é recusada com 400, nunca chega ao banco (que daria 500).
#[tokio::test]
#[ignore = "integração: requer PostgreSQL e OpenFGA com a carga do seed"]
async fn http_data_impossivel_e_nul_devolvem_400() {
    let (estado, pool) = ambiente().await;
    let u = usuario(&pool, 0, 0).await.to_string();
    let data = r#"{"filtros":{"fechamento_ate":"2026-02-31"}}"#;
    let nul = "{\"filtros\":{\"texto\":\"a\\u0000b\"}}";
    assert_eq!(
        post_busca(estado.clone(), Some(&u), data).await,
        axum::http::StatusCode::BAD_REQUEST
    );
    assert_eq!(
        post_busca(estado, Some(&u), nul).await,
        axum::http::StatusCode::BAD_REQUEST
    );
}

// Árvore de spans da busca com PostgreSQL e OpenFGA reais. Prova automática de que os spans
// ficam aninhados e não vazam entre etapas: busca.registros é pai de db.acquire, db.query e
// authorization.phase; cada openfga.check está dentro da fase do seu lote.
#[tokio::test]
#[ignore = "integração: requer PostgreSQL e OpenFGA com a carga do seed"]
async fn arvore_de_spans_da_busca_fica_aninhada() {
    use opentelemetry_sdk::trace::SpanData;

    let (captura, _guarda) = telemetry::captura::Captura::iniciar();
    let (estado, pool) = ambiente().await;
    let u = usuario(&pool, 0, 0).await;
    busca::buscar(
        &estado,
        u,
        &Filtros::default(),
        5,
        None,
        busca::ORCAMENTO_PADRAO,
    )
    .await
    .expect("busca");

    let spans = captura.spans.get_finished_spans().expect("spans");
    let raiz = spans
        .iter()
        .find(|s| s.name == "busca.registros")
        .expect("um span busca.registros");
    let filhos = |pai: &SpanData, nome: &str| -> Vec<SpanData> {
        spans
            .iter()
            .filter(|s| s.parent_span_id == pai.span_context.span_id() && s.name == nome)
            .cloned()
            .collect()
    };
    assert!(
        !filhos(raiz, "db.acquire").is_empty(),
        "conexão dentro da busca"
    );
    assert!(
        filhos(raiz, "db.query").iter().any(|s| s
            .attributes
            .iter()
            .any(|kv| kv.value.as_str() == "usuario_existe")),
        "consulta de usuário dentro da busca"
    );

    let fases = filhos(raiz, "authorization.phase");
    assert!(!fases.is_empty(), "ao menos uma fase de autorização");
    let checks: Vec<&SpanData> = spans.iter().filter(|s| s.name == "openfga.check").collect();
    assert!(!checks.is_empty(), "checks do OpenFGA gerados");
    for check in &checks {
        assert!(
            fases
                .iter()
                .any(|f| f.span_context.span_id() == check.parent_span_id),
            "cada check está dentro de uma fase de autorização"
        );
        assert_eq!(
            check.span_context.trace_id(),
            raiz.span_context.trace_id(),
            "check no mesmo trace da busca"
        );
    }
    // Um check por candidato examinado (o plano pede a contagem de checks).
    let examinados: u64 = raiz
        .attributes
        .iter()
        .find(|kv| kv.key.as_str() == "busca.examinados")
        .and_then(|kv| kv.value.as_str().parse().ok())
        .expect("busca.examinados registrado");
    assert_eq!(checks.len() as u64, examinados);
}

#[tokio::test]
#[ignore = "integração: requer PostgreSQL e OpenFGA com a carga do seed"]
async fn prontidao_rejeita_ids_obsoletos_sem_aceitar_tarefas() {
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;
    let (estado, _) = ambiente().await;
    for (mut estado, esperado) in [(estado.clone(), 200), (estado, 503)] {
        if esperado == 503 {
            estado.store = "00000000000000000000000000".into();
        }
        let app = common::router().merge(crate::http::rotas(estado));
        let health = app
            .clone()
            .oneshot(Request::get("/health").body(Body::empty()).expect("pedido"))
            .await
            .expect("health");
        assert_eq!(health.status(), 200);
        let ready = app
            .oneshot(Request::get("/ready").body(Body::empty()).expect("pedido"))
            .await
            .expect("ready");
        assert_eq!(ready.status(), esperado);
    }
}

#[tokio::test]
#[ignore = "integração: requer PostgreSQL e OpenFGA com a carga do seed"]
async fn privacidade_dos_tres_sinais_com_busca_e_autorizacao_reais() {
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;
    let (estado, pool) = ambiente().await;
    let u = usuario(&pool, 0, 0).await;
    let (captura, _guarda) = telemetry::captura::Captura::iniciar();
    let resposta_http = crate::http::rotas(estado.clone())
        .oneshot(
            Request::post("/records/search")
                .header("content-type", "application/json")
                .header("x-user-id", u.to_string())
                .header(
                    "traceparent",
                    "00-0123456789abcdef0123456789abcdef-0123456789abcdef-01",
                )
                .body(Body::from("{\"limite\":2}"))
                .expect("pedido com contexto distribuído"),
        )
        .await
        .expect("busca HTTP real");
    assert_eq!(resposta_http.status(), 200);
    let resultado = busca::buscar(&estado, u, &Filtros::default(), 2, None, 500)
        .await
        .expect("busca real");
    assert!(
        !resultado.registros.is_empty(),
        "teste precisa observar conteúdo real do CRM"
    );
    let marca = "MARCA-FILTRO-PRIVADO-08DEZ";
    let filtros = Filtros {
        texto: Some(marca.into()),
        ..Filtros::default()
    };
    busca::buscar(&estado, u, &filtros, 2, None, 500)
        .await
        .expect("filtro sem resultado");
    let mut sem_modelo = estado;
    sem_modelo.modelo = "00000000000000000000000000".into();
    let resposta = crate::http::rotas(sem_modelo)
        .oneshot(
            Request::post("/records/search")
                .header("content-type", "application/json")
                .header("x-user-id", u.to_string())
                .body(Body::from("{\"limite\":2}"))
                .expect("pedido"),
        )
        .await
        .expect("resposta");
    assert_eq!(resposta.status(), 503);
    let texto = captura.texto_exportado();
    for proibido in [
        marca.to_string(),
        u.to_string(),
        "usuario.t01.u01@example.invalid".into(),
    ]
    .into_iter()
    .chain(resultado.registros.iter().flat_map(|r| {
        [
            r.id.to_string(),
            r.titulo.clone(),
            r.empresa.clone(),
            r.descricao.clone(),
        ]
    })) {
        assert!(
            !texto.contains(&proibido),
            "dado privado saiu na busca real"
        );
    }
    assert!(captura.chaves_fora_da_lista().is_empty());
    assert!(
        !captura.atributos_de_metricas().is_empty(),
        "métricas devem ser capturadas"
    );
    let spans = captura.spans.get_finished_spans().expect("spans");
    assert!(
        spans.iter().any(|s| s.name == "openfga.check"
            && s.span_context.trace_id().to_string() == "0123456789abcdef0123456789abcdef"),
        "o check real deve preservar o trace recebido por HTTP"
    );
    assert!(
        spans.iter().any(|s| s
            .attributes
            .iter()
            .any(|kv| kv.key.as_str() == "authorization.erro_categoria"
                && kv.value.as_str() == "modelo_inexistente")),
        "a falha deve manter categoria técnica sem corpo livre"
    );
    let logs = captura.logs.get_emitted_logs().expect("logs");
    assert!(!logs.is_empty(), "falha de autorização deve emitir log");
    assert!(
        logs.iter().all(|l| l.record.trace_context().is_some()),
        "logs de erro devem ter contexto"
    );
}
