// Only this command runs in the temporary sender. The recipient keeps its own
// account, permission mode and inbound policy.
export function register(on) {
  on("session.start", async ($, event, next) => {
    await $.command.register({
      name: "live-deliver",
      description: "Deliver a local Live message",
    });
    return next(event);
  });
  on("command.run", { command: "live-deliver" }, async ($) => {
    const { id, text, commandId } = JSON.parse(await $.fs.read("input.json"));
    const accepted =
      text === null ||
      (await $.session.send({ to: { sessionId: id }, text })).isDelivered;
    return {
      text: JSON.stringify({ commandId, accepted }),
      isTextDisplayOnly: true,
    };
  });
}
