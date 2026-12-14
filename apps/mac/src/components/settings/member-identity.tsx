import type { ProjectMember } from "../../types.js";

function memberEmail(
  member: ProjectMember,
  user: string | null,
  userEmail?: string,
) {
  return member.email === undefined && member.id === user
    ? userEmail?.trim()
    : member.email?.trim();
}

export function memberName(
  member: ProjectMember,
  user: string | null,
  userEmail?: string,
) {
  return (
    member.displayName?.trim() ||
    member.name?.trim() ||
    memberEmail(member, user, userEmail) ||
    `Member ${member.id.slice(0, 8)}`
  );
}

export function MemberIdentity({
  member,
  user,
  userEmail,
}: {
  member: ProjectMember;
  user: string | null;
  userEmail?: string;
}) {
  const email = memberEmail(member, user, userEmail);
  const name = memberName(member, user, userEmail);
  const photo = member.avatarData ?? member.avatarUrl;
  return (
    <>
      <span className="settings-member-avatar">
        {photo ? (
          <img src={photo} alt="" width={40} height={40} loading="lazy" />
        ) : (
          name.slice(0, 1).toUpperCase()
        )}
      </span>
      <div className="settings-member-identity">
        <div className="settings-identity-name">
          <strong title={name}>{name}</strong>
          {member.id === user && (
            <span className="settings-device-label">You</span>
          )}
        </div>
        {email && <p title={email}>{email}</p>}
      </div>
    </>
  );
}
