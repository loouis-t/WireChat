<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" alt="WireChat" width="128" height="128">
</p>

<h1 align="center">WireChat</h1>

<p align="center">
  Peer-to-peer messaging where every conversation travels through its own WireGuard tunnel.<br>
  A native desktop app: no VPN interface, no admin rights, no account, no central server holding your messages.
</p>

<p align="center">
  <a href="https://github.com/loouis-t/WireChat/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/loouis-t/WireChat/actions/workflows/ci.yml/badge.svg"></a>
  <img alt="Platforms" src="https://img.shields.io/badge/platforms-macOS%20%7C%20Linux-lightgrey">
  <img alt="Rust" src="https://img.shields.io/badge/rust-stable-orange">
  <img alt="License" src="https://img.shields.io/badge/license-LGPL--2.0--only-blue">
</p>

---

> **Honest disclaimer.** WireChat is a wildly overkill and objectively inefficient way to send "hey, you there?" to a friend. To deliver a handful of words it brings up a dedicated WireGuard tunnel per contact, runs a whole userspace TCP/IP stack, punches holes through NATs and keeps a tiny STUN server alive. Signal, Matrix or a text message would get there faster, with less ceremony and with far fewer ways to fail. It exists because it is fun to build, so use it for the pleasure of it and not because it makes sense.

## Features

