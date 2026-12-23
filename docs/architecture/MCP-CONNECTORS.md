# Operon MCP Connectors

Operon uses Model Context Protocol (MCP) servers as tool providers in **Work** sessions. You can add a server manually, find one in the official MCP Registry, or browse a plugin marketplace that bundles MCP connection settings.

## What Works

| Capability | Current behavior |
| :--- | :--- |
| Manual setup | **Settings → Connectors → Add → Add custom MCP** accepts a local stdio command and environment variables, or a Streamable HTTP endpoint and custom headers. |
| Official MCP Registry | **Browse** defaults to **O-Hub** (a health-checked, filtered MCP Registry v0.1 snapshot on GitHub Pages) and keeps the **Official MCP Registry** selectable in the source picker. Search queries the selected registry. Compatible public npm packages can be installed directly. Other package listings show their setup requirements. |
| Git, Registry, and local marketplaces | **Add a marketplace** saves a GitHub shorthand, Git URL, HTTPS MCP Registry URL (`/v0.1/servers` or O-Hub `meta.json`), or local folder. Registry sources work on desktop and mobile. Git/local marketplaces let you search plugins, preview bundled skills, install compatible HTTPS MCP endpoints along with their `skills/` folder, and install skills-only plugins. Use **Find connectors** on an external Git plugin to read its MCP settings and skills. |
| Local archives | **Add → Connect archive** accepts desktop MCP Bundles (`.mcpb`, `.dxt`, ZIP) and plugin ZIPs (including skills-only plugins). New MCP connectors start disabled for review; skills-only plugin entries start enabled. |
| Agent Skills | Operon discovers `skills/*/SKILL.md` from MCP Bundles, portable plugin ZIPs (extracting only `skills/`), npm packages (`node_modules/<pkg>/skills/`), Git/local marketplace plugins, and HTTPS origins implementing `/.well-known/agent-skills/index.json` (v0.2.0) or `/.well-known/skills/index.json` (with SHA-256 verification). Skills are gated by both the connector and per-skill toggles, injected as a compact `=== AVAILABLE SKILLS ===` index on each Work turn (and subagents), and readable directly via read-only `fs_tools`. |
| Connection testing | **Test Connection** runs MCP discovery against the saved connector, including disabled connectors. A successful test registers discovered tools in **Settings → Permissions**. |
| Tool permissions | Newly registered connectors use **Ask** by default. Each discovered tool supports **Allow**, **Ask**, or **Deny**. Testing or discovering the server again preserves existing rules. |
| Browser sign-in | **Sign in** opens the system browser for supported HTTPS OAuth servers. Operon stores credentials in the host’s OS keyring and refreshes them when the provider supports it. The Settings UI tests the connector again after sign-in. Browser sign-in passed manual testing with a real account. |
| Work sessions | Users can select an enabled connector from the `/` menu. The model can also call `list_mcp` and then `load_mcp_tools` to load just the server it needs. The session remembers loaded servers for follow-up prompts. |
| Inbound Work sessions | The Desktop daemon listens to enabled connectors that implement the messaging contract below. Allowed senders can start or resume a conversation, and the final Work response goes back to that same conversation. Inbound messaging passed manual testing with a real account. |

