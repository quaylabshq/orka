package server

import (
	"strings"
	"testing"
)

func TestLiveSessionNames(t *testing.T) {
	f := newLiveFixture(t)
	f.exec("update orka.env_profiles set label=email where user_id=$1", f.owner)
	f.exec("update orka.env_profiles set label='Jamie' where user_id=$1", f.writer)
	f.call(f.owner, "create", merge(f.create, Object{"state": "idle", "turnId": nil}), 200)
	if name := field(array(f.call(f.writer, "list", Object{"projectId": f.project}, 200)["rooms"])[0], "ownerName"); name != "owner" {
		t.Fatal("the directory needs the username without the email domain")
	}
	check := func(want string) {
		t.Helper()
		snapshot := f.call(f.owner, "read", f.room, 200)
		if strings.Contains(string(jsonBytes(snapshot)), "@example.test") || strings.Contains(string(jsonBytes(snapshot)), "Member "+f.writer[:8]) {
			t.Fatal("private email or ID placeholder in the room")
		}
		for _, rows := range [][]any{array(snapshot["participants"]), array(field(snapshot["room"], "members"))} {
			names := map[string]string{}
			for _, row := range rows {
				names[text(field(row, "userId"))] = text(field(row, "name"))
			}
			if names[f.owner] != "owner" || names[f.writer] != want {
				t.Fatal("inconsistent name in the member list")
			}
		}
	}
	check("Sam")
	f.exec("delete from orka.profiles where user_id=$1", f.writer)
	check("Jamie")
	f.call(f.writer, "note", merge(f.room, Object{"position": 0, "id": newID(), "text": "Please verify."}), 200)
	queued := f.queue(f.writer, "Check the draft.")
	if f.command(queued["id"])["authorName"] != "Jamie" {
		t.Fatal("missing login label")
	}
	f.exec(`update orka.live_commands set author_name='Member '||left(author_id::text,8) where project_id=$1`, f.project)
	f.exec(`update orka.live_annotations set payload=jsonb_set(payload,'{authorName}',to_jsonb('Member '||left(author_id::text,8))) where project_id=$1`, f.project)
	check("Jamie")
	claim := f.call(f.owner, "claim", merge(queued, Object{"deviceId": f.device}), 200)
	if field(claim["command"], "authorName") != "Jamie" {
		t.Fatal("claim exposed a placeholder")
	}
	f.call(f.owner, "receipt", merge(f.host, Object{"id": queued["id"], "status": "sent"}), 200)
	next := merge(f.publish, Object{"messages": []Object{{"commandId": queued["id"], "role": "user", "text": "Check the draft."}}})
	for range 2 {
		f.call(f.owner, "publish", next, 200)
	}
	if _, err := f.store.read(t.Context(), func(q *Queries) any {
		saved := f.store.resource(q, f.project, text(f.room["roomId"]))
		file := fileMap(saved)[teamSessionFilePath]
		plain, err := decodeCloudGzip(f.store.readBlob(q, f.project, text(file["hash"])), privateCloudMaxBytes)
		if err != nil || !strings.Contains(string(plain), "Jamie: Check the draft.") {
			t.Fatal("the archive lost the username")
		}
		return nil
	}); err != nil {
		t.Fatal(err)
	}
	view := f.call(f.reader, "read", f.room, 200)
	for _, group := range []string{"messages", "notes", "commands"} {
		rows := array(view[group])
		if field(rows[len(rows)-1], "authorName") != "Jamie" {
			t.Fatalf("lost username in %s", group)
		}
	}
}

func TestLiveOwnerRename(t *testing.T) {
	f := newLiveFixture(t)
	f.call(f.owner, "create", f.create, 200)
	stream := f.subscribe(f.api, f.writer, false)
	change := merge(f.host, Object{"title": "Review rollout"})
	f.call(f.writer, "rename", change, 403)
	f.call(f.owner, "rename", merge(change, Object{"deviceId": newID()}), 403)
	f.call(f.owner, "rename", merge(change, Object{"title": "  "}), 400)
	f.call(f.owner, "rename", change, 200)
	stream.expect("data: change")
	f.call(f.owner, "rename", change, 200)
	stream.quiet()
	f.call(f.owner, "publish", f.publish, 200)
	if field(f.call(f.writer, "read", f.room, 200)["room"], "title") != change["title"] {
		t.Fatal("lost title on next publish")
	}
	f.call(f.owner, "end", f.host, 200)
	f.call(f.owner, "rename", change, 409)
	if _, err := f.store.read(t.Context(), func(q *Queries) any {
		saved := f.store.resource(q, f.project, text(f.room["roomId"]))
		if number(saved["revision"]) != 2 || saved["title"] != change["title"] {
			t.Fatal("the archive was not renamed exactly once")
		}
		return nil
	}); err != nil {
		t.Fatal(err)
	}
}
