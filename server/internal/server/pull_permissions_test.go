package server

import (
	"context"
	"encoding/json"
	"fmt"
	"net/http/httptest"
	"os"
	"strings"
	"testing"
	"time"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"
)

type pullTraceKey struct{}
type pullTrace struct{}

func (pullTrace) TraceQueryStart(ctx context.Context, _ *pgx.Conn, query pgx.TraceQueryStartData) context.Context {
	if counts, ok := ctx.Value(pullTraceKey{}).(map[string]int); ok {
		counts["total"]++
		switch {
		case strings.HasPrefix(query.SQL, "select payload from orka.resources where project_id=$1 and id=$2"):
			counts["resource"]++
		case strings.HasPrefix(query.SQL, "select rule from orka.resource_access"):
			counts["restriction"]++
		case strings.HasPrefix(query.SQL, "select p.governed,p.policy"):
			counts["project policy"]++
		}
	}
	return ctx
}

func (pullTrace) TraceQueryEnd(context.Context, *pgx.Conn, pgx.TraceQueryEndData) {}

// The PostgreSQL acceptance runner supplies its freshly migrated disposable database.
func TestPullPermissionReads(t *testing.T) {
	url := os.Getenv("ORKA_PULL_TEST_DATABASE_URL")
	if url == "" {
		t.Skip("run the PostgreSQL governance integration suite")
	}
	cfg, err := pgxpool.ParseConfig(url)
	if err != nil {
		t.Fatal(err)
	}
	cfg.ConnConfig.Tracer = pullTrace{}
	pool, err := pgxpool.NewWithConfig(t.Context(), cfg)
	if err != nil {
		t.Fatal(err)
	}
	defer pool.Close()
	exec := func(sql string, args ...any) {
		t.Helper()
		if _, err := pool.Exec(context.Background(), sql, args...); err != nil {
			t.Fatal(err)
		}
	}
	owner, member, admin, project := newID(), newID(), newID(), newID()
	rules := defaultProjectRules()
	rules["plan"] = Object{"mode": "read", "create": "publish", "canShare": false}
	exec("insert into orka.projects(id,name,revision,created_by,governed,policy,policy_revision) values($1,'Permission fixture',4,$2,true,$3,1)", project, owner, rules)
	defer exec("delete from orka.projects where id=$1", project)
	exec("insert into orka.members values($1,$2,'owner'),($1,$3,'member'),($1,$4,'admin')", project, owner, member, admin)
	leaf, left, right, root := newID(), newID(), newID(), newID()
	resource := func(id string, rev int, sources ...string) Object {
		return Object{"resourceId": id, "projectId": project, "revision": rev, "kind": "plan", "owner": owner, "contextSources": sources}
	}
	current := resource(root, 4, left, right)
	for _, r := range []Object{resource(leaf, 1), resource(left, 2, leaf), resource(right, 3, leaf), current} {
		exec("insert into orka.resources values($1,$2,$3,$4)", project, r["resourceId"], r["revision"], r)
	}
	// A historical event and the current row can supply different owners to legacy rules.
	historical := merge(current, Object{"owner": member})
	for i, r := range []Object{historical, current} {
		exec("insert into orka.events values($1,$2,$3)", project, i+3, Object{"revision": i + 3, "resource": r, "conflicts": []any{}, "related": []any{Object{"resource": current}}})
	}
	device, pending := newID(), newID()
	exec("insert into orka.devices(id,owner,name) values($1,$2,'Fixture Mac')", device, member)
	defer exec("delete from orka.devices where id=$1", device)
	exec("insert into orka.presence(project_id,resource_id,device_id,owner) values($1,$2,$3,$4)", project, root, device, member)
	review := Object{"id": pending, "projectId": project, "resourceId": root, "type": "change", "status": "pending", "author": member, "baseRevision": 4, "policyRevision": 1, "title": "Fixture draft", "previewHash": "fixture"}
	exec("insert into orka.review_requests values($1,$2,$3,'fixture',$4,$5)", project, pending, member, review, Object{"resource": historical})
	api := NewAPI(&Store{Pool: pool}, AuthSettings{}, "")
	api.Authenticate = func(_ context.Context, user string) (string, error) { return user, nil }
	pull := func(user string, policy int) Object {
		t.Helper()
		counts := map[string]int{}
		ctx := context.WithValue(t.Context(), pullTraceKey{}, counts)
		path := fmt.Sprintf("/v2/sync/pull?projectId=%s&governance=1&cursor=0&policyRevision=%d", project, policy)
		req := httptest.NewRequestWithContext(ctx, "GET", path, nil)
		req.Header.Set("Authorization", "Bearer "+user)
		req.Header.Set("X-Orka-Governance", "1")
		response := httptest.NewRecorder()
		start := time.Now()
		api.ServeHTTP(response, req)
		t.Logf("policy=%d status=%d elapsed=%v SQL=%v", policy, response.Code, time.Since(start), counts)
		if response.Code != 200 {
			t.Fatalf("pull status %d: %s", response.Code, response.Body.String())
		}
		var body Object
		if err := json.Unmarshal(response.Body.Bytes(), &body); err != nil {
			t.Fatal(err)
		}
		// Four distinct resources form a diamond. The related event and the
		// second event revisit its root, and both branches share the same leaf.
		if counts["project policy"] != 1 || counts["resource"] > 4 || counts["restriction"] > 4 {
			t.Errorf("repeated permission inputs were fetched: %v", counts)
		}
		if body["cursor"] != float64(4) || body["hasMore"] != false {
			t.Fatalf("unexpected cursor/hasMore: %v/%v", body["cursor"], body["hasMore"])
		}
		return body
	}
	modes := func(body Object) string {
		var modes []string
		for _, event := range array(body["events"]) {
			modes = append(modes, text(field(field(field(event, "resource"), "access"), "mode")))
		}
		return strings.Join(modes, ",")
	}
	visible := pull(member, 1)
	if len(array(visible["presence"])) != 1 || len(array(visible["requests"])) != 1 {
		t.Fatalf("visible context missing from presence or review: %v", visible)
	}
	if got := modes(visible); got != "publish,read" {
		t.Fatalf("historical/current access: %v", got)
	}
	if got := modes(pull(admin, 1)); got != "read,read" {
		t.Fatalf("admin access: %v", got)
	}
	if got := modes(pull(owner, 1)); got != "publish,publish" {
		t.Fatalf("owner access: %v", got)
	}
	reset := pull(member, 0)
	if reset["reset"] != true || modes(reset) != "read,read,read,read" {
		t.Fatalf("reset response: %v", reset)
	}
	exec("insert into orka.resource_access values($1,$2,$3,$4)", project, leaf, member, Object{"mode": "hidden"})
	revoked := pull(member, 1)
	requests := array(revoked["requests"])
	if len(array(revoked["presence"])) != 0 || len(requests) != 1 || field(requests[0], "title") != "Resource access changed" || field(requests[0], "status") != "stale" {
		t.Fatalf("revoked presence or author review visibility: %v", revoked)
	}
	if got := modes(revoked); got != "" {
		t.Fatalf("shared dependency revocation left visible events: %v", got)
	}
	if got := modes(pull(admin, 1)); got != "read,read" {
		t.Fatalf("one member's restriction affected another: %v", got)
	}
	exec("update orka.resources set payload=$3 where project_id=$1 and id=$2", project, leaf, resource(leaf, 1, root))
	if got := modes(pull(admin, 1)); got != "" {
		t.Fatalf("cyclic context remained visible: %v", got)
	}
	exec("delete from orka.resources where project_id=$1 and id=$2", project, leaf)
	if got := modes(pull(admin, 1)); got != "" {
		t.Fatalf("missing dependency remained visible: %v", got)
	}
}
