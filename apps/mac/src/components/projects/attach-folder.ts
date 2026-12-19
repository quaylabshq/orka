import type { RepositoryController } from "./use-repositories.js";

export interface FolderResult {
  state: "connected" | "already-connected" | "unavailable" | "choose" | "error";
  reason?: "github-sign-in" | "github-access" | "retry";
  message?: string;
  sources?: { id: string; name: string }[];
  canCreate?: boolean;
  syncAfter?: number;
}

export async function attachFolder(
  call: RepositoryController["call"],
  projectId: string,
  path: string,
  options: { rememberGitHub?: boolean; separateOnUnavailable?: boolean } = {},
): Promise<FolderResult> {
  try {
    return await call<FolderResult>("attach-folder", {
      projectId,
      path,
      ...options,
    });
  } catch (error) {
    return {
      state: "error",
      message: error instanceof Error ? error.message : String(error),
    };
  }
}

function localPaths(paths: unknown) {
  if (!Array.isArray(paths)) return [];
  return paths
    .filter(
      (path): path is string =>
        typeof path === "string" && /^(?:\/|[a-z]:[\\/]|\\\\)/i.test(path),
    )
    .slice(0, 100);
}

export function pendingFolders(key: string): string[] {
  try {
    return localPaths(JSON.parse(localStorage.getItem(key) ?? "[]"));
  } catch {
    return [];
  }
}

export function savePendingFolders(key: string, paths: string[]) {
  try {
    const local = localPaths(paths);
    if (local.length) localStorage.setItem(key, JSON.stringify(local));
    else localStorage.removeItem(key);
    return true;
  } catch {
    return false;
  }
}