Browser sign-in distinguishes connection failures from a server reply that lacks an OAuth challenge. Browse and Installed mark retired Smithery proxy URLs. To repair a saved connector, replace its URL with the publisher’s current MCP endpoint and save it before testing. [Smithery shutdown notice](https://www.smithery.ai/future)

Select a connector in **Browse** to review its description, source, available connection options, and publisher links before adding it. **Installed** shows the connector overview above its editable setup. Publisher details are shown when supplied by the registry, marketplace, or archive.

## Browse a Marketplace

1. Open **Settings → Connectors → Add → Add a marketplace** and enter a source such as `openai/plugins`, an HTTPS or SSH Git URL, or an absolute local folder.
2. Optionally supply a Git branch, tag, or commit. Sparse paths limit which plugin directories Operon inspects for connector setup. A local folder without a Git ref uses its current files.
3. Save the source and select it in **Browse**. Operon reads `.agents/plugins/marketplace.json` or the compatible `.claude-plugin/marketplace.json`. It resolves repository-local plugin entries and reads portable `mcp.json` or compatible `.mcp.json` files. [Marketplace format](https://developers.openai.com/plugins/build/plugins#marketplace-metadata)
4. Select **Add** on a compatible listing. Operon fills in the endpoint and required header names and saves the new connector as **Disabled**. Review its settings, sign in or enter credentials as needed, test it, and enable it for Work.

Saved marketplace locations live under `marketplaces` in `~/.operon/config/mcp.json`. The catalog itself lives in the selected repo or folder. Git-backed browsing uses Git on the desktop host and reads a temporary shallow tree without checking it out. An external HTTPS Git plugin is fetched only when you select **Find connectors**. Connector setup copies header names and leaves their values for you to fill in.

**O-Hub ecosystem layout:** Operon itself stays focused on the core engine, bridge, UI, and host shells. First-party and community MCP connectors live in their own separate repositories (each with its own releases, `.mcpb`/`.zip` bundles, and `skills/` so other agents can use them directly). A single separate **`O-Hub`** repository serves as the lightweight marketplace catalog (`.agents/plugins/marketplace.json`) linking those connector repositories.

## Install a Package or Archive

1. In the official MCP Registry, select **Install** on a compatible npm package. Review the package name and version. Operon needs Node.js and npm on the desktop host and downloads that exact version with npm lifecycle scripts disabled. Packages that require custom runtime flags or unresolved command arguments need manual setup. [Registry package types](https://github.com/modelcontextprotocol/registry/blob/main/docs/modelcontextprotocol-io/package-types.mdx)
2. For a local file, select **Add → Connect archive**. An MCP Bundle (`.mcpb`, legacy `.dxt`, or ZIP) needs a root `manifest.json` with a supported launch configuration. Node and Python bundles use the host runtime. Bundled executables must target the host platform. Bundles that require unresolved custom inputs need manual setup. [MCP Bundle manifest](https://github.com/modelcontextprotocol/mcpb/blob/main/MANIFEST.md)
3. A plugin ZIP can instead contain a root `plugin.json`, `.codex-plugin/plugin.json`, or `.claude-plugin/plugin.json` with MCP settings and/or a `skills/` folder. Operon imports compatible HTTPS endpoints with blank header values and safely extracts only `skills/` entries. Skills-only plugin ZIPs register with `transport: "skills"`. [Plugin format](https://developers.openai.com/plugins/build/plugins)
4. For HTTPS MCP servers added from the **Official MCP Registry** or configured manually, Operon checks `/.well-known/agent-skills/index.json` (v0.2.0) and `/.well-known/skills/index.json` on the connector's origin (automatically after adding from **Browse**, or via **Check Skills** in Connector Settings). Matching `skill-md` artifacts are verified against their SHA-256 digest when provided and saved under `~/.operon/mcp/installed/<uuid>/skills/<id>/SKILL.md`.
5. Review the installed connector, fill in any credentials or settings, and use **Test Connection** when you are ready to run it. Enable it to make its tools and skills available in Work.

Archives may be up to 32 MiB. Local npm packages and extracted bundles live under `~/.operon/mcp/installed/`. Removing a connector removes its settings and permissions. Its installed files stay in that directory.

## Runtime and Storage

- [MCP transport and client](../crates/operon-rs/src/mcp/) handle stdio, Streamable HTTP, tool discovery, and OAuth. Browser sign-in supports native dynamic client registration and a deployment-configured client metadata document through `OPERON_MCP_OAUTH_CLIENT_METADATA_URL`.
- [Connector Settings](ui/SETTINGS.md#45-connectors-main-contentconnectorsconnectorsts) saves server definitions and marketplace sources. Discovered permission entries live in `~/.operon/config/permissions.json`.
- Work saves the IDs of loaded MCP servers with the session. On the next prompt, Operon reuses available connections or reconnects to enabled servers as needed, including after a daemon restart. The tool list and permission checks use the current settings. [Tool discovery and loading](TOOLS-AND-RESEARCH.md#39-on-demand-mcp-session-tools-session_toolsmcp) · [Work input](ui/INPUT-PANEL.md#34-mcp-slash-commands)

## Inbound Messaging Connectors

Inbound events require a connector bridge that implements Operon's messaging contract. The Desktop daemon owns the listener and starts it when the server and its **Inbound Allowlist** are enabled and the allowlist has an entry. The bridge supplies authenticated sender and conversation identifiers from its messaging service. Keep the bridge's identity checks in place when connecting Telegram, WhatsApp, or another service.

1. The Desktop listener advertises the `io.operon/inbound` client extension. Bridges can use that capability to send events only to the listener and keep their polling separate from Test Connection and Work tool calls. The bridge advertises a tool named `operon_reply` and emits a JSON-RPC notification named `notifications/operon/message`. Its parameters are `sender_id`, `conversation_id`, `message_id`, and `text`, all strings.
2. Operon compares the sender ID with the saved allowlist after trimming surrounding whitespace. Unlisted senders never create a session. An allowed conversation gets a `chn_<ULID>` Work session stored under `~/.operon/sessions/connectors/<connector-id>/<session-id>/`, with `connector_id` set to that server, `connector_peer_id` set to the originating sender, and `host: null`.
3. The bundle's `inbound.json` stores the original conversation ID and up to 256 recent message IDs. Later messages reuse the same session, including after a daemon restart. This routing file lives next to the normal transcript and is part of session sync. [Session storage](STORAGE-WORKSPACE-AND-MEMORY.md)
4. Work uses the owner's normal tool permissions with automatic approval off. When the turn completes, the daemon calls `operon_reply` with `conversation_id`, `message_id`, and the final assistant `text`. The bridge uses that exact conversation ID for delivery. The reply tool is reserved for the daemon and stays out of the model's tools.

```json
{
  "jsonrpc": "2.0",
  "method": "notifications/operon/message",
  "params": {
    "sender_id": "123456@lid",
    "conversation_id": "123456@lid",
    "message_id": "provider-message-001",
    "text": "Give me a quick update."
  }
}
```

Use stdio or a Streamable HTTP server that can push unsolicited notifications on an open stream. Standard outbound-only MCP servers need a messaging bridge that implements this contract. Replies are best-effort, and an accepted message ID is recorded before the turn to avoid repeating tool side effects on replay.

## Future Enhancements

- **Installation.** Support more package ecosystems, npm plugins from marketplaces, setup forms for bundles that require user input, and automatic cleanup of installed files when removing a connector.
- **Plugin and OAuth compatibility.** Support plugin hooks, app integrations, remote `archive` well-known skills, and providers that require their own registered OAuth client settings.
- **Inbound delivery.** Persist reply retries across restarts and support replaying historical messages.
