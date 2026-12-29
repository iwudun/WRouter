# WROUTER

**A local-first AI gateway for Claude Code, Codex, OpenCode and other AI clients.** One endpoint in front of many providers — unified routing, failover, per-key access control, cost tracking and call logs, managed from a native desktop app. Every byte of your data stays on your own machine.

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux-lightgrey)](#system-requirements)
[![Version](https://img.shields.io/badge/version-0.3.4-blue)](https://github.com/iwudun/WRouter/releases)

**English** | [简体中文](README_ZH.md)

[Why WRouter](#why-wrouter) · [Download](#download--install) · [Quick Start](#quick-start) · [Features](#features) · [Build from source](#build-from-source) · [FAQ](#faq) · [Documentation](#documentation)

---

## WHY WROUTER?

Every AI client speaks one protocol and keeps its provider config in its own format. Run three clients against four providers and you end up with a dozen config files that drift apart, keys pasted everywhere, no idea what you spent, and no record of why a request failed.

WRouter sits between the client and the upstream: a single local endpoint that speaks the OpenAI, Anthropic and Gemini protocols, routes each request, fails over between providers, and records what actually happened.

- **One endpoint, three protocol families** — `POST /v1/chat/completions`, `/v1/messages`, `/v1/responses`, `/v1/embeddings`, `/v1beta/models/{action}`, plus Google Interactions.
- **Routing you can see** — model groups with priority, sticky selection and automatic failover; every decision written to the call log.
- **Keys under your control** — routing keys with token / cost quotas plus per-key source and IP/CIDR restrictions.
- **Costs that add up** — per-model pricing, token and cost totals, cache hit rate, decode/output throughput and per-model health.
- **A native desktop app** — CPUI (pure Rust, CPU-rendered, no WebView) on Windows and Linux; light/dark theme, Chinese/English UI.
- **Local-first** — no account, no telemetry, no cloud. Loopback by default; external access is an explicit opt-in.

<!-- Screenshots are on hold: add a SCREENSHOTS section (## heading + image) here once images of the CPUI native desktop app are available. -->

## DOWNLOAD & INSTALL

### SYSTEM REQUIREMENTS

| Platform | Form | Notes |
| --- | --- | --- |
| Windows 10+ | Native desktop app (CPUI) | NSIS installer, no WebView2 / no runtime DLLs |
| Linux x86_64 | Native desktop app (CPUI) | RPM or AppImage package, glibc 2.28+ baseline, X11 or Wayland (XWayland for clipboard); same UI as Windows |
| Linux x86_64 | Headless backend | RPM buildable from source (not published in Releases), glibc 2.28+ baseline, systemd user unit, no GUI dependencies; managed over HTTP API |
| macOS | **Not supported** | No build is produced or tested |

### WINDOWS

Download `wrouter-desktop-<version>-x64-setup.exe` from [Releases](https://github.com/iwudun/WRouter/releases) and run it. The installer is unsigned; SmartScreen may ask for confirmation.

Data lives in `%APPDATA%\WRouter\data` and survives uninstall.

### LINUX

Desktop app (same CPUI UI as Windows):

```bash
sudo rpm -i wrouter-desktop-<version>-1.el8.x86_64.rpm

# or AppImage (requires FUSE / libfuse2; set APPIMAGE_EXTRACT_AND_RUN=1 if FUSE is unavailable)
chmod +x wrouter-desktop-<version>-x86_64.AppImage
./wrouter-desktop-<version>-x86_64.AppImage
```

The desktop shell embeds its own backend and listens on `127.0.0.1:3460` / `3462`. If you also installed the headless RPM, disable its systemd user service first to avoid port conflicts:

```bash
systemctl --user disable --now wrouter.service
```

Headless backend (servers / Docker / HTTP API only): starting with 0.3.2, Releases no longer publish the headless RPM; build it from source with `npm run build:rpm` or use the Docker image.

```bash
sudo rpm -i wrouter-<version>-1.el8.x86_64.rpm
systemctl --user enable --now wrouter
```

There is no web console on Linux or Docker. For the headless backend, manage it through the HTTP API on `http://127.0.0.1:3462` with the token in `~/.wrouter/auth_token` — see [08 无界面管理](docs/reference/08-无界面管理.md) for endpoints, 25 RPC method shapes and curl examples. Data lives in `~/.wrouter/` (shared by both forms).

## QUICK START

1. **Install and open the app** — Windows installer, Linux RPM or AppImage (see above). A default routing key is created on first launch; find it under **Routing Keys**.
2. **Add a provider** — Model management → New: base URL, API key, model list. Use *Probe* to check reachability before saving.
3. **Point your client at the gateway.** The key is your routing key from step 1.

   ```bash
   # Claude Code
   export ANTHROPIC_BASE_URL=http://127.0.0.1:3460
   export ANTHROPIC_AUTH_TOKEN=<routing key>

   # Codex / any OpenAI-compatible client
   export OPENAI_BASE_URL=http://127.0.0.1:3460/v1
   export OPENAI_API_KEY=<routing key>

   # Gemini clients: base URL http://127.0.0.1:3460
   ```

4. **Watch it work** — Usage statistics shows tokens, cost and cache hit rate; Call Logs shows the routing decision, tokens and failure reason of every request.

Ports: gateway `3460`, management `3462`. Override with `WROUTER_GATEWAY_PORT` / `WROUTER_WEB_PORT` (bind hosts with `WROUTER_HOST` / `WROUTER_WEB_HOST`).

## FEATURES

### ROUTING & PROVIDERS

- **Model groups** — several providers behind one name, with priority, weight, sticky selection and automatic failover on 5xx, timeout or empty stream.
- **Protocol translation** — OpenAI Chat/Responses, Anthropic Messages and Gemini GenerateContent interoperate across supported combinations, including streaming, tool calls and reasoning blocks.
- **Google Interactions** — native pass-through, plus OpenAI Chat/Responses → Interactions conversion (JSON + SSE). Interactions → OpenAI and Anthropic/Gemini → Interactions are not implemented.
- **Three-layer retry & fallback** — same-provider retry → candidate chain → execution plan, with circuit breaking and connectivity probes.
- **Provider management** — endpoints (base or full URL, five wire slots including `gemini_interactions`), model lists with per-model wire bindings, client fingerprint presets and outbound proxy presets.

### ACCESS CONTROL

- **Routing keys** — required on every data-plane request (`x-api-key` or `Authorization: Bearer`).
- **Quotas** — token limits per window or lifetime, and cost limits per key, enforced against actual usage.
- **Access restrictions** — each key can be limited to loopback (`local`) or external (`external`) requests, and to an IP/CIDR allowlist (`allowedIps`); violations get `403`. The source is judged by the TCP peer address, never by `Host` or `X-Forwarded-For`. The management token only works on the data plane from loopback, and a global IP/CIDR blocklist lives in `security.blockedIps`.

### OBSERVABILITY & COST

- **Call logs** — protocol, provider, model, status, latency, tokens, failover chain and request source, with status / source / stream filters; optional request/response body capture.
- **Usage statistics** — by provider, model and key: token totals, cost (priced / unpriced), cache hit rate, success rate, first-token latency and decode/output speed.
- **Per-model pricing** — input / output / cache-read / cache-write prices with long-context tiers; display currency and exchange rate are configurable.

### CACHE AFFINITY

- **Session stickiness & prefix pinning** — keep a session on the same upstream so provider prompt caches keep hitting; cache reads, writes and their pricing are tracked.

### DESKTOP APP

- **Native CPUI shell** — pure Rust immediate-mode UI with no WebView, the same interface on Windows and Linux; light/dark theme, Chinese/English, launch at login, and pause/resume the gateway without leaving the app.

### SECURITY & DATA

- **Loopback by default** — the gateway binds `127.0.0.1`; external exposure is an explicit toggle. The management API binds `127.0.0.1` independently (`WROUTER_WEB_HOST`), and Docker sets it to `0.0.0.0` for port mapping.
- **Keys stay local** — SQLite `secrets` table, masked in every API response; three-state write semantics (missing / `***` keeps the key, explicit `null` clears it).
- **Back up before upgrading** — only the latest data format is supported. Old config keys are not read and SQLite rows are not migrated.

## BUILD FROM SOURCE

Requires Node.js ≥ 20 (22 recommended) and Rust 1.98 (pinned in `backend/rust-toolchain.toml`). Windows additionally needs VS Build Tools 2022 + `x86_64-pc-windows-msvc`, NSIS 3.x for the installer, and WinLibs MinGW for the GNU-host backend workspace; Docker is only needed for Linux packaging.

```bash
npm run setup              # install deps and build the backend binary (idempotent)
npm run dev                # CPUI native desktop shell (cargo run -p wrouter-desktop)
npm run build:win          # Windows installer (cargo + makensis)
npm run build:linux-desktop # Linux desktop AppImage (cargo zigbuild, glibc 2.28 baseline)
npm run build:rpm          # Linux headless RPM, manual build only (not in Releases)
```

On Linux, install `libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libfontconfig1-dev libx11-dev libxcb1-dev`, plus `cargo-zigbuild` and `zig` for the glibc 2.28 desktop build; use `CARGO_BUILD_TARGET=x86_64-unknown-linux-gnu` when invoking raw `cargo` commands in `desktop/` (the repo config defaults to Windows MSVC).

Gates:

```bash
bash scripts/check-rust.sh                          # purity + fmt + clippy + backend tests
cd desktop && cargo fmt -- --check && cargo clippy -- -D warnings && cargo test
node scripts/validate-capabilities.mjs              # contract ↔ backend ↔ desktop client
npm run version:check                               # version consistency
```

`cargo fmt --check` and `cargo clippy -D warnings` already report pre-existing findings on `master`; judge your change incrementally and never reformat the whole tree. Details in [docs/reference/05](docs/reference/05-开发指南.md).

## DOCUMENTATION

Reference docs are written in Chinese for now.

- [01 Overview](docs/reference/01-项目概览.md) · [02 Architecture](docs/reference/02-架构设计.md) · [03 Protocols & Routing](docs/reference/03-网关协议与路由.md) · [04 Features & Compatibility](docs/reference/04-功能与兼容性.md) · [05 Development](docs/reference/05-开发指南.md) · [06 Build & Release](docs/reference/06-构建与发布.md) · [07 FAQ & Limitations](docs/reference/07-FAQ与已知限制.md) · [08 Headless Management](docs/reference/08-无界面管理.md)
- `docs/design/` — module-level design notes
- [Releases](https://github.com/iwudun/WRouter/releases) — per-version changes (features / improvements / fixes)

## FAQ

**Does it upload anything?**
No. The gateway binds loopback by default, writes to local SQLite, and has no telemetry or account system.

**Which clients work with it?**
Anything that speaks the OpenAI, Anthropic or Gemini HTTP API and lets you set a base URL and a key: Claude Code, Codex, OpenCode and most OpenAI-compatible tools.

**How do I upgrade?**
Use "Check for Updates" in Settings → About; if a new version exists it opens the [Releases](https://github.com/iwudun/WRouter/releases) page where you download and run the new installer. Nothing is downloaded or installed automatically. The Windows installer upgrades in place from 0.2.6. Your data stays in `%APPDATA%\WRouter\data` (Windows) or `~/.wrouter/` (Linux) and is not migrated, so back it up first: only the latest data format is supported.

**Is there a web console?**
No. The desktop app is a native CPUI shell with no WebView. On headless Linux and Docker, manage the gateway through the HTTP API (see [08 无界面管理](docs/reference/08-无界面管理.md)).

**macOS support?**
Not currently. The desktop app targets Windows and Linux; no macOS build is produced or tested.

## CONTRIBUTING

Issues are welcome. PRs need a prior issue to align on direction, and are limited to small fixes (docs, dependencies, compatibility). Every commit must carry a DCO sign-off (`git commit -s`).

See [CONTRIBUTING.md](CONTRIBUTING.md) · [SECURITY.md](SECURITY.md) · [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).

## LICENSE

MIT © 2026 iwudun. Third-party notices in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
