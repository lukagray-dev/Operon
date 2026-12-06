//! Strict JSON-RPC 2.0 wire types and error code definitions.
//!
//! What this file does:
//! - Defines `RpcRequest`, `RpcResponse` (always emitting `"jsonrpc": "2.0"`),
//!   `RpcNotification` (no `id` -> server-pushed events), `ReverseRpcRequest`
//!   (server-to-client calls like `browser.call`), and `RpcError`.
//! - Defines standard JSON-RPC error codes (`-32700` Parse error, `-32600` Invalid
//!   Request, `-32601` Method not found, `-32602` Invalid params, `-32603` Internal
//!   error) plus Operon domain codes (`-32001`..`-32004`).
//!
//! How it connects:
//! - Used by `transport`, `handlers`, `host`, `remote`, and `bin/operon`.
//! - Mirrors TypeScript contracts in `apps/ui/src/ts/shared/types.ts`.
