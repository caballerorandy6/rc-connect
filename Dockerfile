FROM node:24-slim AS web
WORKDIR /src/web
RUN npm install -g pnpm@10.19.0
COPY web/package.json web/pnpm-lock.yaml ./
RUN pnpm install --frozen-lockfile
COPY web ./
RUN pnpm build

FROM rust:1.100-slim-bookworm AS server
WORKDIR /src/server
COPY server/Cargo.toml server/Cargo.lock ./
# Compila antes las dependencias para que los cambios de código sean rápidos.
RUN mkdir src && echo 'fn main() {}' > src/main.rs && touch src/lib.rs && cargo build --release --locked && rm -rf src
COPY server ./
RUN touch src/main.rs src/lib.rs && cargo build --release --locked

FROM debian:bookworm-slim
# El grupo 10001 es el que comparte los audios con la centralita.
RUN groupadd --system --gid 10001 rcconnect && useradd --system --uid 10001 --gid rcconnect rcconnect
COPY --from=server /src/server/target/release/rc-connect /usr/local/bin/rc-connect
COPY --from=web /src/web/dist /app/web
# El volumen del horario toma este dueño la primera vez.
RUN mkdir -p /voz/horarios && chown rcconnect /voz/horarios
USER rcconnect
EXPOSE 4000
CMD ["rc-connect"]
