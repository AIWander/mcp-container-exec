FROM ubuntu:24.04

ENV DEBIAN_FRONTEND=noninteractive

# ---- System packages ----
RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential \
    git \
    curl \
    ca-certificates \
    python3 \
    python3-pip \
    python3-venv \
    libssl-dev \
    pkg-config \
    && rm -rf /var/lib/apt/lists/*

# ---- Node.js 20.x ----
RUN curl -fsSL https://deb.nodesource.com/setup_20.x | bash - && \
    apt-get install -y --no-install-recommends nodejs && \
    rm -rf /var/lib/apt/lists/*

# ---- Rust (system-wide) ----
ENV RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH=/usr/local/cargo/bin:$PATH

RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | \
    sh -s -- -y --default-toolchain stable --no-modify-path && \
    chmod -R a+r /usr/local/rustup /usr/local/cargo && \
    rustc --version && cargo --version

# ---- Non-root user ----
RUN useradd -m -u 1001 -s /bin/bash coder

# ---- Workspace ----
RUN mkdir -p /workspace && chown coder:coder /workspace
WORKDIR /workspace

# ---- Entrypoint ----
COPY entrypoint.sh /usr/local/bin/entrypoint.sh
RUN chmod +x /usr/local/bin/entrypoint.sh

USER coder
ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]
CMD ["bash"]
