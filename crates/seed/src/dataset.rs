// Gerador determinístico dos dados sintéticos (plano, seção 3).
//
// Função pura: mesma entrada, mesma saída. Não usa relógio, rede nem banco.
// Por isso os testes deste arquivo rodam sem serviços.

use std::collections::BTreeSet;

use uuid::Uuid;

pub const TEAM_COUNT: usize = 5;
pub const USERS_PER_TEAM: usize = 10;
pub const PRIVATE_PER_TEAM: usize = 900;
pub const PUBLIC_PER_TEAM: usize = 100;

// Semente do gerador de valores (títulos, status, valores, datas). É separada da
// semente do modelo do experimento (plano, seção 2), que é outro conceito.
pub const DATASET_SEED: u64 = 20_261_127;

// Espaço de nomes fixo para UUID v5. Mesmo nome, mesmo UUID, em qualquer execução.
const NAMESPACE: Uuid = Uuid::from_u128(0x6c1f_0a7e_2b1d_4a3e_9c4f_7d2e_8b1a_0f35);

const STATUSES: [&str; 3] = ["open", "won", "lost"];
const TITLES: [&str; 10] = [
    "Renovação de contrato",
    "Expansão de licenças",
    "Piloto de integração",
    "Treinamento da equipe",
    "Migração de dados",
    "Suporte anual",
    "Consultoria de implantação",
    "Consultoria em dados",
    "Consultoria jurídica",
    "Consultoria de processos",
];
const DESCRIPTIONS: [&str; 4] = [
    "Projeto de consultoria em processos comerciais",
    "Renovação com revisão de preço",
    "Ampliação de uso no segundo semestre",
    "Acordo de suporte técnico e consultoria",
];
// Número de empresas sintéticas. A escolha usa o mínimo de dois sorteios, o que dá
// frequências bem diferentes entre elas (algumas aparecem muito, outras pouco).
const COMPANY_COUNT: u64 = 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Team {
    pub id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    pub id: Uuid,
    pub team_id: Uuid,
    pub name: String,
    // Domínio `.invalid` (RFC 2606): nunca resolve, então não há e-mail real.
    pub email: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub id: Uuid,
    pub team_id: Uuid,
    pub title: String,
    pub company_name: String,
    pub description: String,
    pub status: &'static str,
    // "team" (privado do time) ou "public".
    pub visibility: &'static str,
    pub amount_cents: i64,
    // Dias após a data de referência do dataset; None = sem data prevista.
    pub close_offset_days: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dataset {
    pub teams: Vec<Team>,
    pub users: Vec<User>,
    pub records: Vec<Record>,
}

// Pequeno gerador pseudoaleatório (splitmix64). Escrito aqui para não adicionar
// dependência só para embaralhar valores de teste.
struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    // Valor em 0..n. A pequena sobra do módulo não importa para dados sintéticos.
    fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }
}

// Mesmo nome sempre gera o mesmo UUID.
fn stable_id(name: &str) -> Uuid {
    Uuid::new_v5(&NAMESPACE, name.as_bytes())
}

pub fn generate() -> Dataset {
    let mut rng = SplitMix64(DATASET_SEED);

    let teams: Vec<Team> = (0..TEAM_COUNT)
        .map(|t| Team {
            id: stable_id(&format!("team-{t}")),
            name: format!("time-{:02}", t + 1),
        })
        .collect();

    let mut users = Vec::with_capacity(TEAM_COUNT * USERS_PER_TEAM);
    for (t, team) in teams.iter().enumerate() {
        for u in 0..USERS_PER_TEAM {
            users.push(User {
                id: stable_id(&format!("user-{t}-{u}")),
                team_id: team.id,
                name: format!("Usuário {}.{}", t + 1, u + 1),
                email: format!("usuario.t{:02}.u{:02}@example.invalid", t + 1, u + 1),
            });
        }
    }

    // Por time: os primeiros 900 são privados e os 100 seguintes são públicos.
    let mut records = Vec::with_capacity(TEAM_COUNT * (PRIVATE_PER_TEAM + PUBLIC_PER_TEAM));
    for (t, team) in teams.iter().enumerate() {
        for k in 0..(PRIVATE_PER_TEAM + PUBLIC_PER_TEAM) {
            let visibility = if k < PRIVATE_PER_TEAM {
                "team"
            } else {
                "public"
            };
            let title = TITLES[rng.below(TITLES.len() as u64) as usize];
            let description = DESCRIPTIONS[rng.below(DESCRIPTIONS.len() as u64) as usize];
            let company = rng.below(COMPANY_COUNT).min(rng.below(COMPANY_COUNT));
            let status = STATUSES[rng.below(STATUSES.len() as u64) as usize];
            let amount_cents = 100 + rng.below(1_000_000) as i64;
            // Um em cada dez registros fica sem data prevista, para cobrir o caso nulo.
            let close_offset_days = if rng.below(10) == 0 {
                None
            } else {
                Some(rng.below(540) as i32)
            };
            records.push(Record {
                id: stable_id(&format!("record-{t}-{k}")),
                team_id: team.id,
                title: title.to_string(),
                company_name: format!("Companhia exemplo {:02}", company + 1),
                description: format!("{description} ({t}-{k})"),
                status,
                visibility,
                amount_cents,
                close_offset_days,
            });
        }
    }

    Dataset {
        teams,
        users,
        records,
    }
}

