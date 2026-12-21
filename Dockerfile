FROM rust:1.100.1-alpine3.24 AS builder
# renovate: datasource=repology depName=alpine_3_24/cmake versioning=loose
ARG CMAKE_VERSION=4.2.3-r0
# renovate: datasource=repology depName=alpine_3_24/make versioning=loose
ARG MAKE_VERSION=4.4.1-r4
RUN apk add --no-cache cmake="${CMAKE_VERSION}" make="${MAKE_VERSION}"
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/common/Cargo.toml crates/common/
COPY services/aurral-guard/Cargo.toml services/aurral-guard/
COPY services/check/Cargo.toml services/check/
COPY services/dashboard/Cargo.toml services/dashboard/
COPY services/discord-posts/Cargo.toml services/discord-posts/
COPY services/grabs-bot/Cargo.toml services/grabs-bot/
COPY services/music-bot/Cargo.toml services/music-bot/
COPY services/policy/Cargo.toml services/policy/
COPY services/pr-radar/Cargo.toml services/pr-radar/
COPY services/ratio/Cargo.toml services/ratio/
COPY services/sagas/Cargo.toml services/sagas/
COPY services/twitch-drops-bot/Cargo.toml services/twitch-drops-bot/
COPY services/ups/Cargo.toml services/ups/
COPY tests/repo/Cargo.toml tests/repo/
COPY tools/checkup/Cargo.toml tools/checkup/
RUN mkdir -p crates/common/src tests/repo/src && \
    touch crates/common/src/lib.rs tests/repo/src/lib.rs && \
    for manifest in services/*/Cargo.toml tools/*/Cargo.toml; do \
        mkdir -p "${manifest%/Cargo.toml}/src" && \
        echo 'fn main() {}' > "${manifest%/Cargo.toml}/src/main.rs"; \
    done && \
    cargo build --release --locked --workspace
COPY crates crates
COPY services services
RUN touch crates/*/src/lib.rs services/*/src/main.rs && \
    cargo build --release --locked --workspace

FROM scratch AS aurral-guard
COPY --from=builder /src/target/release/aurral-guard /aurral-guard
ENTRYPOINT ["/aurral-guard"]

FROM docker:29.10.1-cli-alpine3.24 AS check
COPY --from=builder /src/target/release/check /check
ENTRYPOINT ["/check"]

FROM scratch AS dashboard
COPY --from=builder /src/target/release/dashboard /dashboard
ENTRYPOINT ["/dashboard"]

FROM scratch AS discord-posts
COPY --from=builder /src/target/release/discord-posts /discord-posts
ENTRYPOINT ["/discord-posts"]

FROM scratch AS grabs-bot
COPY --from=builder /src/target/release/grabs-bot /grabs-bot
ENTRYPOINT ["/grabs-bot"]

FROM node:26.15.1-alpine3.24 AS music-bot
# renovate: datasource=github-releases depName=yt-dlp/yt-dlp versioning=loose
ARG YT_DLP_VERSION=2026.12.12
ADD https://github.com/yt-dlp/yt-dlp/releases/download/${YT_DLP_VERSION}/yt-dlp_musllinux.zip /tmp/yt-dlp.zip
RUN unzip -q /tmp/yt-dlp.zip -d /opt/yt-dlp && \
    rm /tmp/yt-dlp.zip && \
    mv /opt/yt-dlp/yt-dlp_musllinux /opt/yt-dlp/yt-dlp && \
    chmod -R a+rX /opt/yt-dlp && \
    chmod a+x /opt/yt-dlp/yt-dlp && \
    /opt/yt-dlp/yt-dlp --version
ENV PATH="/opt/yt-dlp:${PATH}"
COPY --from=builder /src/target/release/music-bot /music-bot
ENTRYPOINT ["/music-bot"]

FROM scratch AS policy
COPY --from=builder /src/target/release/policy /policy
ENTRYPOINT ["/policy"]

FROM scratch AS pr-radar
COPY --from=builder /src/target/release/pr-radar /pr-radar
ENTRYPOINT ["/pr-radar"]

FROM scratch AS ratio
COPY --from=builder /src/target/release/ratio /ratio
ENTRYPOINT ["/ratio"]

FROM scratch AS sagas
COPY --from=builder /src/target/release/sagas /sagas
ENTRYPOINT ["/sagas"]

FROM scratch AS twitch-drops-bot
COPY --from=builder /src/target/release/twitch-drops-bot /twitch-drops-bot
ENTRYPOINT ["/twitch-drops-bot"]

FROM scratch AS ups
COPY --from=builder /src/target/release/ups /ups
ENTRYPOINT ["/ups"]
