package server

import (
	"encoding/base64"
	"net/http"
	"slices"
	"testing"
)

// Use the marker retained after permanent deletion, with no readable content.
func (f liveFixture) removedSource(kind string, refs ...string) string {
	f.t.Helper()
	id := newID()
	source := Object{"projectId": f.project, "resourceId": id, "kind": kind, "source": "shared", "owner": f.owner}
	if len(refs) > 0 {
		source["contextSources"] = refs
	}
	f.exec("insert into orka.resources values($1,$2,2,$3)", f.project, id, erasedResource(source, 2, f.owner))
	return id
}

func (f liveFixture) restrictSource(id, user string) {
	f.t.Helper()
	f.exec(`insert into orka.resource_access(project_id,resource_id,user_id,rule)
		values($1,$2,$3,'{"mode":"hidden","canShare":false}')`, f.project, id, user)
}

func TestLiveSessionRemovedSkill(t *testing.T) {
	f := newLiveFixture(t)
	f.exec("update orka.devices set owner=$2 where id=$1", f.device, f.writer)
	parent := f.removedSource("skill")
	skill := f.removedSource("skill", parent)
	f.restrictSource(parent, f.reader)
	refs := []string{skill}
	f.call(f.writer, "create", merge(f.create, Object{"contextSources": refs}), 200)
	f.call(f.writer, "publish", merge(f.publish, Object{"contextSources": refs, "messages": []Object{{"role": "assistant", "text": "Done."}}}), 200)
	f.call(f.reader, "read", f.room, 404)
	if got := f.call(f.owner, "read", f.room, 200); number(got["cursor"]) != 2 {
		t.Fatal("the shared conversation did not advance")
	}
	if _, err := f.store.read(t.Context(), func(q *Queries) any {
		room := f.store.resource(q, f.project, text(f.room["roomId"]))
		if !slices.Equal(stringsOf(room["contextSources"]), refs) || f.store.canRead(q, f.writer, f.project, skill) {
			t.Error("sharing must preserve the dependency without restoring the skill")
		}
		return nil
	}); err != nil {
		t.Fatal(err)
	}
	f.restrictSource(parent, f.writer)
	f.call(f.writer, "publish", f.publish, 404)
}

func TestLiveSessionSkillRemovedDuringTurn(t *testing.T) {
	f := newLiveFixture(t)
	id := newID()
	hash := bytesHash([]byte("retired skill"))
	skill := Object{"projectId": f.project, "resourceId": id, "kind": "skill", "source": "shared", "owner": f.owner, "revision": 1,
		"logicalPath": "sample", "files": []Object{{"hash": hash}}}
	f.exec("insert into orka.resources values($1,$2,1,$3)", f.project, id, skill)
	f.exec("insert into orka.snapshots values($1,$2,1,$3)", f.project, id, skill)
	f.call(f.owner, "create", merge(f.create, Object{"contextSources": []string{id}}), 200)
	deleted := merge(skill, Object{"deleted": true, "files": []any{}, "revision": 2})
	f.exec("update orka.resources set payload=$3, revision=2 where project_id=$1 and id=$2", f.project, id, deleted)
	f.call(f.owner, "publish", f.publish, 200)
	f.call(f.reader, "read", f.room, 200)
	if readable, err := f.store.read(t.Context(), func(q *Queries) any {
		return f.store.blobReadable(q, f.reader, f.project, hash)
	}); err != nil || readable != false {
		t.Fatalf("deleted skill blob access = %v, error = %v", readable, err)
	}
	f.restrictSource(id, f.reader)
	f.call(f.reader, "read", f.room, 404)
}

