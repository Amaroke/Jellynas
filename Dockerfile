FROM rust:1.100.1-alpine3.24 AS builder
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY services/aurral-guard/Cargo.toml services/aurral-guard/
COPY services/check/Cargo.toml services/check/
COPY services/dashboard/Cargo.toml services/dashboard/
COPY services/discord-posts/Cargo.toml services/discord-posts/
COPY services/policy/Cargo.toml services/policy/
COPY services/ratio/Cargo.toml services/ratio/
COPY services/ups/Cargo.toml services/ups/
COPY tests/repo/Cargo.toml tests/repo/
RUN mkdir -p tests/repo/src && \
    touch tests/repo/src/lib.rs && \
    for manifest in services/*/Cargo.toml; do \
        mkdir -p "${manifest%/Cargo.toml}/src" && \
        echo 'fn main() {}' > "${manifest%/Cargo.toml}/src/main.rs"; \
    done && \
    cargo build --release --locked --workspace
COPY services services
RUN touch services/*/src/main.rs && \
    cargo build --release --locked --workspace

FROM scratch AS aurral-guard
COPY --from=builder /src/target/release/aurral-guard /aurral-guard
ENTRYPOINT ["/aurral-guard"]

FROM scratch AS check
COPY --from=builder /src/target/release/check /check
ENTRYPOINT ["/check"]

FROM scratch AS dashboard
COPY --from=builder /src/target/release/dashboard /dashboard
ENTRYPOINT ["/dashboard"]

FROM scratch AS discord-posts
COPY --from=builder /src/target/release/discord-posts /discord-posts
ENTRYPOINT ["/discord-posts"]

FROM scratch AS policy
COPY --from=builder /src/target/release/policy /policy
ENTRYPOINT ["/policy"]

FROM scratch AS ratio
COPY --from=builder /src/target/release/ratio /ratio
ENTRYPOINT ["/ratio"]

FROM scratch AS ups
COPY --from=builder /src/target/release/ups /ups
ENTRYPOINT ["/ups"]
