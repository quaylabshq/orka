// A loopback inference fixture. Hold each stream open until the test releases it.
import { createServer } from "node:http";
import { randomUUID } from "node:crypto";
import { gunzipSync, zstdDecompressSync } from "node:zlib";
import { once } from "node:events";
import { setTimeout as delay } from "node:timers/promises";

export async function waitFor(read, label, timeout = 12000) {
  const end = performance.now() + timeout;
  do {
    const result = await read();
    if (result) return result;
    await delay(20);
  } while (performance.now() < end);
  throw new Error("Timed out waiting for " + label);
}

function toolInput(file, edit) {
  const input = { file_path: file };
  if (edit) {
    input.old_string = "fixture-body";
    input.new_string = "reviewed change";
  }
  return JSON.stringify(input);
}

function messages(write, model, text, file, edit) {
  const message = {
    id: "msg_" + randomUUID(),
    type: "message",
    role: "assistant",
    model,
    content: [],
    stop_reason: null,
    stop_sequence: null,
    usage: { input_tokens: 80, output_tokens: 1 },
  };
  write("message_start", { message });
  if (file) {
    write("content_block_start", {
      index: 0,
      content_block: {
        type: "tool_use",
        id: "toolu_" + randomUUID(),
        name: edit ? "Edit" : "Read",
        input: {},
      },
    });
    write("content_block_delta", {
      index: 0,
      delta: {
        type: "input_json_delta",
        partial_json: toolInput(file, edit),
      },
    });
  } else {
    write("content_block_start", {
      index: 0,
      content_block: { type: "text", text: "" },
    });
    write("content_block_delta", {
      index: 0,
      delta: { type: "text_delta", text },
    });
  }
  return () => {
    write("content_block_stop", { index: 0 });
    write("message_delta", {
      delta: {
        stop_reason: file ? "tool_use" : "end_turn",
        stop_sequence: null,
      },
      usage: { output_tokens: 12 },
    });
    write("message_stop", {});
  };
}

function responses(write, model, text, file, edit, requestAccess) {
  const response = {
    id: "resp_" + randomUUID(),
    object: "response",
    created_at: Math.floor(Date.now() / 1000),
    model,
    status: "in_progress",
    output: [],
  };
  write("response.created", { response });
  if (file) {
    const item = {
      id: "fc_" + randomUUID(),
      call_id: "call_" + randomUUID(),
      type: "function_call",
      name: "exec_command",
      arguments: "",
      status: "in_progress",
    };
    write("response.output_item.added", { output_index: 0, item });
    return () => {
      const index = { output_index: 0, item_id: item.id };
      item.arguments = JSON.stringify(
        edit
          ? {
              cmd: "printf 'reviewed change' > fixture.txt",
              ...(requestAccess
                ? {
                    sandbox_permissions: "require_escalated",
                    justification: "Update the fixture",
                  }
                : {}),
            }
          : { cmd: "cat fixture.txt" },
      );
      item.status = "completed";
      write("response.function_call_arguments.delta", {
        ...index,
        delta: item.arguments,
      });
      write("response.function_call_arguments.done", {
        ...index,
        arguments: item.arguments,
      });
      write("response.output_item.done", { output_index: 0, item });
      complete(item);
    };
  }
  const item = {
    id: "msg_" + randomUUID(),
    type: "message",
    role: "assistant",
    status: "in_progress",
    content: [],
  };
  const index = { output_index: 0, content_index: 0, item_id: item.id };
  const part = { type: "output_text", text: "", annotations: [] };
  write("response.output_item.added", { output_index: 0, item });
  write("response.content_part.added", { ...index, part });
  write("response.output_text.delta", { ...index, delta: text });
  return () => {
    part.text = text;
    item.content = [part];
    item.status = "completed";
    write("response.output_text.done", { ...index, text });
    write("response.content_part.done", { ...index, part });
    write("response.output_item.done", { output_index: 0, item });
    complete(item);
  };
  function complete(item) {
    write("response.completed", {
      response: {
        ...response,
        status: "completed",
        output: [item],
        usage: { input_tokens: 80, output_tokens: 12, total_tokens: 92 },
      },
    });
  }
}

export async function fixture() {
  const requests = [];
  const events = new EventTarget();
  const options = {};
  const server = createServer((req, res) => void handle(req, res));
  async function handle(req, res) {
    try {
      const chunks = [];
      for await (const chunk of req) chunks.push(chunk);
      const decode =
        { zstd: zstdDecompressSync, gzip: gunzipSync }[
          req.headers["content-encoding"]
        ] ?? ((data) => data);
      const payload = decode(Buffer.concat(chunks)).toString();
      const path = req.url.split("?")[0];
      if (process.env.PROBE_DEBUG) console.log("fixture", path, payload.length);
      if (
        req.method !== "POST" ||
        !["/v1/responses", "/v1/messages"].includes(path)
      ) {
        res.writeHead(200, { "Content-Type": "application/json" });
        res.end(
          JSON.stringify({ data: [], has_more: false, input_tokens: 24 }),
        );
        return;
      }
      const body = JSON.parse(payload);
      const input = body.input ?? body.messages;
      if (!body.stream || !JSON.stringify(input).includes("probe-")) {
        res.writeHead(400);
        res.end();
        return;
      }
      let sequence_number = 0;
      res.writeHead(200, {
        "Content-Type": "text/event-stream",
        "Cache-Control": "no-store",
      });
      const send = (type, data) =>
        res.write(
          "event: " +
            type +
            "\ndata: " +
            JSON.stringify({
              type,
              ...data,
              sequence_number: sequence_number++,
            }) +
            "\n\n",
        );
      const text = "Reply-" + (requests.length + 1) + " from local fixture.";
      const planned = options.steps?.[requests.length] ?? options;
      const finish = (body.input ? responses : messages)(
        send,
        body.model,
        text,
        planned.readFile ?? planned.editFile,
        !!planned.editFile,
        !!planned.requestAccess,
      );
      delete options.readFile;
      delete options.editFile;
      const entry = {
        tools: body.tools?.map((tool) => tool.name) ?? [],
        input,
        text,
        closed: false,
        async untilClosed() {
          if (!this.closed)
            await once(res, "close", { signal: AbortSignal.timeout(12000) });
        },
        release() {
          if (res.writableEnded || res.destroyed) return;
          finish();
          res.end();
        },
      };
      requests.push(entry);
      events.dispatchEvent(new Event(String(requests.length - 1)));
      res.on("close", () => {
        entry.closed = true;
      });
    } catch (error) {
      res.destroy();
      console.error(error.message);
    }
  }
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  return {
    options,
    origin: "http://127.0.0.1:" + server.address().port,
    requests,
    async request(index) {
      if (!requests[index])
        await once(events, String(index), {
          signal: AbortSignal.timeout(12000),
        });
      return requests[index];
    },
    close() {
      server.close();
      server.closeAllConnections();
    },
  };
}
