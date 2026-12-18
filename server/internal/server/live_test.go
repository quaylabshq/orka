package server

import (
	"bytes"
	"context"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"
)

type liveFixture struct {
	teamSessionFixture
	t                           *testing.T
	writer, reader              string
	room, host, create, publish Object
}

func newLiveFixture(t *testing.T) liveFixture {
	fixture := newTeamSessionFixture(t)
	fixture.api.Settings.teamCompactSessions = true
	fixture.api.Settings.liveSessions = true
	room := Object{"projectId": fixture.project, "roomId": newID()}
	host := merge(room, Object{"deviceId": fixture.device})
	state := Object{"state": "working", "control": "steer", "turnId": "turn-A"}
	f := liveFixture{teamSessionFixture: fixture, t: t, writer: newID(), reader: newID(), room: room, host: host,
		create: merge(merge(host, state), Object{"sourceResourceId": newID(), "source": cloudTranscriptProviders[0], "title": "Test history", "contextSources": []string{},
			"messages": []Object{{"role": "user", "text": "Inspect a sample file."}}, "collaborate": true}),
		publish: merge(merge(host, state), Object{"messages": []Object{}, "cursor": 1})}
	f.api.Settings.livePilot = pilotForServer(false, "", "owner@example.test,writer@example.test,reader@example.test")
	f.store.livePilot = f.api.Settings.livePilot
	f.exec("insert into orka.env_profiles(user_id,label,email,email_verified) values ($1,'O','owner@example.test',true),($2,'W','writer@example.test',true),($3,'R','reader@example.test',true)", f.owner, f.writer, f.reader)
	t.Cleanup(func() {
		f.exec("delete from orka.env_profiles where user_id in ($1,$2,$3)", f.owner, f.writer, f.reader)
	})
	f.exec("update orka.projects set governed=true,role_policies=$2 where id=$1", f.project, defaultRolePolicies())
	f.exec("insert into orka.members(project_id,user_id,role) values($1,$2,'admin'),($1,$3,'member')", f.project, f.writer, f.reader)
	f.exec("insert into orka.profiles(user_id,display_name,source) values($1,'Sam','user')", f.writer)
	t.Cleanup(func() {
		f.exec("delete from orka.projects where id=$1", f.project)
		f.exec("delete from orka.devices where id=$1", f.device)
		f.exec("delete from orka.profiles where user_id=$1", f.writer)
	})
	return f
}
func (f liveFixture) exec(sql string, args ...any) {
	f.t.Helper()
	if _, err := f.store.Pool.Exec(context.WithoutCancel(f.t.Context()), sql, args...); err != nil {
		f.t.Fatal(err)
	}
}
func (f liveFixture) call(user, action string, body Object, status int) Object {
	f.t.Helper()
	return f.request(f.t, http.MethodPost, livePrefix+action, user, body, status)
}
func (f liveFixture) queue(user, prompt string) Object {
	f.t.Helper()
	cmd := merge(f.room, Object{"id": newID()})
	f.call(user, "queue", merge(cmd, Object{"text": prompt}), 200)
	return merge(cmd, Object{"revision": 1})
}
func (f liveFixture) command(id any) Object {
	f.t.Helper()
	for _, raw := range array(f.call(f.reader, "read", f.room, 200)["commands"]) {
		if field(raw, "id") == id {
			return object(raw)
		}
	}
	f.t.Fatal("missing command")
	return nil
}
func TestLiveSessionHistory(t *testing.T) {
	f := newLiveFixture(t)
	f.call(f.owner, "create", f.create, 200)
	f.call(f.owner, "create", f.create, 200)
	f.call(f.owner, "create", merge(f.create, Object{"roomId": newID()}), 409)
	f.call(f.owner, "create", merge(f.create, Object{"title": "Changed"}), 409)
	f.call(f.owner, "publish", merge(f.publish, Object{"partial": "Reading a sample file."}), 200)
	view := f.call(f.reader, "read", f.room, 200)
	if _, err := ValidateContract("liveSnapshot", view); err != nil {
		t.Fatalf("snapshot %v: %v", view, err)
	}
	if view["partial"] != "Reading a sample file." || field(view["room"], "members") != nil || field(view["room"], "blocked") != nil || flag(field(view["room"], "canPrompt")) {
		t.Fatal(view)
	}
	next := merge(f.publish, Object{"messages": []Object{{"role": "assistant", "text": "Done.", "files": []string{"sample.txt"}}}})
	for range 2 {
		if result := f.call(f.owner, "publish", next, 200); number(result["cursor"]) != 2 {
			t.Fatal(result)
		}
	}
	f.call(f.owner, "publish", merge(next, Object{"messages": []Object{{"role": "assistant", "text": "New text"}}}), 409)
	f.call(f.owner, "publish", merge(next, Object{"cursor": 3}), 409)
	delta := f.call(f.writer, "read", merge(f.room, Object{"cursor": 1}), 200)
	if !flag(field(delta["room"], "canPrompt")) || delta["partial"] != nil || len(array(delta["messages"])) != 1 || number(delta["cursor"]) != 2 {
		t.Fatal(delta)
	}
	f.call(f.owner, "end", f.host, 200)
	f.call(f.owner, "end", f.host, 200)
	f.call(f.owner, "publish", next, 409)
	list := func() []any { return array(f.call(f.reader, "list", Object{"projectId": f.project}, 200)["rooms"]) }
	if rows := list(); len(rows) != 1 || field(rows[0], "state") != "ended" || field(rows[0], "endedAt") == nil {
		t.Fatal(rows)
	}
	f.exec("update orka.live_rooms set ended_at=clock_timestamp()-interval '4 hours' where project_id=$1", f.project)
	if len(list()) != 0 {
		t.Fatal("room outlived directory expiry")
	}
	f.call(f.writer, "read", f.room, 404)
	_, err := f.store.read(t.Context(), func(q *Queries) any {
		resource := f.store.resource(q, f.project, text(f.room["roomId"]))
		if resource["sessionFormat"] != cloudTranscriptFormat || number(resource["revision"]) != 2 {
			t.Fatal(resource)
		}
		file := fileMap(resource)[teamSessionFilePath]
		plain, err := decodeCloudGzip(f.store.readBlob(q, f.project, text(file["hash"])), privateCloudMaxBytes)
		if err != nil {
			t.Fatal(err)
		}
		saved, err := validateCloudTranscript(plain, text(resource["title"]))
		if err != nil || len(saved.Turns) != 2 || saved.Turns[1].Text != "Done." || len(saved.Files) != 1 || saved.Files[0] != "sample.txt" {
			t.Fatalf("history %v: %v", saved, err)
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
}

func TestLiveQueueAndSteer(t *testing.T) {
	f := newLiveFixture(t)
	f.call(f.owner, "create", f.create, 200)
	immediate := merge(f.room, Object{"id": newID(), "text": "Review the test.", "turnId": "turn-A"})
	f.call(f.writer, "queue", merge(immediate, Object{"turnId": "stale"}), 409)
	f.call(f.reader, "queue", immediate, 403)
	f.call(f.writer, "queue", immediate, 200)
	first := f.command(immediate["id"])
	f.call(f.writer, "queue", immediate, 200)
	f.call(f.writer, "queue", merge(immediate, Object{"id": newID()}), 409)
	rows := array(f.call(f.reader, "read", f.room, 200)["commands"])
	if len(rows) != 1 || first["status"] != "steering" || first["dueAt"] == nil || field(rows[0], "dueAt") != first["dueAt"] || first["authorId"] != f.writer {
		t.Fatal("A retry duplicated the command, lost its author, or reset the veto")
	}
}

func TestLiveSessionVeto(t *testing.T) {
	f := newLiveFixture(t)
	f.call(f.owner, "create", f.create, 200)
	first := f.queue(f.writer, "Check the output.")
	steer := merge(first, Object{"turnId": "turn-A"})
	start := time.Now()
	f.call(f.writer, "steer", steer, 200)
	claim := merge(steer, Object{"deviceId": f.device, "revision": 2})
	f.call(f.owner, "claim", claim, 409)
	// No owner approval or UI acknowledgement. Only the host heartbeat runs.
	for range 4 {
		time.Sleep(2 * time.Second)
		f.call(f.owner, "lease", f.host, 200)
	}
	result := f.call(f.owner, "claim", claim, 200)
	if time.Since(start) < 8*time.Second || field(result["command"], "authorName") != "Sam" || field(result["command"], "status") != "claimed" {
		t.Fatal(result)
	}
	f.call(f.owner, "claim", claim, 409)
	receipt := merge(f.host, Object{"id": first["id"], "status": "sent"})
	f.call(f.owner, "receipt", receipt, 200)
	f.call(f.owner, "receipt", receipt, 200)
	prompt := Object{"role": "user", "commandId": first["id"], "text": "Check the output."}
	f.call(f.owner, "publish", merge(f.publish, Object{"messages": []Object{merge(prompt, Object{"text": "An unapproved message."})}}), 409)
	for range 2 {
		f.call(f.owner, "publish", merge(f.publish, Object{"messages": []Object{prompt}}), 200)
	}
	messages := array(f.call(f.reader, "read", f.room, 200)["messages"])
	if len(messages) != 2 || field(messages[1], "authorId") != f.writer || field(messages[1], "authorName") != "Sam" {
		t.Fatal(messages)
	}
}

func TestLiveDashboardHostRoutes(t *testing.T) {
	settings := AuthSettings{Mode: "cloud", DashboardURL: "https://example.test", dashboardKey: "test"}
	for action := range liveContracts {
		req := httptest.NewRequest(http.MethodPost, livePrefix+action, bytes.NewReader(nil))
		if settings.dashboardRequest(req, req.URL.Path) != nil {
			t.Fatal("bridge allowed missing key")
		}
		req.Header.Set("X-Orka-Dashboard-Key", "test")
		accepted := settings.dashboardRequest(req, req.URL.Path) != nil
		if accepted != includes([]string{"events", "note", "list", "read", "queue", "edit", "cancel", "steer", "reorder"}, action) {
			t.Fatal(action, accepted)
		}
	}
}

func TestLiveSessionCommands(t *testing.T) {
	f := newLiveFixture(t)
	f.call(f.owner, "create", f.create, 200)
	first := f.queue(f.writer, "First")
	second := f.queue(f.writer, "Second")
	enqueue := merge(f.room, Object{"id": first["id"], "text": "First"})
	f.call(f.writer, "queue", enqueue, 200)
	f.call(f.writer, "queue", merge(enqueue, Object{"text": "Other"}), 409)
	f.call(f.owner, "queue", enqueue, 409)
	f.call(f.reader, "queue", enqueue, 403)
	f.call(f.writer, "steer", merge(first, Object{"turnId": "turn-B"}), 409)
	f.call(f.writer, "steer", merge(first, Object{"turnId": "turn-A"}), 200)
	f.call(f.writer, "steer", merge(second, Object{"turnId": "turn-A"}), 409)
	f.call(f.writer, "edit", merge(first, Object{"text": "Changed"}), 409)
	f.call(f.owner, "edit", merge(first, Object{"revision": 2, "text": "Changed"}), 403)
	f.call(f.writer, "edit", merge(first, Object{"revision": 2, "text": "Changed"}), 200)
	if command := f.command(first["id"]); command["status"] != "queued" || command["turnId"] != nil || command["dueAt"] != nil || command["text"] != "Changed" {
		t.Fatal(command)
	}
	f.call(f.writer, "steer", merge(first, Object{"turnId": "turn-A", "revision": 3}), 200)
	f.call(f.owner, "cancel", merge(first, Object{"revision": 4}), 200)
	if command := f.command(first["id"]); command["status"] != "canceled" {
		t.Fatal(command)
	}
	f.call(f.owner, "claim", merge(first, Object{"deviceId": f.device, "turnId": "turn-A", "revision": 4}), 409)
	f.call(f.writer, "steer", merge(second, Object{"turnId": "turn-A"}), 200)
	f.call(f.owner, "publish", merge(f.publish, Object{"turnId": "turn-B"}), 200)
	if command := f.command(second["id"]); command["status"] != "expired" {
		t.Fatal(command)
	}
	// Owner promotion has no veto and retains the writer's attribution.
	third := f.queue(f.writer, "Third")
	f.call(f.owner, "steer", merge(third, Object{"turnId": "turn-B"}), 200)
	if promoted := f.command(third["id"]); promoted["status"] != "steering" || promoted["authorId"] != f.writer || promoted["dueAt"] != nil {
		t.Fatal("Owner promotion must keep the writer and skip the owner's veto")
	}
	claim := merge(third, Object{"turnId": "turn-B", "deviceId": f.device, "revision": 2})
	f.call(f.owner, "claim", merge(claim, Object{"turnId": "turn-A"}), 409)
	f.call(f.owner, "claim", claim, 200)
	f.call(f.owner, "receipt", merge(f.host, Object{"id": third["id"], "status": "failed"}), 200)
}

func TestLiveSessionSingleDispatch(t *testing.T) {
	f := newLiveFixture(t)
	f.call(f.owner, "create", merge(f.create, Object{"state": "idle", "turnId": nil}), 200)
	first, second := f.queue(f.writer, "First"), f.queue(f.writer, "Second")
	claim := merge(first, Object{"deviceId": f.device})
	next := merge(second, Object{"deviceId": f.device})
	f.call(f.owner, "claim", next, 409)
	results := make(chan int, 2)
	for range 2 {
		go func() {
			req := httptest.NewRequest(http.MethodPost, livePrefix+"claim", bytes.NewReader(jsonBytes(claim)))
			req.Header.Set("Authorization", "Bearer "+f.owner)
			res := httptest.NewRecorder()
			f.api.ServeHTTP(res, req)
			results <- res.Code
		}()
	}
	if a, b := <-results, <-results; !((a == 200 && b == 409) || (b == 200 && a == 409)) {
		t.Fatalf("competing claims returned %d and %d", a, b)
	}
	f.call(f.writer, "cancel", first, 409)
	f.call(f.owner, "claim", next, 409)
	f.exec("update orka.live_rooms set updated_at=clock_timestamp()-interval '11 seconds' where project_id=$1", f.project)
	f.call(f.owner, "publish", merge(f.publish, Object{"state": "idle", "turnId": nil}), 200)
	if c := f.command(first["id"]); c["status"] != "unknown" {
		t.Fatal(c)
	}
	f.call(f.owner, "claim", next, 409)
	f.call(f.owner, "receipt", merge(f.host, Object{"id": first["id"], "status": "failed"}), 200)
	f.call(f.owner, "claim", next, 200)
}

func TestLiveSessionAccess(t *testing.T) {
	f := newLiveFixture(t)
	project := Object{"projectId": f.project}
	f.api.Settings.liveSessions = false
	f.call(f.owner, "list", project, 404)
	if f.request(t, http.MethodGet, "/v2/instance", f.owner, nil, 200)["liveSessions"] != nil {
		t.Fatal("unexpected capability")
	}
	f.api.Settings.liveSessions = true
	if f.request(t, http.MethodGet, "/v2/instance", f.owner, nil, 200)["liveSessions"] != nil {
		t.Fatal("public pilot capability")
	}
	if f.request(t, http.MethodGet, "/v2/projects/capabilities", f.owner, nil, 200)["liveSessionPilot"] != f.owner {
		t.Fatal("missing capability")
	}
	f.call(newID(), "list", project, 404)
	f.call(f.owner, "create", merge(f.create, Object{"sourceId": newID()}), 400)
	f.call(f.owner, "create", merge(f.create, Object{"deviceId": newID()}), 403)
	f.call(f.owner, "create", merge(f.create, Object{"contextSources": []string{newID()}}), 403)
	f.call(f.owner, "create", merge(f.create, Object{"control": "watch"}), 409)
	f.call(f.owner, "create", f.create, 200)
	f.call(f.owner, "publish", merge(f.publish, Object{"contextSources": []string{newID()}}), 409)
	other := newID()
	f.exec("insert into orka.devices(id,owner,name) values($1,$2,'Another Mac')", other, f.owner)
	f.call(f.owner, "publish", merge(f.publish, Object{"deviceId": other}), 403)
	f.exec("delete from orka.devices where id=$1", other)
	f.call(f.writer, "end", f.host, 403)
	f.call(f.writer, "configure", merge(f.host, Object{"blocked": []string{}, "collaborate": false}), 403)
	queue := merge(f.room, Object{"id": newID(), "text": "Writer input"})
	f.call(f.reader, "queue", queue, 403)
	f.call(f.writer, "queue", queue, 200)
	f.call(f.owner, "configure", merge(f.host, Object{"blocked": []string{f.writer}, "collaborate": true}), 200)
	f.call(f.writer, "queue", merge(queue, Object{"id": newID()}), 403)
	if c := f.command(queue["id"]); c["status"] != "expired" {
		t.Fatal(c)
	}
	f.call(f.owner, "configure", merge(f.host, Object{"blocked": []string{}, "collaborate": true}), 200)
	queued := f.queue(f.writer, "Before revocation")
	f.call(f.owner, "publish", merge(f.publish, Object{"turnId": nil, "state": "idle"}), 200)
	f.exec("update orka.members set role='member' where project_id=$1 and user_id=$2", f.project, f.writer)
	f.call(f.owner, "claim", merge(queued, Object{"deviceId": f.device}), 409)
	if c := f.command(queued["id"]); c["status"] != "expired" {
		t.Fatal(c)
	}
	f.exec("delete from orka.members where project_id=$1 and user_id=$2", f.project, f.writer)
	f.call(f.writer, "read", f.room, 403)
	f.call(f.owner, "publish", merge(f.publish, Object{"control": "watch"}), 200)
	f.call(f.owner, "queue", merge(queue, Object{"id": newID()}), 403)
	f.exec("update orka.projects set archived_at=now() where id=$1", f.project)
	f.call(f.owner, "read", f.room, 403)
}

func TestLiveSessionDisconnected(t *testing.T) {
	f := newLiveFixture(t)
	f.call(f.owner, "create", f.create, 200)
	pending := f.queue(f.writer, "Steer")
	f.call(f.writer, "steer", merge(pending, Object{"turnId": "turn-A"}), 200)
	f.exec("update orka.live_rooms set updated_at=clock_timestamp()-interval '11 seconds' where project_id=$1", f.project)
	if state := field(f.call(f.reader, "read", f.room, 200)["room"], "state"); state != "offline" {
		t.Fatal(state)
	}
	f.call(f.writer, "queue", merge(f.room, Object{"id": newID(), "text": "While offline"}), 403)
	f.call(f.owner, "publish", f.publish, 200)
	if c := f.command(pending["id"]); c["status"] != "expired" {
		t.Fatal(c)
	}
	f.exec("update orka.live_rooms set updated_at=clock_timestamp()-interval '61 seconds' where project_id=$1", f.project)
	f.call(f.owner, "publish", f.publish, 409)
	if state := field(f.call(f.reader, "read", f.room, 200)["room"], "state"); state != "ended" {
		t.Fatal(state)
	}
	f.call(f.owner, "create", f.create, 409)
	f.call(f.owner, "create", merge(f.create, Object{"roomId": newID()}), 200)
}

func TestLiveSessionSourceAndRemoval(t *testing.T) {
	f := newLiveFixture(t)
	// Existing restricted source. Reading its derivative must obey the same policy.
	f.call(f.owner, "create", f.create, 200)
	f.call(f.owner, "end", f.host, 200)
	room := merge(f.room, Object{"roomId": newID()})
	host := merge(room, Object{"deviceId": f.device})
	create := merge(merge(f.create, host), Object{"sourceResourceId": f.room["roomId"]})
	f.call(f.owner, "create", create, 200)
	f.call(f.writer, "read", room, 200)
	f.exec(`insert into orka.resource_access(project_id,resource_id,user_id,rule)
 values($1,$2,$3,'{"mode":"hidden","canShare":false}')`, f.project, f.room["roomId"], f.writer)
	f.call(f.writer, "read", room, 404)
	if rows := array(f.call(f.writer, "list", Object{"projectId": f.project}, 200)["rooms"]); len(rows) != 0 {
		t.Fatal("derived room visible after source restriction")
	}
	// Delete from the regular team library while the host remains connected.
	id := text(room["roomId"])
	change := Object{"version": 2, "id": newID(), "projectId": f.project, "deviceId": f.device, "baseRevision": 2,
		"resource": Object{"resourceId": id, "source": create["source"], "logicalPath": text(create["source"]) + "/" + id, "kind": "session", "title": create["title"],
			"sessionFormat": cloudTranscriptFormat, "files": []any{}, "deleted": true}}
	req := httptest.NewRequest(http.MethodPost, "/v2/sync/push", bytes.NewReader(jsonBytes(change)))
	req.Header.Set("Authorization", "Bearer "+f.owner)
	req.Header.Set("X-Orka-Governance", "1")
	res := httptest.NewRecorder()
	f.api.ServeHTTP(res, req)
	if res.Code != 200 {
		t.Fatal(res.Code, res.Body.String())
	}
	f.call(f.owner, "read", room, 404)
	f.call(f.owner, "publish", merge(f.publish, host), 404)
	f.call(f.owner, "create", create, 409)
	var n int
	if err := f.store.Pool.QueryRow(t.Context(), "select count(*) from orka.live_messages where project_id=$1 and room_id=$2", f.project, id).Scan(&n); err != nil || n != 0 {
		t.Fatal(n, err)
	}
}

func TestLiveBoundSourceRevocation(t *testing.T) {
	f := newLiveFixture(t)
	f.exec("update orka.devices set owner=$2 where id=$1", f.device, f.writer)
	f.call(f.writer, "create", f.create, 200)
	f.call(f.writer, "end", f.host, 200)
	host := merge(f.host, Object{"roomId": newID()})
	f.call(f.writer, "create", merge(merge(f.create, host), Object{"sourceResourceId": f.room["roomId"]}), 200)
	f.call(f.writer, "publish", merge(f.publish, host), 200)
	f.exec(`insert into orka.resource_access(project_id,resource_id,user_id,rule)
        values($1,$2,$3,'{"mode":"read","canShare":false}')`, f.project, f.room["roomId"], f.writer)
	f.call(f.writer, "publish", merge(f.publish, host), 403)
	f.call(f.owner, "queue", Object{"projectId": f.project, "roomId": host["roomId"], "id": newID(), "text": "Recheck"}, 403)
}

func TestLiveSessionRedaction(t *testing.T) {
	f := newLiveFixture(t)
	sample := "AKIAIOSFODNN7EXAMPLE"
	unfinished := "-----BEGIN " + "PRIVATE KEY-----\nexample\n"
	for _, message := range []Object{
		{"role": "assistant", "text": "visible", "raw": "hidden"},
		{"role": "user", "authorId": f.writer, "text": "forged"},
		{"role": "user", "text": "visible", "files": []string{"../outside"}},
		{"role": "assistant", "text": sample},
		{"role": "assistant", "text": unfinished},
	} {
		f.call(f.owner, "create", merge(f.create, Object{"messages": []Object{message}}), 400)
	}
	f.call(f.owner, "create", f.create, 200)
	f.call(f.owner, "publish", merge(f.publish, Object{"partial": sample}), 400)
	f.call(f.owner, "publish", merge(f.publish, Object{"partial": unfinished}), 400)
	f.call(f.writer, "queue", merge(f.room, Object{"id": newID(), "text": sample}), 400)
	f.call(f.writer, "queue", merge(f.room, Object{"id": newID(), "text": "   "}), 400)
	if v := f.call(f.owner, "read", f.room, 200); v["partial"] != nil || len(array(v["commands"])) != 0 {
		t.Fatal(v)
	}
}

func TestLiveSessionFeatureGate(t *testing.T) {
	for _, example := range []struct {
		live, compact string
		enabled       bool
	}{{"", "", false}, {"0", "true", false}, {"1", "false", false}, {"1", "", true}} {
		settings, err := SettingsFromEnv(map[string]string{"ORKA_LIVE_SESSIONS": example.live, "ORKA_LIVE_SESSION_EMAILS": "owner@example.test", "ORKA_TEAM_COMPACT_SESSIONS": example.compact}, false)
		if err != nil || settings.liveSessions != example.enabled {
			t.Fatal(example, err)
		}
	}
}

func TestLiveLargeArchiveAfterDirectoryExpiry(t *testing.T) {
	f := newLiveFixture(t)
	rows := []Object{}
	for range 6 {
		rows = append(rows, Object{"role": "assistant", "text": strings.Repeat("release notes ", 60_000)})
	}
	f.call(f.owner, "create", merge(f.create, Object{"messages": rows}), 200)
	f.call(f.owner, "end", f.host, 200)
	f.exec("update orka.live_rooms set ended_at=clock_timestamp()-interval '5 hours' where project_id=$1", f.project)
	id := text(f.room["roomId"])
	if _, err := f.store.artifactDetail(t.Context(), f.writer, f.project, id); err != nil {
		t.Fatal(err)
	}
	if _, err := f.store.read(t.Context(), func(q *Queries) any {
		return f.store.artifactContent(q, f.store.resource(q, f.project, id), false)
	}); err == nil {
		t.Fatal("Public limit must still apply")
	}
}

func TestLivePilotRequiresVerifiedAccount(t *testing.T) {
	settings, err := SettingsFromEnv(map[string]string{"ORKA_LIVE_SESSIONS": "1"}, false)
	if err != nil || settings.liveSessions {
		t.Fatal("empty audience must disable Live", err)
	}
	f := newLiveFixture(t)
	f.call(f.owner, "create", f.create, 200)
	cmd := f.queue(f.writer, "Pending before loss of access")
	project := Object{"projectId": f.project}
	f.exec("update orka.env_profiles set email_verified=false where user_id=$1", f.writer)
	f.exec("update orka.env_profiles set email='outside@example.test' where user_id=$1", f.reader)
	for _, user := range []string{f.writer, f.reader} {
		caps := f.request(t, http.MethodGet, "/v2/projects/capabilities", user, nil, 200)
		if caps["liveSessions"] != nil || caps["liveSessionPilot"] != nil || caps["liveSessionImages"] != nil || caps["liveSessionRename"] != nil {
			t.Fatal("Pilot disclosed", caps)
		}
		f.call(user, "list", project, 404)
		f.call(user, "events", project, 404)
		f.call(user, "read", f.room, 404)
		f.call(user, "queue", merge(f.room, Object{"id": newID(), "text": "not eligible"}), 404)
	}
	snapshot := f.call(f.owner, "read", f.room, 200)
	if len(array(snapshot["participants"])) != 1 || field(array(snapshot["commands"])[0], "status") != "expired" {
		t.Fatal("Audience or pending work retained", cmd)
	}
	f.call(f.owner, "end", f.host, 200)
	f.exec("update orka.projects set governed=false where id=$1", f.project)
	_, err = f.store.read(t.Context(), func(q *Queries) any {
		id := text(f.room["roomId"])
		resource := f.store.resource(q, f.project, id)
		hash := text(field(array(resource["files"])[0], "hash"))
		if hash == "" || f.store.blobReadable(q, f.writer, f.project, hash) || !f.store.blobReadable(q, f.owner, f.project, hash) {
			t.Error("Direct download must follow pilot access")
		}
		if !f.store.canRead(q, f.owner, f.project, id) || f.store.canRead(q, f.writer, f.project, id) || f.store.artifactLinkAllowed(q, f.owner, f.store.resource(q, f.project, id)) {
			t.Error("Archive must stay private to the pilot")
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	f.exec("update orka.env_profiles set email_verified=true,email='WRITER@example.test' where user_id=$1", f.writer)
	f.call(f.writer, "read", f.room, 200)
	if field(f.api.dashboardAccessState("writer@example.test", dashboardNoPermissions)["available"], "liveSessions") != true || field(f.api.dashboardAccessState("outside@example.test", dashboardOwnerPermissions)["available"], "liveSessions") != nil {
		t.Fatal("Dashboard pilot must be independent of staff access")
	}
}

func TestLiveToolStreamAndQueueOrder(t *testing.T) {
	f := newLiveFixture(t)
	f.call(f.owner, "create", f.create, 200)
	tool := Object{"position": 1, "id": "call-1", "name": "Shell", "status": "running", "input": "check", "output": "line 1"}
	timeline := Object{"tools": []Object{tool}, "model": "local", "effort": "high"}
	f.call(f.owner, "publish", merge(f.publish, Object{"timeline": timeline}), 200)
	get := func() Object { return f.call(f.reader, "read", f.room, 200) }
	if Hash(get()["timeline"]) != Hash(timeline) {
		t.Fatal("missing tool state")
	}
	tool["status"] = "completed"
	tool["output"] = "line 1\nline 2"
	f.call(f.owner, "publish", merge(f.publish, Object{"timeline": timeline}), 200)
	if Hash(get()["timeline"]) != Hash(timeline) {
		t.Fatal("stale tool result")
	}
	tool["output"] = "-----BEGIN PRIVATE KEY-----"
	f.call(f.owner, "publish", merge(f.publish, Object{"timeline": timeline}), 400)
	first := f.queue(f.owner, "first")
	second := f.queue(f.writer, "second")
	f.call(f.writer, "reorder", merge(first, Object{"direction": "down"}), 403)
	f.call(f.writer, "reorder", merge(second, Object{"direction": "up"}), 200)
	if field(array(get()["commands"])[0], "id") != second["id"] {
		t.Fatal("wrong queue order")
	}
	f.call(f.writer, "reorder", merge(second, Object{"direction": "down"}), 409)
}