func TestSessionContextRestrictions(t *testing.T) {
	f := newLiveFixture(t)
	f.exec("update orka.devices set owner=$2 where id=$1", f.device, f.writer)
	hidden := f.removedSource("skill")
	f.restrictSource(hidden, f.writer)
	for _, id := range []string{hidden, newID(), f.removedSource("memory"), f.removedSource("session"), f.removedSource("skill", newID())} {
		f.call(f.writer, "create", merge(f.create, Object{"contextSources": []string{id}}), 403)
	}
	removed := f.removedSource("skill")
	_, err := f.store.transaction(t.Context(), func(q *Queries) any {
		target := Object{"resourceId": newID(), "kind": "memory", "contextSources": []string{removed}}
		f.store.sourcePermissions(q, f.owner, f.project, target, nil, false)
		return nil
	})
	if err == nil {
		t.Fatal("non-session writes still require a current source")
	}
}

func (f liveFixture) stageSession(skill string) Object {
	t := f.t
	t.Helper()
	id, request := newID(), newID()
	body := teamSessionTestBytes(t, `{"format":"orka-transcript-v1","provider":"pi","turns":[{"role":"user","text":"Test request"}]}`)
	upload := Object{"projectId": f.project, "resourceId": id, "requestId": request, "deviceId": f.device, "title": "Sample", "contentEncoding": "gzip-v1", "content": base64.StdEncoding.EncodeToString(body)}
	staged := f.request(t, http.MethodPost, teamSessionBlobsPath, f.owner, upload, 200)
	resource := Object{"resourceId": id, "kind": "session", "source": "pi", "logicalPath": "pi/" + id, "title": upload["title"],
		"sessionFormat": cloudTranscriptFormat, "files": []any{staged["file"]}, "deleted": false, "contextSources": []string{skill}}
	return Object{"version": 2, "id": request, "projectId": f.project, "deviceId": f.device, "baseRevision": 0, "resource": resource}
}

func TestSessionReviewRemovedSkill(t *testing.T) {
	f := newLiveFixture(t)
	skill := f.removedSource("skill")
	f.restrictSource(skill, f.reader)
	change := f.stageSession(skill)
	if _, err := f.store.governanceAction(teamCompactSessionContext(t.Context()), f.owner, "submit", Object{"projectId": f.project, "change": change}); err != nil {
		t.Fatal(err)
	}
	input := Object{"projectId": f.project, "id": change["id"]}
	view, err := f.store.governanceAction(t.Context(), f.writer, "request", input)
	if err != nil {
		t.Fatal(err)
	}
	audience := stringsOf(field(view, "audience"))
	if !flag(field(field(view, "request"), "canReview")) || !slices.Contains(audience, f.writer) || slices.Contains(audience, f.reader) {
		t.Fatal("review should only include members with access to the original skill")
	}
	f.restrictSource(skill, f.writer)
	if _, err = f.store.governanceAction(t.Context(), f.writer, "request", input); err == nil {
		t.Fatal("review still accessible after revocation")
	}
}

func TestSelectedSessionRemovedSkill(t *testing.T) {
	f := newLiveFixture(t)
	skill := f.removedSource("skill")
	change := f.stageSession(skill)
	id := text(field(change["resource"], "resourceId"))
	response := authRequest(f.api, http.MethodPost, "/v2/sharing/selected", string(jsonBytes(change)), http.Header{
		"Authorization":     {"Bearer " + f.owner},
		"X-Orka-Governance": {"1"},
	})
	result, err := decode(response.Body.Bytes())
	if response.Code != 200 || err != nil || field(result, "status") != "published" {
		t.Fatalf("session was not published: %d %s", response.Code, response.Body)
	}
	if _, err := f.store.transaction(t.Context(), func(q *Queries) any {
		accepted := f.store.resource(q, f.project, id)
		if !slices.Equal(stringsOf(accepted["contextSources"]), []string{skill}) || !f.store.canRead(q, f.reader, f.project, id) {
			t.Error("eligible readers should see the session with its dependencies intact")
		}
		update := Object{"kind": "session", "resourceId": id}
		f.store.sourcePermissions(q, f.owner, f.project, update, accepted, false)
		if !slices.Equal(stringsOf(update["contextSources"]), []string{skill}) {
			t.Error("later session updates must retain the original sources")
		}
		f.store.setAccess(q, f.owner, f.project, id, f.reader, Object{"mode": "read", "canShare": false})
		return nil
	}); err != nil {
		t.Fatal(err)
	}
}
