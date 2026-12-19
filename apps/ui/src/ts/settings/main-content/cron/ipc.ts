/** The screen and model tools read and mutate the same device-local tasks. */
import { getRpc } from "../../../shared/rpc.js";
import type { ProviderListResult } from "../../../shared/types.js";

export interface JobInput {
  name: string;
  prompt: string;
  schedule: string;
  timezone: string | null;
  workspace_dir: string | null;
  enabled: boolean;
  delivery: { connector_id: string; target_id: string } | null;
  model_selection: { provider: string; model: string } | null;
}

export interface Job extends JobInput {
  id: string;
  next_run_at: string | null;
  last_status: string | null;
  last_session_id: string | null;
}

export async function listConnectors(): Promise<string[]> {
  const settings = await getRpc().call<{ mcp: { servers: Record<string, { enabled: boolean }> } }>(
    "settings.get",
    {},
  );
  return Object.entries(settings.mcp.servers)
    .filter(([, server]) => server.enabled)
    .map(([id]) => id);
}

export const listModels = () => getRpc().call<ProviderListResult>("provider.list", {});
export const previewJob = (schedule: string, timezone: string) =>
  getRpc().call<{ next_run_at: string }>("cron.preview", { schedule, timezone });

export const listJobs = () => getRpc().call<{ jobs: Job[] }>("cron.list", {});
export const saveJob = (id: string | null, job: JobInput) =>
  id ? getRpc().call("cron.edit", { ...job, id }) : getRpc().call("cron.create", { ...job });
export const deleteJob = (id: string) => getRpc().call("cron.delete", { id });
