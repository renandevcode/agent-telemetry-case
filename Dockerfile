# Imagem compartilhada pelos serviços da aplicação.
# Uma única compilação do workspace gera todos os binários; o runtime contém só eles.
# Cada serviço do compose escolhe seu binário pelo entrypoint (agent, search-api ou seed).

# Versão fixada: 1.100.0 (rust:1.100.0-slim-trixie). Atualize aqui, não com "latest".
FROM rust:1.100.0-slim-trixie AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release --workspace --bins --locked

# Testes de integração (cargo test -- --ignored). Parte do estágio de build, para não
# duplicar a compilação do workspace. Roda na rede Compose, com PostgreSQL e OpenFGA no ar.
FROM build AS test
CMD ["cargo", "test", "--locked", "-p", "seed", "-p", "search-api", "--", "--ignored", "--test-threads=1"]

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
USER app
EXPOSE 8080 8081
ENTRYPOINT ["/usr/local/bin/agent"]
