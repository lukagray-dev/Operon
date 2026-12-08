/**
 * JSON-RPC 2.0 adapter for Channels Settings (`channels/ipc.ts`).
 */

import { getRpc } from "../../../shared/rpc.js";
import type { ChannelId, ChannelsConfig } from "../../../shared/types.js";
import { saveChannelsConfigIpc } from "../../ipc.js";

export function persistChannelsConfigIpc(
  channels: ChannelsConfig,
): Promise<{ ok: boolean; channels: ChannelsConfig }> {
  return saveChannelsConfigIpc(channels);
}

export function testChannelConnectionIpc(
  channel: ChannelId,
): Promise<{ ok: boolean; message: string }> {
  return getRpc().call<{ ok: boolean; message: string }>("channels.test", { channel });
}

export function requestWhatsAppPairingIpc(
  mode: "qr" | "code",
): Promise<{ mode: "qr" | "code"; pairing_code?: string; qr_svg_data_uri?: string }> {
  return getRpc().call("channels.whatsapp_pair", { mode });
}
