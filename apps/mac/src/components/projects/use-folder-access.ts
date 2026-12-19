import { useEffect, useEffectEvent, useState, useRef } from "react";
import type { RepositoryController } from "./use-repositories.js";

export function useFolderAccess(
  controller: RepositoryController,
  onReturn: () => void,
) {
  const [waiting, setWaiting] = useState(false);
  const {
    authorization,
    authorizationConnectedVersion,
    call,
    status,
    openGitHub,
  } = controller;
  const lastAuthorization = useRef(authorizationConnectedVersion);
  const resume = useEffectEvent(() => {
    if (authorization) return;
    setWaiting(false);
    onReturn();
  });
  useEffect(() => {
    if (!waiting) return;
    const onFocus = () => resume();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [waiting]);
  useEffect(() => {
    if (authorizationConnectedVersion > lastAuthorization.current) resume();
    lastAuthorization.current = authorizationConnectedVersion;
  }, [authorizationConnectedVersion]);

  async function manageAccess() {
    const current =
      status ?? (await call<{ installationUrl: string }>("status"));
    setWaiting(true);
    try {
      await openGitHub(current.installationUrl);
    } catch (error) {
      setWaiting(false);
      throw error;
    }
  }

  return { waiting, manageAccess };
}
