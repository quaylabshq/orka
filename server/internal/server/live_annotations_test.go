package server

import (
	"strings"
	"testing"
)

func TestLiveRoomDetailsAndAnnotations(t *testing.T) {
	f := newLiveFixture(t)
	stream := f.subscribe(f.api, f.writer, false)
	source := merge(f.create, Object{"collaborate": false, "control": "watch", "permissionMode": "Managed by the original app",
		"accountMode": "Subscription", "activity": "Reading project source", "messages": []Object{
			{"role": "user", "text": "Inspect source.", "files": []string{"src/main.ts", ".env"}},
			{"role": "assistant", "text": "Done."},
		}})
	f.call(f.owner, "create", merge(source, Object{"accountMode": "private@example.test"}), 400)
	f.call(f.owner, "create", merge(source, Object{"permissionMode": strings.Repeat("🙂", 51)}), 400)
	boundary := strings.Repeat("-", 5)
	invalidHeader := boundary + "BEGIN PRIVATE KEY" + boundary
	f.call(f.owner, "create", merge(source, Object{"activity": invalidHeader}), 400)
	room := object(f.call(f.owner, "create", source, 200)["room"])
	stream.expect("data: change")
	if room["accountMode"] != "Subscription" || room["permissionMode"] != source["permissionMode"] || room["activity"] != source["activity"] {
		t.Fatal(room)
	}
	state := merge(f.publish, Object{"cursor": 2, "permissionMode": "bypassPermissions"})
	f.call(f.owner, "publish", state, 200)
	stream.expect("data: change")
	f.call(f.owner, "publish", state, 200)
	stream.quiet()
	view := f.call(f.writer, "read", f.room, 200)
	if !flag(view["canNote"]) || flag(field(view["room"], "canPrompt")) || field(view["room"], "permissionMode") != "bypassPermissions" || field(view["room"], "activity") != "" || field(view["room"], "accountMode") != "Subscription" {
		t.Fatal(view)
	}
	note := merge(f.room, Object{"id": newID(), "position": 1, "text": "Which revision?"})
	f.call(f.reader, "note", note, 403)
	f.call(f.writer, "note", merge(note, Object{"text": strings.Repeat("🙂", 2049)}), 400)
	f.call(f.writer, "note", merge(note, Object{"position": 2}), 409)
	f.call(f.writer, "note", merge(note, Object{"authorName": "Forged"}), 400)
	f.call(f.writer, "note", merge(note, Object{"text": invalidHeader}), 400)
	f.call(f.writer, "note", note, 200)
	stream.expect("data: change")
	f.call(f.writer, "note", note, 200)
	f.call(f.owner, "note", note, 409)
	f.call(f.writer, "note", merge(note, Object{"text": "Other"}), 409)
	pin := merge(f.host, Object{"id": newID(), "position": 0, "path": "src/main.ts", "revision": strings.Repeat("a", 64),
		"kind": "excerpt", "line": 20, "text": "return 42"})
	f.call(f.writer, "evidence", pin, 403)
	for _, bad := range []Object{{"position": 1}, {"path": ".env"}, {"path": "/outside"}, {"path": "other.ts"}, {"revision": "bad"}, {"line": 0}, {"text": invalidHeader}} {
		f.call(f.owner, "evidence", merge(pin, bad), 400)
	}
	f.call(f.owner, "evidence", merge(pin, Object{"text": strings.Repeat("🙂", 4097)}), 413)
	stream.quiet()
	f.call(f.owner, "evidence", pin, 200)
	stream.expect("data: change")
	f.call(f.owner, "evidence", pin, 200)
	f.call(f.owner, "evidence", merge(pin, Object{"kind": "diff"}), 409)
	stream.quiet()
	f.exec(`insert into orka.resource_access(project_id,resource_id,user_id,rule)
 values($1,$2,$3,'{"mode":"hidden","canShare":false}')`, f.project, f.room["roomId"], f.reader)
	stream.expect("data: change")
	f.call(f.reader, "read", f.room, 404)
	for _, user := range []string{f.writer, f.owner} {
		snapshot := f.call(user, "read", merge(f.room, Object{"cursor": 2}), 200)
		if _, err := ValidateContract("liveSnapshot", snapshot); err != nil {
			t.Fatal(err, snapshot)
		}
		people, notes, evidence := array(snapshot["participants"]), array(snapshot["notes"]), array(snapshot["evidence"])
		if len(people) != 2 || len(notes) != 1 || len(evidence) != 1 || len(array(snapshot["commands"])) != 0 || len(array(snapshot["messages"])) != 0 {
			t.Fatal(snapshot)
		}
		for _, person := range people {
			if len(object(person)) != 2 || field(person, "userId") == f.reader {
				t.Fatal(people)
			}
		}
		if field(notes[0], "authorId") != f.writer || field(notes[0], "authorName") != "Sam" || field(evidence[0], "text") != pin["text"] {
			t.Fatal(snapshot)
		}
	}
	f.call(f.owner, "end", f.host, 200)
	if flag(f.call(f.writer, "read", f.room, 200)["canNote"]) {
		t.Fatal("ended room accepted notes")
	}
	f.call(f.writer, "note", merge(note, Object{"id": newID()}), 409)
	f.call(f.owner, "evidence", merge(pin, Object{"id": newID()}), 409)
	if _, err := f.store.read(t.Context(), func(q *Queries) any {
		resource := f.store.resource(q, f.project, text(f.room["roomId"]))
		if number(resource["revision"]) != 1 {
			t.Fatal("annotations changed the archive")
		}
		return nil
	}); err != nil {
		t.Fatal(err)
	}
}
