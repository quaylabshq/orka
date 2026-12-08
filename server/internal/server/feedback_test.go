package server

import (
	"bytes"
	"context"
	"log"
	"net/http"
	"net/http/httptest"
	"os"
	"strings"
	"testing"
	"time"
)

func TestFeedbackConnectorAndDashboard(t *testing.T) {
	dsn := os.Getenv("TEST_DATABASE_URL")
	if dsn == "" {
		t.Skip("set TEST_DATABASE_URL for a disposable PostgreSQL database")
	}
	store, err := Open(t.Context(), dsn, t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(store.Pool.Close)
	if err := store.Migrate(t.Context(), false); err != nil {
		t.Fatal(err)
	}
	ava, jo, reader, alpha, beta := newID(), newID(), newID(), newID(), newID()
	exec := func(sql string, args ...any) {
		t.Helper()
		if _, err := store.Pool.Exec(t.Context(), sql, args...); err != nil {
			t.Fatal(err)
		}
	}
	exec(`insert into orka.projects(id,name,created_by) values($1,'Alpha',$2),($3,'Beta',$4)`, alpha, ava, beta, jo)
	exec(`insert into orka.members(project_id,user_id,role) values($1,$2,'owner'),($3,$4,'owner'),($1,$5,'member')`, alpha, ava, beta, jo, reader)
	exec(`insert into orka.profiles(user_id,display_name,source) values ($1,'Ava','user')`, ava)
	t.Cleanup(func() {
		_, _ = store.Pool.Exec(context.Background(), "delete from orka.projects where id in ($1,$2)", alpha, beta)
		_, _ = store.Pool.Exec(context.Background(), "delete from orka.profiles where user_id=$1", ava)
	})
	key := "feedback-test-bridge"
	api := NewAPI(store, AuthSettings{Mode: "cloud", DashboardURL: "https://dashboard.example.test", dashboardKey: key}, "")
	api.Authenticate = func(_ context.Context, bearer string) (string, error) { return bearer, nil }
	post, get := http.MethodPost, http.MethodGet
	connector := "/v2/connector/tools"
	bridge := dashboardBridgePrefix + feedbackPath
	call := func(method, path, user, bridgeKey, client string, body any, want int) Object {
		t.Helper()
		req := httptest.NewRequestWithContext(t.Context(), method, path, bytes.NewReader(jsonBytes(body)))
		if user != "" {
			req.Header.Set("Authorization", "Bearer "+user)
		}
		req.Header.Set("X-Orka-Dashboard-Key", bridgeKey)
		req.Header.Set(feedbackClientHeader, client)
		response := httptest.NewRecorder()
		api.ServeHTTP(response, req)
		if response.Code != want || response.Header().Get("Cache-Control") != "no-store" {
			t.Fatalf("%s %s -> %d want %d: %s", method, path, response.Code, want, response.Body)
		}
		result, err := decode(response.Body.Bytes())
		if err != nil {
			t.Fatal(err)
		}
		return object(result)
	}
	submit := func(user, client string, arguments Object, want int) Object {
		t.Helper()
		return call(post, connector, user, "", client, Object{"name": feedbackTool, "arguments": arguments}, want)
	}
	var events bytes.Buffer
	previousOutput := log.Writer()
	log.SetOutput(&events)
	t.Cleanup(func() { log.SetOutput(previousOutput) })
	const alphaText = "Synthetic Alpha feedback"
	const alphaContext = "Synthetic Alpha context"
	alphaReceipt := submit(ava, "claude", Object{"text": "  " + alphaText + "  ", "context": alphaContext}, 200)
	if field(alphaReceipt["structuredContent"], "projectId") != alpha || field(alphaReceipt["structuredContent"], "message") != "Feedback sent to your Orka project." {
		t.Fatalf("feedback confirmation = %v", alphaReceipt)
	}
	submit(jo, "codex", Object{"text": "Synthetic Beta feedback", "projectId": beta}, 200)
	submit(ava, "claude", Object{"text": "Cross-team submission", "projectId": beta}, 404)
	submit(ava, "claude", Object{"text": "Invalid attribution", "userId": jo}, 400)
	submit(ava, "claude", Object{"text": "  "}, 400)
	if lines := strings.Split(strings.TrimSpace(events.String()), "\n"); len(lines) != 5 {
		t.Fatalf("expected one MCP call event for each authenticated submission, got %d", len(lines))
	} else {
		for i, line := range lines {
			_, payload, _ := strings.Cut(line, "mcp_call ")
			data, err := decode([]byte(payload))
			if err != nil || field(data, "tool") != feedbackTool || field(data, "ownerIds") == nil || len(array(field(data, "ownerIds"))) != 0 || strings.Contains(line, alphaText) || strings.Contains(line, alphaContext) {
				t.Fatalf("invalid feedback call event: %v", line)
			}
			if i == 0 && (field(data, "user") != ava || field(data, "team") != alpha || field(data, "client") != "claude") {
				t.Fatalf("feedback call event omitted scoped attribution: %v", line)
			}
			if i >= 2 && field(data, "team") != "" {
				t.Fatalf("feedback call event recorded an unverified project: %v", line)
			}
		}
	}
	call(get, feedbackPath, reader, key, "", nil, 404)
	call(get, bridge, reader, "wrong", "", nil, 404)
	call(get, bridge, "", key, "", nil, 401)
	call(post, connector, reader, "", "", Object{"name": "list_feedback", "arguments": Object{}}, 400)
	page := array(call(get, bridge, reader, key, "", nil, 200)["items"])
	if len(page) != 1 || field(page[0], "text") != alphaText || field(page[0], "context") != alphaContext ||
		field(page[0], "client") != "claude" || field(page[0], "projectName") != "Alpha" || field(page[0], "userName") != "Ava" || field(page[0], "userId") != ava {
		t.Fatalf("unexpected feedback visible to the project member: %v", page)
	}
	if when, err := time.Parse(time.RFC3339Nano, text(field(page[0], "createdAt"))); err != nil || when.IsZero() {
		t.Fatalf("invalid server timestamp: %v", page[0])
	}
	if rows := array(call(get, bridge, jo, key, "", nil, 200)["items"]); len(rows) != 1 ||
		field(rows[0], "projectId") != beta || field(rows[0], "context") != nil || field(rows[0], "client") != "codex" {
		t.Fatalf("unexpected feedback for the second project: %v", rows)
	}
	exec(`delete from orka.members where project_id=$1 and user_id=$2`, alpha, reader)
	if rows := array(call(get, bridge, reader, key, "", nil, 200)["items"]); len(rows) != 0 {
		t.Fatalf("revoked member read feedback: %v", rows)
	}
}
