/**
 * JSON-RPC 2.0 adapter for Models & Provider Discovery Settings (`models/ipc.ts`).
 */

import { getRpc } from "../../../shared/rpc.js";
import type {
  ProfileConfig,
  ProviderListResult,
  ProviderModelMetadataResult,
} from "../../../shared/types.js";
import { saveProfileConfigIpc } from "../../ipc.js";
import type { ProviderDiscoverResult } from "./types.js";

export function listProvidersIpc(): Promise<ProviderListResult> {
  return getRpc().call<ProviderListResult>("provider.list", {});
}

export function discoverProviderModelsIpc(
  providerId: string,
  baseUrl: string,
  apiKey: string,
): Promise<ProviderDiscoverResult> {
  return getRpc().call<ProviderDiscoverResult>("provider.discover", {
    provider_id: providerId,
    base_url: baseUrl,
    api_key: apiKey,
  });
}

export function fetchModelMetadataIpc(
  providerId: string,
  modelId: string,
  baseUrl?: string,
  apiKey?: string,
): Promise<ProviderModelMetadataResult> {
  return getRpc().call<ProviderModelMetadataResult>("provider.model_metadata", {
    provider_id: providerId,
    model_id: modelId,
    ...(baseUrl !== undefined ? { base_url: baseUrl } : {}),
    ...(apiKey !== undefined ? { api_key: apiKey } : {}),
  });
}

export function persistModelsProfileIpc(
  profile: ProfileConfig,
): Promise<{ ok: boolean; profile_redacted: ProfileConfig }> {
  return saveProfileConfigIpc(profile);
}
