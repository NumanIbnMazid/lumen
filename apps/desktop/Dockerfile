# ---- Stage 1: build --------------------------------------------------------
FROM ubuntu:22.04 AS builder

ENV DEBIAN_FRONTEND=noninteractive

# Tauri v2 build dependencies
RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential \
    curl \
    wget \
    file \
    ca-certificates \
    gnupg \
    # WebKit / GTK
    libwebkit2gtk-4.1-dev \
    libgtk-3-dev \
    libayatana-appindicator3-dev \
    librsvg2-dev \
    libssl-dev \
    # Audio (cpal / ALSA)
    libasound2-dev \
    && rm -rf /var/lib/apt/lists/*

# Node.js 20 LTS
RUN curl -fsSL https://deb.nodesource.com/setup_20.x | bash - \
    && apt-get install -y --no-install-recommends nodejs \
    && rm -rf /var/lib/apt/lists/*

# pnpm
RUN npm install -g pnpm@9

# Rust (stable)
RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
    | sh -s -- -y --default-toolchain stable --profile minimal
ENV PATH="/root/.cargo/bin:${PATH}"

WORKDIR /workspace

# Copy workspace manifests first so dependency layers are cached
COPY package.json pnpm-workspace.yaml pnpm-lock.yaml turbo.json tsconfig.base.json ./
COPY packages ./packages
COPY Cargo.toml Cargo.lock ./

# Copy the desktop app
COPY apps/desktop ./apps/desktop

# Install Node dependencies
RUN pnpm install --frozen-lockfile

# Build — tauri build runs vite build then cargo compile with embedded assets
WORKDIR /workspace/apps/desktop
RUN pnpm build:frontend
RUN cargo build --release --manifest-path src-tauri/Cargo.toml

# ---- Stage 2: runtime -------------------------------------------------------
FROM ubuntu:22.04

ENV DEBIAN_FRONTEND=noninteractive

RUN apt-get update && apt-get install -y --no-install-recommends \
    # WebKit runtime
    libwebkit2gtk-4.1-0 \
    libgtk-3-0 \
    libayatana-appindicator3-1 \
    librsvg2-2 \
    libssl3 \
    # X11 / display
    libx11-6 \
    libxext6 \
    libxcb1 \
    # Virtual framebuffer + VNC server so the app runs headlessly and is
    # accessible via any VNC client at localhost:5900
    xvfb \
    x11vnc \
    # Audio (ALSA)
    libasound2 \
    # PulseAudio client (optional — used when PA is running on the host)
    libpulse0 \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder \
    /workspace/target/release/lumen \
    /usr/local/bin/lumen

COPY apps/desktop/entrypoint.sh /entrypoint.sh
RUN chmod +x /entrypoint.sh

EXPOSE 5900

ENTRYPOINT ["/entrypoint.sh"]
