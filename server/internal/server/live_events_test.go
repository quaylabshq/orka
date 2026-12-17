package server

import (
	"bufio"
	"bytes"
	"context"
	"net/http"
	"net/http/httptest"
	"testing"
	"time"
)

type liveFrames struct {
	t      *testing.T
	frames chan string
}

func (f liveFixture) subscribe(api *API, user string, bridge bool) liveFrames {
	t := f.t
	t.Helper()
	server := httptest.NewServer(api)
	t.Cleanup(server.Close)
	path := livePrefix + "events"
	if bridge {
		path = dashboardBridgePrefix + path
	}
	ctx, cancel := context.WithTimeout(t.Context(), 30*time.Second)
	t.Cleanup(cancel)
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, server.URL+path, bytes.NewReader(jsonBytes(Object{"projectId": f.project})))
	if err != nil {
		t.Fatal(err)
	}
	req.Header.Set("Authorization", "Bearer "+user)
	if bridge {
		req.Header.Set("X-Orka-Dashboard-Key", api.Settings.dashboardKey)
	}
	response, err := server.Client().Do(req)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { response.Body.Close() })
	if response.StatusCode != 200 || response.Header.Get("Content-Type") != "text/event-stream" || response.Header.Get("X-Accel-Buffering") != "no" {
		t.Fatal(response.StatusCode, response.Header)
	}
	stream := liveFrames{t: t, frames: make(chan string, 32)}
	go func() {
		defer close(stream.frames)
		scanner := bufio.NewScanner(response.Body)
		for scanner.Scan() {
			line := scanner.Text()
			if !scanner.Scan() || scanner.Text() != "" {
				return
			}
			select {
			case stream.frames <- line:
			case <-ctx.Done():
				return
			}
		}
	}()
	stream.expect("data: ready")
	return stream
}

func (s liveFrames) expect(frame string) {
	s.t.Helper()
	timeout := 3 * time.Second
	if frame == ": keepalive" {
		timeout = 14 * time.Second
	}
	select {
	case got, ok := <-s.frames:
		if got != frame || ok != (frame != "") {
			s.t.Fatalf("frame %q (open %v), expected %q", got, ok, frame)
		}
	case <-time.After(timeout):
		s.t.Fatalf("missing frame %q", frame)
	}
}
func (s liveFrames) quiet() {
	s.t.Helper()
	select {
	case frame := <-s.frames:
		s.t.Fatalf("unexpected frame %q", frame)
	case <-time.After(200 * time.Millisecond):
	}
}

func TestLiveEventsAcrossServers(t *testing.T) {
	f := newLiveFixture(t)
	f.call(newID(), "events", Object{"projectId": f.project}, 403)
	f.call(f.reader, "events", f.room, 400)
	other := NewAPI(f.store, f.api.Settings, "")
	other.Authenticate = f.api.Authenticate
	other.Settings.Mode = "cloud"
	other.Settings.DashboardURL = "https://example.test"
	other.Settings.dashboardKey = "fixture"
	desktop := f.subscribe(f.api, f.owner, false)
	dashboard := f.subscribe(other, f.writer, true)
	change := func() {
		t.Helper()
		desktop.expect("data: change")
		dashboard.expect("data: change")
	}
	f.call(f.owner, "create", f.create, 200)
	change()
	f.call(f.owner, "publish", f.publish, 200)
	for range 3 {
		result := f.call(f.owner, "lease", f.host, 200)
		if len(result) != 1 || !flag(result["ok"]) {
			t.Fatal(result)
		}
	}
	f.call(f.writer, "lease", f.host, 403)
	if _, err := f.store.transaction(t.Context(), func(q *Queries) any {
		q.Exec("update orka.live_rooms set collaborate=false where project_id=$1", f.project)
		q.Check(bad("rollback"))
		return nil
	}); err == nil {
		t.Fatal("expected rollback")
	}
	desktop.quiet()
	dashboard.quiet()
	preview := merge(f.publish, Object{"partial": "Fixture preview"})
	f.call(f.owner, "publish", preview, 200)
	change()
	f.call(f.owner, "publish", preview, 200)
	dashboard.quiet()
	c := f.queue(f.writer, "Preview only")
	change()
	f.call(f.writer, "edit", merge(c, Object{"text": "Revised"}), 200)
	change()
	f.call(f.writer, "steer", merge(c, Object{"revision": 2, "turnId": "turn-A"}), 200)
	change()
	f.call(f.owner, "cancel", merge(c, Object{"revision": 3}), 200)
	change()
	f.call(f.writer, "note", merge(f.room, Object{"id": newID(), "position": 0, "text": "Discuss"}), 200)
	change()
	f.exec("update orka.members set role='member' where project_id=$1 and user_id=$2", f.project, f.writer)
	change()
	f.call(f.writer, "queue", merge(f.room, Object{"id": newID(), "text": "no longer allowed"}), 403)
	f.exec("delete from orka.members where project_id=$1 and user_id=$2", f.project, f.writer)
	change()
	dashboard.expect("")
	f.call(f.writer, "read", f.room, 403)
	f.call(f.writer, "events", Object{"projectId": f.project}, 403)
	f.call(f.owner, "end", f.host, 200)
	desktop.expect("data: change")
	f.call(f.owner, "lease", f.host, 409)
	f.api.liveEvents.shutdown()
	desktop.expect("")
}

