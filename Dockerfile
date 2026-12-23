# Stage 1: Build React + Vite + Tailwind frontend
FROM oven/bun:1-alpine AS frontend-builder

WORKDIR /frontend
COPY frontend/package.json frontend/bun.lock* ./
RUN bun install --frozen-lockfile || bun install
COPY frontend ./
RUN bun run build

# Stage 2: Build Rust single binary (with embedded frontend/dist)
FROM rust:1-slim-bookworm AS backend-builder

WORKDIR /build
COPY Cargo.toml Cargo.lock* ./
COPY src ./src
COPY --from=frontend-builder /frontend/dist ./frontend/dist
RUN cargo build --release

# Stage 3: Minimal runtime image
FROM debian:bookworm-slim

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    openssh-server \
    iputils-ping \
    && rm -rf /var/lib/apt/lists/*

# Configure optional local SSH service for testing
RUN mkdir -p /var/run/sshd \
    && echo 'root:default_password' | chpasswd \
    && sed -i 's/#PermitRootLogin prohibit-password/PermitRootLogin yes/' /etc/ssh/sshd_config

WORKDIR /app

COPY --from=backend-builder /build/target/release/web-terminal /app/web-terminal
COPY start.sh /start.sh
RUN chmod +x /start.sh

VOLUME ["/app/data"]
EXPOSE 8000

CMD ["/start.sh"]
