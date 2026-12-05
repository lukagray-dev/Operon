//! Stateful per-stream `StreamAssembler` converting SSE events into completed `ContentBlock`s.
//!
//! What this file does:
//! - Buffers partial JSON tool-call argument chunks by call index.
//! - Accumulates thinking text and flushes `reasoning_signature` cleanly when transitioning blocks.
//!
//! How it connects:
//! - Fed by `session::runner::http` SSE chunks and emits `TextDelta` / `ThinkingDelta` / tool calls.
