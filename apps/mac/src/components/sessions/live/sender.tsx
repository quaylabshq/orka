import { useState } from "react";
import { useMemberPhoto } from "../../access/member-names.js";

export function memberInitials(name: string) {
  return name
    .trim()
    .split(/\s+/, 2)
    .map((word) => Array.from(word)[0])
    .join("")
    .toLocaleUpperCase("en");
}

export function Sender({ name, memberId }: { name: string; memberId: string }) {
  const [visible, show] = useState(false);
  const photo = useMemberPhoto(memberId);
  const initials = memberInitials(name);
  const label = name + (initials.length > 1 ? " · " + initials : "");
  return (
    <span className="live-sender">
      <button
        type="button"
        aria-label={"Sent by " + label}
        onMouseEnter={() => show(true)}
        onMouseLeave={(event) => {
          if (event.currentTarget !== document.activeElement) show(false);
        }}
        onFocus={() => show(true)}
        onBlur={() => show(false)}
        onClick={(event) => {
          event.currentTarget.focus({ preventScroll: true });
          show(true);
        }}
        onKeyDown={(event) => {
          if (event.key === "Escape") show(false);
        }}
      >
        <span aria-hidden="true">{initials || "?"}</span>
        {photo?.startsWith("data:image/png;base64,") && (
          <img
            key={photo}
            src={photo}
            alt=""
            width={24}
            height={24}
            loading="lazy"
            onError={(event) => {
              event.currentTarget.hidden = true;
            }}
          />
        )}
      </button>
      {visible && (
        <span role="tooltip">
          <bdi>{name}</bdi>
        </span>
      )}
    </span>
  );
}
