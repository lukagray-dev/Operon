import { getRpc } from "../../../shared/rpc.js";

/** State queried from the active native page, including same-document navigation. */
export interface BrowserPage {
  url: string;
  title: string;
  back: boolean;
  forward: boolean;
  loading: boolean;
  error?: string;
}

export interface BrowserDownload {
  id: number;
  name: string;
  status: "downloading" | "completed" | "interrupted" | "cancelled";
}

export function browserCall<T>(method: string, params: Record<string, unknown> = {}): Promise<T> {
  return getRpc().call<T>(`browser.${method}`, params);
}
