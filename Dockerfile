# syntax=docker/dockerfile:1
# SaTeX in a container: `docker run --rm -v "$PWD:/work" ghcr.io/eagleoutice/satex lint -f main.tex`.
# Build: `docker build -t satex .`. TEX_PACKAGES picks the TeX Live part of the image (see doc/wiki/ci.md).

# Both by digest, so a moved tag changes nothing; a newer image means a newer digest here.
# The Rust of the release builds (release.yml, RUST_VERSION); the slim image is all the build needs.
ARG RUST_IMAGE=rust:1.98.1-slim-trixie@sha256:4cd829461bd5c4d511c32e269da9cb8929223b666519d8004e35fc8d1d771ab7
ARG DEBIAN_IMAGE=debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979

FROM ${RUST_IMAGE} AS build
WORKDIR /src
# Unset uses every core. `--build-arg CARGO_BUILD_JOBS=4` builds on a shared machine.
ARG CARGO_BUILD_JOBS
COPY . .
# The registry and the target directory are cached between builds, so they are not in the layer.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked --bin satex \
 && strip target/release/satex \
 && cp target/release/satex /usr/local/bin/satex

FROM ${DEBIAN_IMAGE}
# LaTeX, the recommended packages and their fonts, and latexmk for `satex compile`.
# `texlive-full` covers every package but adds about 5 GB.
ARG TEX_PACKAGES="texlive-latex-recommended texlive-fonts-recommended latexmk"
RUN apt-get update \
 && apt-get install -y --no-install-recommends $TEX_PACKAGES \
 && rm -rf /var/lib/apt/lists/*
COPY --from=build /usr/local/bin/satex /usr/local/bin/satex
# Not root: what a document writes through a flaw stays this user's. The interpreted kernel is built once
# here, not on every `docker run --rm`. Only this user writes the cache; `--user "$(id -u)"` reads it.
ENV SATEX_CACHE=/var/cache/satex
RUN useradd --create-home --uid 1000 satex && install -d -o satex "$SATEX_CACHE"
USER satex
RUN satex cache build && chmod -R go+rX,go-w "$SATEX_CACHE"

LABEL org.opencontainers.image.source="https://github.com/EagleoutIce/satex-analyzer" \
      org.opencontainers.image.description="SaTeX: static analyzer and language server for TeX and LaTeX" \
      org.opencontainers.image.licenses="MIT"
WORKDIR /work
# `satex lsp --host 0.0.0.0 --port 2087` serves the language server over TCP, with a secret in `SATEX_LSP_TOKEN`.
EXPOSE 2087
ENTRYPOINT ["satex"]
CMD ["--help"]
