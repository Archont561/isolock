FROM mcr.microsoft.com/devcontainers/base:ubuntu-24.04

ARG PIXI_VERSION=0.87.0
ENV PIXI_CACHE_DIR=/opt/pixi-cache

RUN apt-get update \
    && apt-get install --yes --no-install-recommends ca-certificates curl gh git \
    && rm -rf /var/lib/apt/lists/*

RUN curl --fail --silent --show-error --location https://pixi.sh/install.sh --output /tmp/install-pixi.sh \
    && PIXI_VERSION="v${PIXI_VERSION}" \
        PIXI_BIN_DIR=/usr/local/bin \
        PIXI_NO_PATH_UPDATE=1 \
        bash /tmp/install-pixi.sh \
    && rm /tmp/install-pixi.sh

WORKDIR /workspaces/isolock
COPY . .

# Prewarm Pixi's package cache in the image. The workspace bind mount hides
# the image's .pixi directory, so postCreateCommand recreates those envs there.
RUN pixi install --locked --all \
    && chown -R vscode:vscode /workspaces/isolock /opt/pixi-cache
