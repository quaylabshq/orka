// @vitest-environment jsdom
import React from "react";
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import type { SessionConflict } from "@portable/protocol";
import { ConflictPanel } from "./conflict-panel.js";

afterEach(cleanup);

const actions = [
  "Keep local",
  "Override",
  "Keep deleted",
  "Restore session",
  "Create copy",
];

function renderPanel(
  kind: "session" | "memory",
  props: {
    consumer?: boolean;
    recovery?: boolean;
    multipleCandidates?: boolean;
  },
) {
  const conflict = {
    id: "conflict-1",
    resourceId: "resource-1",
    author: "member",
    deviceId: "other-mac",
    revision: 2,
    candidate: { kind, deleted: false },
  } as unknown as SessionConflict;
  render(
    <ConflictPanel
      conflict={conflict}
      deviceId="this-mac"
      user="member"
      owner="member"
      busy={false}
      preview=""
      onPreview={() => {}}
      onResolve={() => {}}
      {...props}
    />,
  );
}

describe("conflict panel", () => {
  for (const [kind, props, summary] of [
    ["session", {}, "Open sessions stay untouched."],
    ["memory", {}, "Review the shared and incoming versions."],
    ["session", { recovery: true }, "Review the incoming copy."],
    [
      "session",
      { recovery: true, multipleCandidates: true },
      "Keeping it deleted or restoring this version closes every incoming version for this session.",
    ],
  ] as const)
    it(`offers a consumer only the versions to read (${kind} ${JSON.stringify(props)})`, () => {
      renderPanel(kind, { ...props, consumer: true });
      expect(screen.getByText(summary, { exact: true })).toBeTruthy();
      expect(
        screen.getByRole("button", { name: "View incoming version" }),
      ).toBeTruthy();
      for (const name of actions)
        expect(screen.queryByRole("button", { name })).toBeNull();
    });

  it("offers everyone else the choices and the copy", () => {
    renderPanel("session", { recovery: true, multipleCandidates: true });
    expect(
      screen.getByText(
        "Keeping it deleted or restoring this version closes every incoming version for this session. Create a copy to preserve one separately.",
        { exact: true },
      ),
    ).toBeTruthy();
    for (const name of ["Keep deleted", "Restore session", "Create copy"])
      expect(screen.getByRole("button", { name })).toBeTruthy();
  });
});
