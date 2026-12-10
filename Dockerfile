# ---------- build ----------
FROM rust:1-bookworm AS build
WORKDIR /src

# cache dependensi terpisah dari kode aplikasi
COPY Cargo.toml Cargo.lock ./
RUN mkdir -p src && echo 'fn main() {}' > src/main.rs && cargo build --release && rm -rf src

COPY src ./src
COPY templates ./templates
COPY migrations ./migrations
COPY tests ./tests
RUN cargo build --release

# ---------- runtime ----------
FROM debian:bookworm-slim

RUN apt-get update && apt-get install -y --no-install-recommends \
        chromium ca-certificates curl fonts-liberation fonts-dejavu-core tini \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY --from=build /src/target/release/nusatrack /usr/local/bin/nusatrack
# static (app.css + kop) dibaca saat runtime; templates & migrations sudah tertanam di binary
COPY static ./static

ENV CHROME_BIN=/usr/bin/chromium \
    BIND=0.0.0.0:8080 \
    UPLOAD_DIR=/data/uploads \
    COOKIE_SECURE=true \
    RUST_LOG=nusatrack=info,tower_http=info

RUN mkdir -p /data/uploads && useradd -m -u 10001 app && chown -R app /data/uploads /app
USER app

EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s \
    CMD curl -fsS http://127.0.0.1:8080/health || exit 1

ENTRYPOINT ["/usr/bin/tini", "--", "/usr/local/bin/nusatrack"]
