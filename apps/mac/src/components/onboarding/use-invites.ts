import { useCallback, useEffect, useRef, useState } from "react";
import type { InviteProject, InviteResult, Invited } from "./invite-step.js";
import { onboardingCommand } from "./use-onboarding.js";

type Scope = { user: string | null; service?: string };
interface InviteStatus {
  email: boolean;
  invited: Invited[];
}

export function useInvites(scope: Scope, projects: InviteProject[]) {
  const { user, service } = scope;
  const ids = projects.map(({ id }) => id).join("\n");
  const active = useRef(true);
  const choice = useRef<string | null>(null);
  const [emailAvailable, setEmailAvailable] = useState(true);
  const [invited, setInvited] = useState<Invited[]>([]);
  const [link, setLink] = useState<string | null>(null);
  const targets = useCallback(
    (projectId: string | null) =>
      projectId ? [projectId] : ids ? ids.split("\n") : [],
    [ids],
  );
  const makeLink = useCallback(
    async (projectId: string | null) => {
      const made = await onboardingCommand<{ url: string }>(
        "invite-link",
        { projectIds: targets(projectId) },
        { user, service },
      );
      if (active.current && choice.current === projectId) setLink(made.url);
      return made.url;
    },
    [targets, user, service],
  );
  useEffect(() => {
    active.current = true;
    void onboardingCommand<InviteStatus>(
      "invites",
      { projectIds: targets(null) },
      { user, service },
    ).then(
      (status) => {
        if (!active.current) return;
        setEmailAvailable(status.email);
        setInvited(status.invited);
        if (!status.email) void makeLink(choice.current).catch(() => {});
      },
      () => {},
    );
    return () => {
      active.current = false;
    };
  }, [targets, makeLink, user, service]);
  return {
    emailAvailable,
    invited,
    link,
    choose(projectId: string | null) {
      choice.current = projectId;
      setLink(null);
      if (!emailAvailable) void makeLink(projectId).catch(() => {});
    },
    async send(
      emails: string[],
      projectId: string | null,
    ): Promise<InviteResult> {
      const result = await onboardingCommand<InviteResult>(
        "invite-send",
        { emails, projectIds: targets(projectId) },
        { user, service },
      );
      const projectIds = targets(projectId);
      if (active.current && result.sent.length)
        setInvited((before) => {
          const known = (email: string) =>
            before.find(
              (other) => other.email.toLowerCase() === email.toLowerCase(),
            );
          return [
            ...result.sent.map((email) => ({
              email,
              projectIds: [
                ...new Set([
                  ...(known(email)?.projectIds ?? []),
                  ...projectIds,
                ]),
              ],
            })),
            ...before.filter(
              (other) => !result.sent.some((email) => known(email) === other),
            ),
          ];
        });
      return result;
    },
    makeLink,
  };
}
