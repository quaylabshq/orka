import { policyClassSchema, type ReviewRequest } from "@portable/protocol";

export const isMemoryConflict = (request: ReviewRequest) =>
  "decisionKind" in request && request.decisionKind === "memory_conflict";

export const visibleRequest = (
  request: Pick<ReviewRequest, "requestedClass">,
) =>
  request.requestedClass == null ||
  policyClassSchema.safeParse(request.requestedClass).success;

export const actionableRequest = (
  request: Pick<ReviewRequest, "requestedClass" | "status" | "canReview">,
) =>
  visibleRequest(request) && request.status === "pending" && request.canReview;