- **End-to-end encrypted by construction**: each contact is a dedicated WireGuard peer. Messages never leave the tunnel, and the sender of a message is the contact whose tunnel carried it, never a field inside the message.
- **Userland WireGuard**: [boringtun](https://github.com/cloudflare/boringtun) and a userspace TCP/IP stack ([onetun](https://github.com/aramperes/onetun), forked). Nothing to install, nothing to configure on the system.
- **Zero configuration**: a random WireGuard address and a key pair are generated on first launch; your public address is detected for you.
- **Works behind most home routers**: STUN-based hole punching with a tiny self-hostable server, and tunnels that follow a contact whose address changes, even when you both moved.
- **Reliable delivery**: messages are queued per contact, sent in order, retried with backoff and deduplicated on the receiving side. Nothing is lost if the contact is offline.
- **Pairing by QR code, file or text**: a WireGuard `[Peer]` configuration is the only thing two people exchange.
- **Native and light**: [Tauri 2](https://tauri.app) (Rust) with a [Nuxt 4](https://nuxt.com) + [Nuxt UI](https://ui.nuxt.com) front, light and dark themes, French interface.

## Install

Download the installer for your platform from the [Releases](https://github.com/loouis-t/WireChat/releases) page: macOS (Apple Silicon) and Linux.

> The macOS builds are not notarized yet, so Gatekeeper blocks the first launch. Remove the quarantine flag once after installing: `xattr -cr /Applications/WireChat.app`. On macOS versions that still offer it, **Open Anyway** in *System Settings → Privacy & Security* works too.

## Getting started

1. Open the app and pick a nickname in the profile menu (bottom left → **Paramètres**). Everything else is automatic.
2. Open **Partager ma configuration** and show the QR code (or send the text) to your contact.
3. Your contact imports it in **Nouveau contact** (QR scan, file or paste). The app then displays *their* configuration, made for your pairing.
4. Scan it on your side: the exchange is complete and you can chat.

A configuration is single use. It carries a UDP port reserved for one contact, so handing the same one to several people makes them compete for it.

## How it works

```
  Nuxt UI ──invoke / events──▶ Engine ──▶ SQLite
                                 │
                                 ├─ one Tunnel per contact (own UDP port, own WireGuard peer)
                                 │    ├─ courier : ordered queue, POST /receive through the tunnel
                                 │    └─ inbox   : axum server fed by the tunnel's remote port forward
                                 └─ coordination server (optional): STUN + public address
```

- **Transport**: HTTP over the tunnel. The local side talks to a forwarded loopback port, the remote side is served by a per-contact `axum` inbox bound to `127.0.0.1` only. The app exposes nothing on your network.
- **Identity**: the private key is generated on first launch, never leaves the Rust side and lives in `profile.json` in the app data directory (created with mode `0600`). **Paramètres → Options avancées → Régénérer mon identité** replaces the key and the address; your contacts must then import your new configuration.
- **Addressing**: the WireGuard address is drawn at random in `10.0.0.0/8` and only has to differ from your contacts'. The address you advertise comes, in order, from your explicit setting, the address a STUN server observed for that very tunnel socket, the coordination server's `/whoami`, then your global IPv6.
- **Delivery**: every message has a random identifier. The courier of a tunnel delivers messages one at a time, in order, retrying with exponential backoff until the contact acknowledges; the inbox ignores identifiers it has already stored, so a retry never duplicates a message.
- **Roaming**: a tunnel answers the last authenticated source address, so a contact whose IP or port changed finds its way back as soon as it sends a packet.
- **Storage**: SQLite through `sqlx`, migrations embedded in the binary. Everything is async on `tokio`.

### Security model

| | |
| --- | --- |
| Confidentiality and integrity | WireGuard (Noise IK, ChaCha20-Poly1305). Only a contact holding the key you imported can talk to you. |
| Authentication of the sender | Implicit: the tunnel's peer key. Messages carry no identity of their own. |
| What the coordination server sees | The IP and port of anyone querying it, and nothing else. It never sees a message, a key or a contact list; rendezvous records are opaque to it. |
| Metadata | Contacts see your public address; there is no relay hiding it. |
| Webview | A strict Content Security Policy, and every IPC command lives in the Rust process. |

This is a student project, not an audited secure messenger: treat it accordingly.

## NAT traversal and the coordination server

Two contacts behind home routers cannot normally reach each other without opening ports. `server/` is a small, optional service that makes it work in most cases. It keeps nothing on disk and nothing that identifies anyone:

- **STUN (UDP 49369)** tells a client the public `ip:port` its packets come from. Each tunnel asks from its own WireGuard socket, so the address it learns is the one the NAT gave to that very socket. That address goes into the configuration you share, and the tunnel refreshes it every 20 seconds, which also keeps the NAT mapping alive. Both contacts then send to each other at the same time, which opens the way through most cone NATs.
- **Rendezvous (`POST /rendezvous`)** lets a contact learn your new address when you change network (Wi-Fi, tethering, a router reboot). Every 20 seconds your app publishes the address STUN reported for each tunnel and fetches the ones your contacts published, in one batched request. Each record is encrypted and authenticated (ChaCha20-Poly1305) with a key derived from the X25519 secret you share with that contact, and stored under an identifier derived from the same secret, so the server cannot read it, nobody else can forge or even locate it, and it is forgotten after 5 minutes. On receiving a fresh record, the tunnel sends an authenticated probe to the announced address; the tunnel only moves to it once the contact answers from there.
- **HTTP (TCP 49369)**: `GET /whoami` returns the caller's public IP (fallback when STUN is unreachable). If `WG_INTERFACE` is set, `POST /get_endpoint` answers "which endpoint does this public key have right now?" from `wg show`; that needs `wg` and the interface, so run the binary on the WireGuard host rather than in the container (it refuses to start otherwise).

Abuse protection needs no shared secret: each caller (an IPv6 /64 counts as one) is limited to 60 requests a minute, bodies are capped at 1 KB (96 KB for the rendezvous batch), and a request coming from a private or loopback address (a reverse proxy) is attributed to the last `X-Forwarded-For` hop.

| Variable | Default | |
| --- | --- | --- |
| `BIND_ADDRESS` | `0.0.0.0:49369` | HTTP |
| `STUN_BIND` | `[::]:49369`, else `0.0.0.0:49369` | UDP |
| `WG_INTERFACE` | unset | enables `/get_endpoint` |

```sh
cargo run -p wirechat-server --release
docker build -f server/Dockerfile -t wirechat-server .
```

**Deploying on Coolify** (or any Docker host): create a Dockerfile application on this repository with base directory `/` and Dockerfile location `/server/Dockerfile` (the build needs the repository root as its context), expose HTTP port `49369` behind a domain (TLS comes from the proxy), add a **UDP port mapping `49369:49369/udp`** and open that port in the host firewall. Then enter `https://your-domain` as the coordination server in the app settings; the STUN address is derived from it (**Serveur STUN** overrides it). Verify from outside that the reported port is the real one: if Docker's userland proxy handles the UDP flow, the source address is wrong and the service needs host networking.

Limits: this is hole punching, not a relay. It fails through a symmetric NAT or most carrier-grade NATs, where the port changes for every destination. Those cases need an open port, an IPv6 address or a TURN relay, which is not implemented.

## Development

Prerequisites: Rust (stable), [Bun](https://bun.sh), Node.js 26 (Nuxt's CLI runs on it unless you use `bun --bun`), and [Tauri's system dependencies](https://tauri.app/start/prerequisites/). The onetun fork must sit next to this repository:

```sh
git clone -b wirechat https://github.com/loouis-t/onetun ../onetun
bun install
bun run dev        # the app, with hot reload
bun run build      # installers in target/release/bundle
bun run test       # cargo test --workspace
```

Useful checks before sending a change:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
bun run --cwd front typecheck
```

The test suite includes end-to-end tests where two engines exchange messages through real WireGuard tunnels over the loopback interface (IPv4, IPv6 and mixed), covering queueing, retries, endpoint changes, address roaming, rendezvous after a network change, reply invitations, STUN-advertised addresses and deduplication, plus unit tests for the invitation format, the STUN codec (against RFC 5769) and the server.

### Project layout

```
front/       Nuxt app: pages, components, a composable talking to Tauri
src-tauri/   Rust app: engine, tunnels, courier, inbox, database, Tauri commands, e2e tests
server/      Coordination server: STUN, /whoami, rendezvous, rate limiting; Dockerfile
.github/     CI and release workflows
```

### Icon

The app icon is [src-tauri/icon.svg](src-tauri/icon.svg): two facing message bubbles, one solid and one outlined, in the coral that is also the primary colour of the interface. To regenerate every platform size:

```sh
cd src-tauri && bunx tauri icon icon.svg
```

## Continuous integration and releases

- **CI** (`.github/workflows/ci.yml`) runs on every push and pull request: formatting, clippy, tests and the front type check.
- **Releases** (`.github/workflows/release.yml`): pushing a tag such as `v0.1.0` builds the macOS (Apple Silicon) and Linux installers and attaches them to a draft release.

Both workflows check out the onetun fork from `loouis-t/onetun`, branch `wirechat`, so the changes it carries must be pushed there.

## Roadmap

- TURN relay for symmetric NAT and carrier-grade NAT.
- Code signing and notarization for macOS.
- Typed errors, per-contact tunnel status in the interface and persisted unread counters.

## Credits

Built by Louis Travaux, Léo Portet, Yan Arresseguet and Pacôme Texier, on top of [onetun](https://github.com/aramperes/onetun) by Aram Peres, [boringtun](https://github.com/cloudflare/boringtun), [smoltcp](https://github.com/smoltcp-rs/smoltcp), [Tauri](https://tauri.app) and [Nuxt UI](https://ui.nuxt.com).

## License

LGPL-2.0-only, as declared in the crate manifests.
