# Security Policy

## Supported Scope

Security reports are accepted for this repository's active code in:

- `crates/operon-rs/` (core engine, `PermissionEvaluator`, `path_guard`, `web_fetch` SSRF guard, `memory/` containment, OAuth/sync, and tool executors)
- `crates/operon-bridge/` (JSON-RPC 2.0 router, `operon` daemon binary, `browser_bridge`, and P2P `str0m` WebRTC signaling)
- `apps/tauri/` (Desktop & Mobile Tauri v2 shells, updater, and native IPC)
- `apps/ui/` (shared static TypeScript UI bundle)
- `apps/vscode/` (VS Code extension & daemon client)
- `apps/chrome/` (Chrome / Edge MV3 extension & Native Messaging host)

## Reporting a Vulnerability

Please report vulnerabilities privately to the maintainers at `heylukagray@gmail.com`.

- Do not open a public issue for a suspected security vulnerability.
- Include reproduction steps, impact, and affected paths or surfaces.
- If possible, include a minimal proof of concept.

## Response Targets

- Initial acknowledgement: within 7 days
- Triage and severity assessment: as soon as reproducible
- Fix timeline: based on severity and exploitability

## Disclosure

Public disclosure should occur only after a fix is available or maintainers approve disclosure.
