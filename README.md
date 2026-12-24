# WROUTER

**A local AI gateway for Claude Code, Codex, OpenCode and other coding clients.** One endpoint in front of many providers, with routing, failover and usage analytics — and every byte of your data staying on your own machine.

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux-lightgrey)](#system-requirements)
[![Version](https://img.shields.io/badge/version-0.3.2-blue)](https://github.com/iwudun/WRouter/releases)

**English** | [简体中文](README_ZH.md)

[Download](#download--install) · [Quick Start](#quick-start) · [Features](#features) · [FAQ](#faq) · [Documentation](#documentation)

---

## WHY WROUTER?

Every coding client speaks one protocol and keeps its provider config in its own format. Run two clients against three providers and you end up with four config files that drift apart, no visibility into what you spent, and no idea whether a cheap channel is actually serving the model you paid for.

WRouter sits between the client and the upstream: a single local endpoint that speaks OpenAI, Anthropic and Gemini protocols, routes per request, fails over between providers, and records what actually happened.

- **One endpoint, three protocol families** — `POST /v1/chat/completions`, `/v1/messages`, `/v1/responses`, `/v1/embeddings`, `/v1beta/models/{action}`, and Google Interactions at `/v1/interactions` or `/v1beta/interactions`.
- **Routing you can see** — model groups, priority and sticky selection, automatic failover, every decision written to the request log.
- **Provider management** — add, probe and switch providers from the desktop app (or the management HTTP API); API keys live in SQLite and are only ever returned masked.
- **Usage that adds up** — token totals, decode/output throughput, health per model, cost savings against your baseline.
- **Local-first** — no account, no telemetry, no cloud. The gateway listens on loopback by default (an explicit LAN toggle can opt in to all interfaces; the management API has its own binding and token).
- **Two shapes** — a native desktop app (CPUI, no WebView2) for Windows and Linux desktop, or a headless Linux backend (static musl binary + systemd user unit, managed over HTTP API).

## SCREENSHOTS

![Usage dashboard](docs/assets/screenshot-usage.png)

<sub>Usage dashboard — token totals, per-model health, activity heatmap and cost trend.</sub>

## DOWNLOAD & INSTALL

### SYSTEM REQUIREMENTS

| Platform | Form | Notes |
| --- | --- | --- |
| Windows 10+ | Native desktop app (CPUI) | NSIS installer, no WebView2 / no runtime DLLs |
| Linux x86_64 | Native desktop app (CPUI) | RPM or AppImage package, glibc 2.28+ baseline, X11 or Wayland (XWayland for clipboard); same UI as Windows |
| Linux x86_64 | Headless backend | RPM buildable from source (not published in Releases), glibc 2.28+ baseline, systemd user unit, no GUI dependencies; management over HTTP API |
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

1. **Open the app (Windows / Linux desktop)** — launch the desktop app; the management API listens on `http://127.0.0.1:3462` (headless Linux: use the HTTP API, see above).
2. **Add a provider** — Providers → New: base URL, API key, model list. Use *Probe* to check reachability before saving.
3. **Point your client at the gateway.**

   ```bash
   # Claude Code
   export ANTHROPIC_BASE_URL=http://127.0.0.1:3460

   # Codex / any OpenAI-compatible client
   export OPENAI_BASE_URL=http://127.0.0.1:3460/v1
   ```

4. **Watch it work** — Usage shows token totals and cost savings, Logs shows the routing decision for every request.

Ports: gateway `3460`, management `3462`. Override with `WROUTER_GATEWAY_PORT` / `WROUTER_WEB_PORT` (gateway bind host with `WROUTER_HOST`, management bind host with `WROUTER_WEB_HOST`).

## FEATURES

### ROUTING & PROVIDERS

- **Model groups** — several providers behind one model name, with priority, sticky selection and automatic failover on 5xx, timeout or empty stream.
- **Protocol translation** — OpenAI Chat/Responses, Anthropic and Gemini GenerateContent interoperate across supported protocol combinations, including streaming, tool calls and reasoning blocks.
- **Google Interactions** — native JSON + SSE relay patches only `model` and returns upstream response bytes; OpenAI Chat/Responses → Interactions conversion supports JSON + SSE. Interactions → OpenAI (P5) and Anthropic/Gemini → Interactions (P6) are not implemented yet.
- **Interactions safety defaults** — explicit `Provider/Model` only; no aggregates, `background:true`, retries, cross-provider fallback or idempotent replay. Native streams drain complete trailing frames until EOF or 500 ms after terminal state; EOF fragments are logged as `stream_incomplete`.
- **Health probes** — a five-gate reachability check that separates "key invalid" from "endpoint blocked" from "model missing".
- **Client fingerprint presets** — optional headers and body shape so upstreams that gate on client identity accept the request.

### OBSERVABILITY

- **Request logs** — protocol, provider, model, status, latency, token accounting, failover chain.
- **Usage & cost** — daily buckets (local calendar day), decode/output throughput reported separately, savings against a configurable baseline, activity heatmap.
- **Per-model health** — success rate and latency per provider/model, so a degrading channel shows up before you notice it in your editor.

### SECURITY & DATA

- **Loopback by default** — the gateway binds `127.0.0.1`; LAN exposure is an explicit opt-in. The management API binds `127.0.0.1` independently (`WROUTER_WEB_HOST`), and Docker sets it to `0.0.0.0` for port mapping.
- **Keys stay local** — SQLite `secrets` table, masked in every API response; three-state write semantics (empty/missing/`***` keeps the key, explicit `null` clears it).
- **Management API auth** — `x-wrouter-web-auth` header, token at `<data dir>/auth_token`; `/api/v1/health` and `/api/v1/capabilities` are public. RPC failures use a JSON error envelope.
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
- `docs/LESSONS.md` — engineering pitfalls and their evidence

## FAQ

**Does it upload anything?**
No. The gateway binds loopback by default, writes to local SQLite, and has no telemetry or account system.

**How do I upgrade?**
Download the new installer from [Releases](https://github.com/iwudun/WRouter/releases) and run it — there is no auto-update channel. Your data stays in `%APPDATA%\WRouter\data` (Windows) or `~/.wrouter/` (Linux) and is not migrated, so back it up first: only the latest data format is supported.

**macOS support?**
Not currently. The desktop shell targets Windows; Linux is delivered as a headless backend.

## CONTRIBUTING

Issues are welcome. PRs need a prior issue to align on direction, and are limited to small fixes (docs, dependencies, compatibility). Every commit must carry a DCO sign-off (`git commit -s`).

See [CONTRIBUTING.md](CONTRIBUTING.md) · [SECURITY.md](SECURITY.md) · [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).

## LICENSE

MIT © 2026 iwudun. Third-party notices in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
