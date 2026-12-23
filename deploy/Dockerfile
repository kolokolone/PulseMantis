FROM node:24.13.0-bookworm-slim@sha256:4660b1ca8b28d6d1906fd644abe34b2ed81d15434d26d845ef0aced307cf4b6f AS ui
WORKDIR /ui
COPY frontend/package*.json ./
RUN npm ci
COPY frontend/ .
RUN npm run check && npm run build

FROM rust:1.96.0-bookworm@sha256:5e2214abe154fe26e39f64488952e5c991eeed1d6d6da7cc8381ae83927f0cfc AS backend
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY strategy-runtime strategy-runtime
COPY migrations migrations
RUN --mount=type=cache,target=/src/target cargo build --locked --release -p server && cp target/release/server /src/pulsemantis

FROM backend AS fixture-build
RUN --mount=type=cache,target=/src/target cargo test --release --locked -p server --no-run --message-format=json > /tmp/test.json && cp "$(sed -n 's/.*"executable":"\([^"]*\/deps\/server-[a-f0-9]*\)".*/\1/p' /tmp/test.json | tail -1)" /src/fixture

FROM caddy:2.10.2-alpine@sha256:4c6e91c6ed0e2fa03efd5b44747b625fec79bc9cd06ac5235a779726618e530d AS proxy
FROM python:3.13-slim-bookworm@sha256:e7eb637a371cde6969075753238611dfda78dc9eeea4b5790708ebf4f1addee7 AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends curl ca-certificates && rm -rf /var/lib/apt/lists/* && install -d -o 10001 -g 10001 /data
COPY --from=proxy /usr/bin/caddy /opt/caddy
RUN cat /opt/caddy > /usr/local/bin/caddy && chmod 755 /usr/local/bin/caddy && rm /opt/caddy
COPY deploy/Caddyfile /etc/pulsemantis/Caddyfile
COPY strategy-runtime/sdk /runtime/sdk
COPY strategy-runtime/worker /runtime/worker
WORKDIR /app
COPY --from=ui /ui/dist frontend/dist
COPY --from=backend /src/pulsemantis /app/pulsemantis
USER 10001:10001
ENTRYPOINT ["/app/pulsemantis"]

# Test-only executable with deterministic public providers. Excluded from the release image.
FROM runtime AS paper-test
COPY --from=fixture-build /src/fixture /app/fixture
ENV PM_DISPOSABLE=1 PM_CONTRACT_TEST=1
ENTRYPOINT ["/app/fixture","test_venue_server","--ignored","--nocapture"]

FROM runtime AS production
