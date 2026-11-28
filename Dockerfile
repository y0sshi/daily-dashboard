# Synology DS220+（Intel Celeron J4025 / x86_64）向け
FROM rust:1.89-bookworm AS build
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src src
COPY templates templates
COPY static static
COPY config.example.toml ./
RUN cargo build --release --locked

FROM debian:bookworm-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/*
COPY --from=build /app/target/release/daily-dashboard /usr/local/bin/daily-dashboard
ENV DASHBOARD_CONFIG=/config/config.toml \
    DASHBOARD_BIND=0.0.0.0:8080 \
    TZ=Asia/Tokyo
EXPOSE 8080
USER nobody
CMD ["daily-dashboard"]
