import {
  createContext,
  useCallback,
  useContext,
  useMemo,
  type ReactNode,
} from "react";
import type { ProjectMember, Snapshot } from "../../types.js";
import { memberLabel, useGovernanceCatalog } from "./project-permissions.js";

const MemberNames = createContext<{
  members: ProjectMember[];
  user?: Snapshot["user"];
  profile?: Snapshot["accountProfile"];
}>({ members: [] });
const noMembers: ProjectMember[] = [];

export function MemberNamesProvider({
  state,
  projectId,
  children,
}: {
  state: Snapshot;
  projectId: string;
  children: ReactNode;
}) {
  const cached = state.governance?.find(
    (entry) => entry.projectId === projectId,
  )?.catalog.members;
  // Names are optional while offline or connected to an older server.
  const { data } = useGovernanceCatalog(
    projectId,
    undefined,
    Boolean(state.user && projectId) && cached === undefined,
  );
  const members = cached ?? data?.members ?? noMembers;
  const value = useMemo(
    () => ({ members, user: state.user, profile: state.accountProfile }),
    [members, state.user, state.accountProfile],
  );
  return <MemberNames.Provider value={value}>{children}</MemberNames.Provider>;
}

export function useMemberLabel(user: string | null) {
  const { members } = useContext(MemberNames);
  return useCallback(
    (id: string | null | undefined) =>
      id ? memberLabel(id, user, members) : "Unknown",
    [user, members],
  );
}

export function useMemberPhoto(id: string) {
  const { members, user, profile } = useContext(MemberNames);
  const member = members.find((member) => member.id === id);
  return (
    (id === user
      ? (profile?.avatarData ?? profile?.avatarPreview ?? profile?.avatarUrl)
      : null) ??
    member?.avatarData ??
    member?.avatarUrl
  );
}
