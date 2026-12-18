package server

import "testing"

func TestLiveHostRestrictions(t *testing.T) {
	f := newLiveFixture(t)
	f.call(f.owner, "create", f.create, 200)
	hide := merge(f.host, Object{"userId": f.writer, "hidden": true})
	show := merge(hide, Object{"hidden": false})
	f.call(f.writer, "hide", hide, 403)
	f.call(f.owner, "hide", merge(hide, Object{"userId": f.owner}), 403)
	f.call(f.owner, "hide", merge(hide, Object{"userId": newID()}), 403)
	writerStatus := func(hidden bool) {
		t.Helper()
		snapshot := f.call(f.owner, "read", f.room, 200)
		if _, err := ValidateContract("liveSnapshot", snapshot); err != nil {
			t.Fatal(err, snapshot)
		}
		for _, member := range array(field(snapshot["room"], "members")) {
			if field(member, "userId") == f.writer {
				if !flag(field(member, "canHide")) || flag(field(member, "hidden")) != hidden || (hidden && flag(field(member, "canPrompt"))) {
					t.Fatal(member)
				}
				for _, person := range array(snapshot["participants"]) {
					if field(person, "userId") == f.writer && hidden {
						t.Fatal("hidden person in public roster")
					}
				}
				return
			}
		}
		t.Fatal("missing owner controls")
	}
	writerStatus(false)
	queued := f.queue(f.writer, "Pending access change")
	watch := f.subscribe(f.api, f.writer, false)
	f.call(f.owner, "hide", hide, 200)
	watch.expect("data: change")
	writerStatus(true)
	f.call(f.owner, "hide", hide, 200)
	f.call(f.writer, "read", f.room, 404)
	f.call(f.writer, "note", merge(f.room, Object{"id": newID(), "position": 0, "text": "Hidden"}), 404)
	if cmd := f.command(queued["id"]); cmd["status"] != "expired" {
		t.Fatal(cmd)
	}
	if _, err := f.store.read(t.Context(), func(q *Queries) any {
		if f.store.canRead(q, f.writer, f.project, text(f.room["roomId"])) {
			t.Fatal("archive remained readable")
		}
		return nil
	}); err != nil {
		t.Fatal(err)
	}
	// Restoring inheritance cannot revive a queued prompt or bypass a role change.
	f.exec("update orka.members set role='member' where project_id=$1 and user_id=$2", f.project, f.writer)
	f.call(f.owner, "hide", show, 200)
	writerStatus(false)
	view := f.call(f.writer, "read", f.room, 200)
	if flag(view["canNote"]) || flag(field(view["room"], "canPrompt")) || field(view["room"], "members") != nil {
		t.Fatal(view)
	}
	if cmd := f.command(queued["id"]); cmd["status"] != "expired" {
		t.Fatal(cmd)
	}
	f.exec("update orka.members set role='admin' where project_id=$1 and user_id=$2", f.project, f.writer)
	f.call(f.owner, "configure", merge(f.host, Object{"blocked": []string{f.writer}, "collaborate": true}), 200)
	f.call(f.owner, "hide", hide, 200)
	f.call(f.owner, "hide", show, 200)
	view = f.call(f.writer, "read", f.room, 200)
	if !flag(view["canNote"]) || flag(field(view["room"], "canPrompt")) {
		t.Fatal("restore bypassed watch-only override")
	}
	f.call(f.writer, "queue", merge(f.room, Object{"id": newID(), "text": "Denied"}), 403)
	// Even an identical later governance decision cancels the host's restore right.
	f.call(f.owner, "hide", hide, 200)
	f.exec("update orka.resource_access set rule=rule where project_id=$1 and resource_id=$2 and user_id=$3", f.project, f.room["roomId"], f.writer)
	f.call(f.owner, "hide", show, 403)
	f.call(f.writer, "read", f.room, 404)
	f.exec(`update orka.resource_access set rule='{"mode":"read","canShare":false}' where project_id=$1 and resource_id=$2 and user_id=$3`, f.project, f.room["roomId"], f.writer)
	f.call(f.owner, "hide", hide, 403)
	f.call(f.owner, "hide", show, 403)
	f.call(f.writer, "read", f.room, 200)
	f.exec("update orka.projects set governed=false where id=$1", f.project)
	f.call(f.owner, "hide", merge(hide, Object{"userId": f.reader}), 403)
}
