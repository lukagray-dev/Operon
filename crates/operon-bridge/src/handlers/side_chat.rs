//! Route Side Question requests without entering the session runner or event stream.

use operon_rs::session::side_chat::{self, SideQuestion};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::BridgeState;
use crate::protocol::{ERR_INTERNAL, ERR_INVALID_PARAMS, ERR_METHOD_NOT_FOUND, RpcError};

#[derive(Deserialize)]
struct ThreadTarget {
    thread_id: String,
}

#[derive(Deserialize)]
struct TurnTarget {
    thread_id: String,
    turn_id: String,
}

fn parse<T: serde::de::DeserializeOwned>(params: Value) -> Result<T, RpcError> {
    serde_json::from_value(params).map_err(|e| RpcError::new(ERR_INVALID_PARAMS, e.to_string()))
}

pub async fn handle(state: &BridgeState, method: &str, params: Value) -> Result<Value, RpcError> {
    match method {
        "side_chat.send" => {
            let request: SideQuestion = parse(params)?;
            let thread_id = request.thread_id.clone();
            let turn_id = request.turn_id.clone();
            let primary = state.broadcast_sink.primary();
            let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
            let send = state.side_chats.send(
                &state.session_store,
                &state.provider_http,
                request,
                move |kind, delta| {
                    let _ = tx.send((kind, delta.to_owned()));
                },
            );
            // Side Chat deltas go to the requesting local transport and keep
            // their own IDs. Drain them in order before releasing the final RPC.
            let forward = async {
                while let Some((kind, delta)) = events.recv().await {
                    if let Some(sink) = &primary {
                        let frame = json!({"jsonrpc": "2.0", "method": "side_chat.delta",
                            "params": {"thread_id": thread_id, "turn_id": turn_id, "kind": kind, "delta": delta}});
                        let _ = crate::transport::send_json(sink.as_ref(), &frame).await;
                    }
                }
            };
            let (answer, ()) = tokio::join!(send, forward);
            let answer = answer.map_err(|e| RpcError::from_operon(&e))?;
            serde_json::to_value(answer).map_err(|e| RpcError::new(ERR_INTERNAL, e.to_string()))
        }
        "side_chat.cancel" => {
            let target: TurnTarget = parse(params)?;
            Ok(json!({"ok": state.side_chats.cancel(&target.thread_id, &target.turn_id).await}))
        }
        "side_chat.list" => {
            let chats = side_chat::list(&state.session_store)
                .await
                .map_err(|e| RpcError::from_operon(&e))?;
            Ok(json!({"chats": chats}))
        }
        "side_chat.get" => {
            let target: ThreadTarget = parse(params)?;
            let chat = side_chat::get(&state.session_store, &target.thread_id)
                .await
                .map_err(|e| RpcError::from_operon(&e))?;
            Ok(json!({"chat": chat}))
        }
        "side_chat.delete" => {
            let target: ThreadTarget = parse(params)?;
            let deleted = state
                .side_chats
                .delete(&state.session_store, &target.thread_id)
                .await
                .map_err(|e| RpcError::from_operon(&e))?;
            Ok(json!({"ok": deleted}))
        }
        _ => Err(RpcError::new(
            ERR_METHOD_NOT_FOUND,
            "Unknown Side Question method",
        )),
    }
}
