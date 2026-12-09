#!/usr/bin/env bash
# Prepara somente a configuração local; não inicia serviços nem chama o modelo.
set +x
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."

for comando in docker openssl; do
    if ! command -v "$comando" >/dev/null; then
        echo "Falta instalar $comando (veja o README)." >&2
        exit 1
    fi
done
docker compose version >/dev/null
if ! docker info >/dev/null 2>&1; then
    echo "Docker indisponível. Inicie o Docker e confira a permissão do seu usuário." >&2
    exit 1
fi

origem=.env.example
if [ -f .env ]; then origem=.env; fi
valor() {
    local conteudo
    conteudo="$(sed -n "s/^$1=//p" "$origem" | tail -n 1)"
    # Valores vazios entre aspas também precisam de configuração.
    if [ "$conteudo" != '""' ] && [ "$conteudo" != "''" ]; then
        printf '%s' "$conteudo"
    fi
}

# Nunca inventar outra senha para um banco que já tem dados.
if [ -z "$(valor POSTGRES_PASSWORD)" ] || [ -z "$(valor OPENFGA_DB_PASSWORD)" ]; then
    if docker volume inspect case-atlas_pgdata >/dev/null 2>&1; then
        echo "Já existe um banco local. Recupere POSTGRES_PASSWORD e OPENFGA_DB_PASSWORD no .env; as senhas não serão substituídas." >&2
        exit 1
    fi
fi

chave="$(valor OPENROUTER_API_KEY)"
if [ -z "$chave" ]; then
    chave="${OPENROUTER_API_KEY:-}"
    if [ -z "$chave" ]; then
        if [ ! -t 0 ]; then
            echo "Informe OPENROUTER_API_KEY no ambiente ou execute este script em um terminal para digitá-la sem exibição." >&2
            exit 1
        fi
        read -r -s -p "Cole sua chave do OpenRouter (entrada oculta): " chave
        printf '\n'
    fi
    # O formato simples evita interpolação do Compose e linhas extras no .env.
    if [[ ! "$chave" =~ ^[A-Za-z0-9_.-]+$ ]]; then
        echo "Chave vazia ou com caracteres inesperados. Confira e tente novamente." >&2
        exit 1
    fi
fi

temporario="$(mktemp .env.tmp.XXXXXX)"
trap 'rm -f "$temporario"' EXIT
cp "$origem" "$temporario"
chmod 600 "$temporario"
gravar() {
    local nome="$1" conteudo="$2" linha encontrado=0
    local linhas=()
    while IFS= read -r linha || [ -n "$linha" ]; do
        if [[ "$linha" == "$nome="* ]]; then
            linhas+=("$nome=$conteudo")
            encontrado=1
        else
            linhas+=("$linha")
        fi
    done < "$temporario"
    if [ "$encontrado" = 0 ]; then linhas+=("$nome=$conteudo"); fi
    printf '%s\n' "${linhas[@]}" > "$temporario"
}
if [ -z "$(valor OPENROUTER_API_KEY)" ]; then gravar OPENROUTER_API_KEY "$chave"; fi
for nome in POSTGRES_PASSWORD OPENFGA_DB_PASSWORD CURSOR_HMAC_KEY; do
    if [ -z "$(valor "$nome")" ]; then
        if ! segredo="$(openssl rand -hex 32)" || [[ ! "$segredo" =~ ^[0-9a-f]{64}$ ]]; then
            echo "Não foi possível gerar o segredo local; configuração anterior preservada." >&2
            exit 1
        fi
        gravar "$nome" "$segredo"
    fi
done
mv "$temporario" .env
echo "Configuração local pronta. Valores existentes preservados; .env acessível somente ao seu usuário."
