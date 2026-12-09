FROM rust:1-slim-bookworm AS build
WORKDIR /src
COPY Cargo.lock ./
COPY server ./server
RUN printf '[workspace]\nresolver = "3"\nmembers = ["server"]\n\n[profile.release]\nopt-level = "s"\nlto = true\ncodegen-units = 1\nstrip = true\n' > Cargo.toml \
 && cargo build --release -p wirechat-server

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=build /src/target/release/wirechat-server /wirechat-server
EXPOSE 49369/tcp 49369/udp
ENTRYPOINT ["/wirechat-server"]
