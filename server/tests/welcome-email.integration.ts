import test from "node:test";
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { createServer, type Server } from "node:http";
import { tmpdir } from "node:os";
import { Pool } from "pg";
import { Store } from "./bridge/store.js";
import { Blobs } from "./fixtures/blobs.js";
import { accountAuthenticator } from "./bridge/migrations.js";

async function listen(server: Server) {
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const address = server.address();
  assert.ok(address && typeof address !== "string");
  return `http://127.0.0.1:${address.port}`;
}
async function close(server: Server) {
  server.closeAllConnections();
  await new Promise<void>((resolve) => server.close(() => resolve()));
}

await test("the welcome email goes out on the first sign-in only", async () => {
  const pool = new Pool({ connectionString: process.env.DATABASE_URL });
  const store = new Store(pool, new Blobs(tmpdir()));
  const [named, unnamed, existing, unknownAge] = Array.from({ length: 4 }, () =>
    randomUUID(),
  );
  const createdAt = new Date().toISOString();
  const accounts = new Map<string, object>([
    [
      named,
      {
        id: named,
        email: "ada@example.test",
        created_at: createdAt,
        user_metadata: { full_name: "Ada Lovelace" },
      },
    ],
    [
      unnamed,
      {
        id: unnamed,
        email: "anon@example.test",
        created_at: createdAt,
        user_metadata: { user_name: "anon-login" },
      },
    ],
    [
      existing,
      {
        id: existing,
        email: "old@example.test",
        created_at: "2000-01-01T00:00:00Z",
        user_metadata: { full_name: "Old Timer" },
      },
    ],
    [unknownAge, { id: unknownAge, email: "unknown-age@example.test" }],
  ]);
  const auth = createServer((req, res) => {
    const account = accounts.get(
      req.headers.authorization?.replace(/^Bearer /, "") ?? "",
    );
    res.writeHead(account ? 200 : 401, { "Content-Type": "application/json" });
    res.end(JSON.stringify(account ?? { error: "Session expired" }));
  });
  const sent: { key: string; body: Record<string, string> }[] = [];
  let failNext = false;
  const resend = createServer((req, res) => {
    let raw = "";
    req.on("data", (chunk) => (raw += chunk));
    req.on("end", () => {
      assert.equal(req.url, "/emails");
      assert.equal(req.headers.authorization, "Bearer re_fixture");
      sent.push({
        key: String(req.headers["idempotency-key"]),
        body: JSON.parse(raw),
      });
      res.writeHead(failNext ? 500 : 200, {
        "Content-Type": "application/json",
      });
      res.end(failNext ? '{"message":"fixture outage"}' : '{"id":"fixture"}');
    });
  });
  const authUrl = await listen(auth);
  const welcome = { apiKey: "re_fixture", apiUrl: await listen(resend) };
  const signIn = accountAuthenticator(store, authUrl, welcome);
  try {
    assert.deepEqual(await Promise.all([signIn(named), signIn(named)]), [
      named,
      named,
    ]);
    assert.equal(sent.length, 1);
    const [first] = sent;
    assert.equal(first.key, `orka-welcome-${named}`);
    assert.equal(first.body.to, "ada@example.test");
    // The test server sends from the placeholders in internal/server/testbridge.go.
    assert.equal(first.body.from, "Thencee <welcome@example.com>");
    assert.equal(first.body.reply_to, "welcome@example.com");
    assert.equal(first.body.subject, "Welcome to Thencee");
    assert.equal(
      first.body.text,
      "Hey Ada,\n\n" +
        "Sender here. I’m building Thencee with Cofounder. Thanks for giving it a try.\n\n" +
        "I’d love to hear what brought you here. What does your team keep having to explain to its AI tools?\n\n" +
        "If you’d like help setting up your first shared project, I’m happy to walk through it with you.\n\n" +
        "Book a 30-minute setup call: https://example.com/call\n\n" +
        "You can also reply to this email. It comes straight to me.\n\n" +
        "Cheers,\nSender\n",
    );
    assert.match(first.body.html, /<p [^>]+>Hey Ada,<\/p>/);
    assert.match(
      first.body.html,
      /<a href="https:\/\/example\.com\/call"[^>]+>Book a 30-minute setup call<\/a>/,
    );
    assert.doesNotMatch(first.body.html, /<img|<button|<script/);

    assert.equal(await signIn(named), named);
    assert.equal(sent.length, 1, "a second sign-in must not resend");

    // A login handle is not a name, and a Resend outage never blocks sign-in.
    failNext = true;
    assert.equal(await signIn(unnamed), unnamed);
    assert.equal(sent.length, 2);
    assert.match(sent[1].body.text, /^Hey,\n\nSender here/);
    assert.equal(await signIn(unnamed), unnamed);
    assert.equal(sent.length, 2, "a failed welcome is not retried");

    assert.equal(await signIn(existing), existing);
    assert.equal(
      sent.length,
      2,
      "pre-rollout GoTrue account with no Orka profile",
    );
    assert.equal(await signIn(unknownAge), unknownAge);
    assert.equal(
      sent.length,
      2,
      "unknown account age must not trigger a welcome",
    );
  } finally {
    await pool.query(
      "delete from orka.env_profiles where user_id=any($1::uuid[])",
      [[named, unnamed, existing, unknownAge]],
    );
    await pool.end();
    await close(auth);
    await close(resend);
  }
});
