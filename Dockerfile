# Build the CLI, then run it on a slim image with Chromium.
FROM rust:1.89-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release --locked -p isis-report-lib --features cli --bin isis-report

FROM debian:bookworm-slim
# Package versions follow the base image; pinning them breaks on every update.
# hadolint ignore=DL3008
RUN apt-get update \
    && apt-get install --no-install-recommends --yes \
        ca-certificates \
        chromium \
        fonts-dejavu-core \
        fonts-liberation \
        libasound2 \
        libatk-bridge2.0-0 \
        libatk1.0-0 \
        libcups2 \
        libdrm2 \
        libgbm1 \
        libgtk-3-0 \
        libnss3 \
        libx11-xcb1 \
        libxcomposite1 \
        libxdamage1 \
        libxfixes3 \
        libxkbcommon0 \
        libxrandr2 \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/isis-report /usr/local/bin/isis-report
# Docker's default seccomp profile blocks the nested user namespace Chromium's
# sandbox needs, so the container runs Chromium without its own sandbox. The
# container, the non-root user and the read-only needs remain the boundary.
RUN printf '#!/bin/sh\nexec /usr/bin/chromium --no-sandbox --disable-dev-shm-usage "$@"\n' > /usr/local/bin/chromium-container \
    && chmod 0755 /usr/local/bin/chromium-container
RUN useradd --create-home --uid 10001 report \
    && mkdir -p /data \
    && chown report:report /data
ENV CHROME=/usr/local/bin/chromium-container
ENV ISIS_REPORT_PDF_WORKERS=1
ENV HOME=/home/report
USER 10001:10001
WORKDIR /data
ENTRYPOINT ["isis-report"]
CMD ["--help"]
