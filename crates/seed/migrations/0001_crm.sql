-- Esquema do CRM (plano, seção 3). Banco `crm`, separado do banco `openfga`.
-- Os CHECKs garantem os domínios; as chaves estrangeiras usam RESTRICT porque o case
-- não tem exclusão de dados no fluxo.

CREATE TABLE teams (
    id UUID PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    created_at TIMESTAMPTZ NOT NULL
);

CREATE TABLE users (
    id UUID PRIMARY KEY,
    team_id UUID NOT NULL REFERENCES teams (id) ON DELETE RESTRICT,
    name TEXT NOT NULL,
    email TEXT NOT NULL UNIQUE,
    created_at TIMESTAMPTZ NOT NULL
);
CREATE INDEX users_team_id_idx ON users (team_id);

CREATE TABLE crm_records (
    id UUID PRIMARY KEY,
    team_id UUID NOT NULL REFERENCES teams (id) ON DELETE RESTRICT,
    title TEXT NOT NULL,
    company_name TEXT NOT NULL,
    description TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('open', 'won', 'lost')),
    -- 'team' = privado do time; 'public' = visível a todos.
    visibility TEXT NOT NULL CHECK (visibility IN ('team', 'public')),
    amount NUMERIC(14, 2) NOT NULL CHECK (amount >= 0),
    expected_close_date DATE,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL
);
CREATE INDEX crm_records_team_id_idx ON crm_records (team_id);
CREATE INDEX crm_records_status_close_idx ON crm_records (status, expected_close_date);
