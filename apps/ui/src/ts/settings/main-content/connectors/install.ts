/** Review the selected local source before sending an install request to the desktop daemon. */

import { showConfirmDialog } from "../../../shared/dialog.js";
import {
  importMcpArchiveIpc,
  installMcpNpmIpc,
  type InstalledMcpConnector,
  type McpCatalogPackage,
  type McpCatalogServer,
} from "./ipc.js";

const MAX_ARCHIVE = 32 * 1024 * 1024;

export async function installCatalogPackage(
  listing: McpCatalogServer,
  pkg: McpCatalogPackage,
  registryUrl?: string,
): Promise<InstalledMcpConnector | undefined> {
  const confirmed = await showConfirmDialog({
    title: "Install MCP package",
    message: `Install ${pkg.identifier}@${pkg.version} from the public npm registry? Review its settings in Operon before running it on this computer.`,
    confirmText: "Install package",
  });
  return confirmed ? installMcpNpmIpc(listing.name, pkg, registryUrl) : undefined;
}

export async function importConnectorArchive(
  file: File,
): Promise<InstalledMcpConnector | undefined> {
  if (!file.size || file.size > MAX_ARCHIVE) {
    throw new Error("Choose an MCP archive of 32 MiB or less.");
  }
  const confirmed = await showConfirmDialog({
    title: "Connect archive",
    message: `Import ${file.name}? Review the connector settings in Operon before testing or enabling it.`,
    confirmText: "Import archive",
  });
  if (!confirmed) return;
  const data = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const data = typeof reader.result === "string" ? reader.result.split(",", 2)[1] : "";
      if (data) resolve(data);
      else reject(new Error("Couldn’t read the selected archive."));
    };
    reader.onerror = () => reject(new Error("Couldn’t read the selected archive."));
    reader.readAsDataURL(file);
  });
  return importMcpArchiveIpc(data);
}