// Referência independente do OpenFGA: calculada direto da regra do plano, sem
// passar pelas relações. Um usuário vê os públicos e os privados do próprio time.
pub fn expected_access(dataset: &Dataset, user: &User) -> BTreeSet<Uuid> {
    dataset
        .records
        .iter()
        .filter(|r| r.visibility == "public" || r.team_id == user.team_id)
        .map(|r| r.id)
        .collect()
}

pub use common::openfga::Tuple;

// Tuplas das relações do modelo (authz/model.json):
// - pertencimento: user:<u> member team:<t>
// - registro -> time: team:<t> team record:<r>
// - público: user:* public record:<r> (wildcard tipado)
pub fn tuples(dataset: &Dataset) -> Vec<Tuple> {
    let mut out = Vec::new();
    for user in &dataset.users {
        out.push(Tuple {
            user: format!("user:{}", user.id),
            relation: "member",
            object: format!("team:{}", user.team_id),
        });
    }
    for record in &dataset.records {
        out.push(Tuple {
            user: format!("team:{}", record.team_id),
            relation: "team",
            object: format!("record:{}", record.id),
        });
        if record.visibility == "public" {
            out.push(Tuple {
                user: "user:*".to_string(),
                relation: "public",
                object: format!("record:{}", record.id),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contagens_batem_com_o_plano() {
        let ds = generate();
        assert_eq!(ds.teams.len(), 5);
        assert_eq!(ds.users.len(), 50);
        assert_eq!(ds.records.len(), 5_000);
        let publicos = ds
            .records
            .iter()
            .filter(|r| r.visibility == "public")
            .count();
        assert_eq!(publicos, 500);
    }

    #[test]
    fn cada_usuario_acessa_1400_registros() {
        let ds = generate();
        for user in &ds.users {
            assert_eq!(
                expected_access(&ds, user).len(),
                1_400,
                "usuário {}",
                user.name
            );
        }
    }

    #[test]
    fn tuplas_somam_5550() {
        // 50 de pertencimento + 5.000 registro–time + 500 públicos.
        let ds = generate();
        assert_eq!(tuples(&ds).len(), 5_550);
    }

    #[test]
    fn titulos_e_empresas_tem_termos_e_frequencias_variadas() {
        let ds = generate();
        let consultoria = ds
            .records
            .iter()
            .filter(|r| r.title.to_lowercase().contains("consultoria"))
            .count();
        assert!(
            consultoria > 0,
            "precisa haver títulos com o termo consultoria"
        );

        let mut por_empresa = std::collections::BTreeMap::new();
        for r in &ds.records {
            *por_empresa.entry(r.company_name.as_str()).or_insert(0usize) += 1;
        }
        let maior = por_empresa.values().max().copied().unwrap_or(0);
        let menor = por_empresa.values().min().copied().unwrap_or(0);
        assert!(
            maior >= 3 * menor,
            "frequências parecidas demais: {maior} x {menor}"
        );
    }

    #[test]
    fn mesma_entrada_mesma_saida() {
        assert_eq!(generate(), generate());
    }

    #[test]
    fn ids_sao_unicos() {
        let ds = generate();
        let unicos: BTreeSet<Uuid> = ds.records.iter().map(|r| r.id).collect();
        assert_eq!(unicos.len(), ds.records.len());
        let usuarios: BTreeSet<Uuid> = ds.users.iter().map(|u| u.id).collect();
        assert_eq!(usuarios.len(), ds.users.len());
    }

    #[test]
    fn valores_respeitam_os_checks_do_banco() {
        let ds = generate();
        assert!(ds.records.iter().all(|r| r.amount_cents >= 0));
        assert!(ds.records.iter().all(|r| STATUSES.contains(&r.status)));
        assert!(
            ds.records
                .iter()
                .all(|r| r.visibility == "team" || r.visibility == "public")
        );
    }
}
