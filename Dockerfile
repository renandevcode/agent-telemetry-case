# Imagem compartilhada pelos serviços da aplicação.
# Uma única compilação do workspace gera todos os binários; o runtime contém só eles.
# Cada serviço do compose escolhe seu binário pelo entrypoint (agent, search-api ou seed).

# Versão fixada: 1.100.0 (rust:1.100.0-slim-trixie). Atualize aqui, não com "latest".
FROM rust:1.100.0-slim-trixie AS build
WORKDIR /src
# Camada 1 (cache de dependências): só manifestos e fontes vazias. Esta camada compila as
# dependências e só é refeita quando Cargo.toml, Cargo.lock ou a lista de crates mudam.
COPY Cargo.toml Cargo.lock ./
COPY crates/common/Cargo.toml crates/common/
COPY crates/telemetry/Cargo.toml crates/telemetry/
COPY crates/agent/Cargo.toml crates/agent/
COPY crates/search-api/Cargo.toml crates/search-api/
COPY crates/seed/Cargo.toml crates/seed/
COPY crates/carga/Cargo.toml crates/carga/
RUN for c in common telemetry; do mkdir -p crates/$c/src && echo "" > crates/$c/src/lib.rs; done \
 && for c in agent search-api seed; do mkdir -p crates/$c/src && echo "fn main() {}" > crates/$c/src/main.rs; done \
 && mkdir -p crates/carga/src/bin && echo "" > crates/carga/src/lib.rs \
 && for c in carga alertas; do echo "fn main() {}" > crates/carga/src/bin/$c.rs; done \
 && cargo build --release --workspace --bins --locked \
 && rm -rf crates/*/src
# Camada 2: código real. Recompila só os crates da própria workspace. O `touch` é necessário:
# o COPY preserva o mtime antigo dos fontes, e o cargo, sem ele, acharia os artefatos vazios
# da camada 1 atualizados.
COPY crates ./crates
RUN find crates -name '*.rs' -exec touch {} + && cargo build --release --workspace --bins --locked

# Testes de integração (cargo test -- --ignored). Parte do estágio de build, para não
# duplicar a compilação do workspace. Roda na rede Compose, com PostgreSQL e OpenFGA no ar.
FROM build AS test
# O teste OTLP usa provedores globais reais; rode em outro processo para não
# herdar os instrumentos em memória inicializados pelos testes de privacidade.
CMD ["sh", "-c", "cargo test --release --locked -p seed -p search-api -p agent -- --ignored --test-threads=1 --skip isolamento::real_isolamento_entre_times_e_tentativa_de_burla --skip carga_busca::carga_direta_busca --skip trace_real::integracao_telemetria_no_compose && cargo test --release --locked -p seed -p search-api -p agent trace_real::integracao_telemetria_no_compose -- --ignored --test-threads=1"]

# Runtime mínimo. Os binários dependem da libc e, para o agente, dos certificados do sistema
# (ca-certificates), usados pelo cliente HTTPS do OpenRouter.
FROM debian:trixie-slim AS runtime
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/*
RUN useradd --system --uid 10001 --no-create-home app
COPY --from=build /src/target/release/agent /usr/local/bin/agent
COPY --from=build /src/target/release/search-api /usr/local/bin/search-api
COPY --from=build /src/target/release/seed /usr/local/bin/seed
COPY --from=build /src/target/release/carga /usr/local/bin/carga
COPY --from=build /src/target/release/alertas /usr/local/bin/alertas
USER app
EXPOSE 8080 8081
ENTRYPOINT ["/usr/local/bin/agent"]
