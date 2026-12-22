# One image: Rust API serves the built React app as static files.
FROM node:22-alpine AS web
WORKDIR /web
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci
COPY frontend/ ./
RUN npm run build

FROM rust:1-bookworm AS api
WORKDIR /app
COPY backend/ ./
RUN cargo build --release --locked

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=api /app/target/release/server /usr/local/bin/server
COPY --from=web /web/dist /app/static
ENV STATIC_DIR=/app/static PORT=8080 RUST_LOG=info
EXPOSE 8080
CMD ["server"]