func TestLiveLeaseDeadlines(t *testing.T) {
	f := newLiveFixture(t)
	f.call(f.owner, "create", f.create, 200)
	f.exec("update orka.live_rooms set updated_at=clock_timestamp()-interval '9 seconds' where project_id=$1", f.project)
	stream := f.subscribe(f.api, f.reader, false)
	stream.expect("data: change")
	if state := field(f.call(f.reader, "read", f.room, 200)["room"], "state"); state != "offline" {
		t.Fatal(state)
	}
	f.call(f.owner, "lease", f.host, 200)
	stream.expect("data: change")
	if state := field(f.call(f.reader, "read", f.room, 200)["room"], "state"); state != "working" {
		t.Fatal(state)
	}
	f.exec("update orka.live_rooms set updated_at=clock_timestamp()-interval '59 seconds' where project_id=$1", f.project)
	stream.expect("data: change")
	stream.expect("data: change")
	if state := field(f.call(f.reader, "read", f.room, 200)["room"], "state"); state != "ended" {
		t.Fatal(state)
	}
	f.exec("update orka.live_rooms set ended_at=clock_timestamp()-interval '4 hours'+interval '1 second' where project_id=$1", f.project)
	stream.expect("data: change")
	stream.expect("data: change")
	f.call(f.reader, "read", f.room, 404)
	before := f.store.Pool.Stat().AcquireCount()
	stream.expect(": keepalive")
	if after := f.store.Pool.Stat().AcquireCount(); after != before {
		t.Fatalf("idle stream acquired %d database connections", after-before)
	}
}

func TestLiveStreamListenerLoss(t *testing.T) {
	f := newLiveFixture(t)
	stream := f.subscribe(f.api, f.reader, false)
	second := f.subscribe(f.api, f.writer, false)
	broker := &f.api.liveEvents
	broker.mu.Lock()
	broker.cancel()
	broker.mu.Unlock()
	stream.expect("")
	second.expect("")
	resumed := f.subscribe(f.api, f.reader, false)
	f.call(f.owner, "create", f.create, 200)
	resumed.expect("data: change")
	f.exec(`insert into orka.resource_access(project_id,resource_id,user_id,rule)
 values($1,$2,$3,'{"mode":"hidden","canShare":false}')`, f.project, f.room["roomId"], f.reader)
	resumed.expect("data: change")
	f.call(f.reader, "read", f.room, 404)
	f.exec("delete from orka.resources where project_id=$1 and id=$2", f.project, f.room["roomId"])
	resumed.expect("data: change")
	f.call(f.owner, "read", f.room, 404)
}
