FROM ubuntu:24.04

ENV DEBIAN_FRONTEND=noninteractive
ENV RUSTUP_HOME=/opt/rustup
ENV CARGO_HOME=/opt/cargo
ENV ELAN_HOME=/opt/elan
ENV PATH=/opt/cargo/bin:/opt/elan/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        build-essential ca-certificates curl git libssl-dev pkg-config \
        nodejs npm python3 python3-pip python3-venv tinyproxy \
    && rm -rf /var/lib/apt/lists/*

RUN curl --fail --silent --show-error --location https://static.rust-lang.org/rustup/dist/x86_64-unknown-linux-gnu/rustup-init \
        --output /tmp/rustup-init \
    && chmod 755 /tmp/rustup-init \
    && /tmp/rustup-init -y --profile minimal --default-toolchain stable --component clippy --component rustfmt \
    && rm /tmp/rustup-init

RUN curl --fail --silent --show-error --location https://raw.githubusercontent.com/leanprover/elan/master/elan-init.sh \
        --output /tmp/elan-init.sh \
    && sh /tmp/elan-init.sh -y --default-toolchain leanprover/lean4:stable \
    && rm /tmp/elan-init.sh \
    && /opt/elan/bin/elan toolchain install leanprover/lean4:stable \
    && /opt/elan/bin/elan toolchain install leanprover/lean4:v4.37.0-rc1 \
    && cp -a /opt/elan /opt/elan-seed

RUN python3 -m pip install --break-system-packages --no-cache-dir pytest

RUN curl --fail --silent --show-error --location https://nodejs.org/dist/v22.18.0/node-v22.18.0-linux-x64.tar.xz \
        --output /tmp/node.tar.xz \
    && tar -xJf /tmp/node.tar.xz -C /opt \
    && mv /opt/node-v22.18.0-linux-x64 /opt/node \
    && rm /tmp/node.tar.xz

ENV PATH=/opt/node/bin:$PATH

RUN npm install --global @openai/codex@0.174.0 @openai/codex-security@0.12.1 \
    && npm cache clean --force

COPY tinyproxy.conf /etc/tinyproxy/tinyproxy.conf
COPY openai-filter /etc/tinyproxy/openai-filter
COPY --chmod=755 entrypoint.sh /usr/local/bin/ale-swarm-entrypoint
ENTRYPOINT ["/usr/local/bin/ale-swarm-entrypoint"]