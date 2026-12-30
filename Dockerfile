# Build the binary, then ship it in a slim image.
FROM rust:1-slim-bookworm AS builder

WORKDIR /src
COPY Cargo.toml Cargo.lock build.rs ./
COPY assets ./assets
COPY src ./src
RUN cargo build --release --locked && cp target/release/sharelan /sharelan

FROM debian:bookworm-slim

RUN useradd --create-home --uid 1000 appuser \
    && mkdir -p /data \
    && chown -R appuser:appuser /data

COPY --from=builder /sharelan /usr/local/bin/sharelan

VOLUME ["/data"]
EXPOSE 8000

USER appuser

ENTRYPOINT ["sharelan"]
CMD ["/data", "--host", "0.0.0.0"]
