#!/bin/sh
# Cria o papel e o banco do OpenFGA, separados do CRM (plano, seção 2).
# O Postgres executa este script só em volume novo. Em volume existente, o mesmo
# script pode ser rodado manualmente (ver README). A senha vem da variável
# OPENFGA_DB_PASSWORD e não é impressa aqui.
set -eu
psql -v ON_ERROR_STOP=1 -v pw="$OPENFGA_DB_PASSWORD" --username "$POSTGRES_USER" --dbname "$POSTGRES_DB" <<'EOSQL'
CREATE ROLE openfga LOGIN PASSWORD :'pw';
CREATE DATABASE openfga OWNER openfga;
EOSQL
