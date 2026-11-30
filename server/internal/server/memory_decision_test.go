package server

import (
	"bytes"
	"context"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"strings"
	"testing"
	"time"
)

func TestOwnerDecisionPreservesMixedEdits(t *testing.T) {
	resolver := memoryResolverFunc(func(_ context.Context, state Object) ([]Object, error) {
		if got := len(array(state["conflicts"])); got != 2 {
			t.Fatalf("got %d disputed spans", got)
		}
		return []Object{{"choice": "ask"}, {"choice": "keep_both"}}, nil
	})
	_, _, err := ConsolidateLearnedMemory(t.Context(), "Quota\nApproved\nEnd\n", "Quota\nSigned 10\nApproved\nKeep blue\nEnd\n", "Quota\nSigned 20\nApproved\nKeep green\nEnd\nNew note\n", Object{}, resolver)
	d, ok := err.(*MemoryOwnerDecision)
	if !ok || d.CurrentText != "Quota\nSigned 10\nApproved\nKeep blue\nKeep green\nEnd\nNew note\n" || d.ProposedText != "Quota\nSigned 20\nApproved\nKeep blue\nKeep green\nEnd\nNew note\n" {
		t.Fatalf("unexpected alternatives %#v", err)
	}
}

func TestOversizedLearnedMemoryPreservesOwnerAlternatives(t *testing.T) {
	base := strings.Repeat("old", 5000) + "\nunchanged\n"
	newLine := strings.Repeat("new", 5000) + "\n"
	resolver := &JevResolver{Enabled: true, APIKey: "fixture", Client: &http.Client{Transport: jevTransportFunc(func(*http.Request) (*http.Response, error) {
		t.Fatal("oversized disputed spans were sent to the provider")
		return nil, nil
	})}}
	_, _, err := ConsolidateLearnedMemory(t.Context(), base, base, newLine+"unchanged\nlocal addition\n", Object{}, resolver.OwnerDecisions())
	decision, ok := err.(*MemoryOwnerDecision)
	if !ok || decision.CurrentText != base+"local addition\n" || decision.ProposedText != newLine+"unchanged\nlocal addition\n" {
		t.Fatalf("wanted complete owner alternatives including the uncontested addition, got %T", err)
	}
}

func TestLearnedMemoryDecisionLimits(t *testing.T) {
	hunk := Object{"base": "", "current": "", "incoming": ""}
	for _, tc := range []struct {
		name         string
		count, bytes int
		oversized    bool
	}{
		{"128 spans", 128, 0, false}, {"129 spans", 129, 0, true},
		{"24000 bytes", 1, 24000, false}, {"24001 bytes", 1, 24001, true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			hunks := make([]any, tc.count)
			for i := range hunks {
				hunks[i] = clone(hunk)
			}
			if tc.bytes > 0 {
				object(hunks[0])["current"] = strings.Repeat("x", tc.bytes-len(jsonBytes(hunks)))
			}
			calls := 0
			client := &JevResolver{Enabled: true, APIKey: "fixture", Client: &http.Client{Transport: jevTransportFunc(func(*http.Request) (*http.Response, error) {
				calls++
				return nil, errors.New("fixture provider offline")
			})}}
			answers, err := client.OwnerDecisions().Resolve(t.Context(), Object{"conflicts": hunks})
			if !tc.oversized {
				if err == nil || err.Error() != "Memory consolidation pending: jev_network" || calls != 2 || len(answers) != 0 {
					t.Fatalf("eligible input: answers=%d calls=%d error=%v", len(answers), calls, err)
				}
				return
			}
			if err != nil || calls != 0 || len(answers) != tc.count {
				t.Fatal("oversized input must go directly to the owner")
			}
			for _, answer := range answers {
				if answer["choice"] != "ask" {
					t.Fatal("disputed span was resolved without an owner")
				}
			}
		})
	}
}

// The fixture calls the actual v2 routes, including missing acknowledgments, on a
// disposable database. Both project modes share the same API implementation.
func TestMemoryOwnerDecisionPostgres(t *testing.T) {
	url := os.Getenv("ORKA_TEST_MEMORY_DECISION_DATABASE_URL")
	if url == "" {
		t.Skip("requires disposable API integration database")
	}
	store, err := Open(t.Context(), url, t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer store.Pool.Close()
	if err := store.Migrate(t.Context(), false); err != nil {
		t.Fatal(err)
	}
	for _, tc := range []struct {
		name               string
		governed, selected bool
	}{
		{"ungoverned push", false, false}, {"governed selected", true, true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			owner, writer, other, device, resource := newID(), newID(), newID(), newID(), newID()
			var project string
			run := func(fn func(*Queries) any) any {
				t.Helper()
				result, err := store.transaction(t.Context(), fn)
				if err != nil {
					t.Fatal(err)
				}
				return result
			}
			run(func(q *Queries) any {
				project = store.createProject(q, owner, "Decision fixture", tc.governed, nil, nil, false)
				q.Exec("insert into orka.members values($1,$2,'member'),($1,$3,'member')", project, writer, other)
				store.device(q, writer, device, "Fixture", nil)
				return nil
			})
			api := NewAPI(store, AuthSettings{Mode: "self-hosted", Password: true}, "")
			api.Authenticate = func(_ context.Context, token string) (string, error) { return token, nil }
			call := func(user, path string, body Object, want int) any {
				t.Helper()
				rec := httptest.NewRecorder()
				req := httptest.NewRequest(http.MethodPost, path, bytes.NewReader(jsonBytes(body)))
				req.Header.Set("Authorization", "Bearer "+user)
				req.Header.Set("X-Orka-Governance", "1")
				api.ServeHTTP(rec, req)
				if rec.Code != want {
					t.Fatalf("%s %s: status %d, wanted %d: %s", path, text(body["action"]), rec.Code, want, rec.Body)
				}
				value, err := decode(rec.Body.Bytes())
				if err != nil {
					t.Fatal(err)
				}
				return value
			}
			change := func(revision int64, body string) Object {
				t.Helper()
				file := run(func(q *Queries) any {
					h := store.putBlob(q, project, []byte(body))
					q.Exec("insert into orka.blobs(project_id,hash,size) values($1,$2,$3) on conflict do nothing", project, h, len(body))
					q.Exec("insert into orka.blob_uploads values($1,$2,$3) on conflict do nothing", project, h, writer)
					return Object{"path": "content.md", "hash": h, "size": len(body), "executable": false}
				})
				return Object{"version": 2, "projectId": project, "id": newID(), "deviceId": device, "baseRevision": revision, "resource": Object{"resourceId": resource, "kind": "memory", "source": "codex", "logicalPath": "codex/memory.md", "title": "Build notes", "deleted": false, "files": []any{file}}}
			}
			action := func(user, name string, input Object, code int) any {
				t.Helper()
				return call(user, "/v2/governance/action", Object{"action": name, "input": merge(input, Object{"projectId": project})}, code)
			}
			const push = "/v2/sync/push"
			refID := newID()
			ref := change(0, "Upstream notes\n")
			ref["resource"] = merge(object(ref["resource"]), Object{"resourceId": refID, "logicalPath": "codex/upstream.md"})
			call(writer, push, ref, 200)
			first := call(writer, push, change(0, "Quota 10\nChecks\n"), 200)
			base := number(field(field(first, "event"), "revision"))
			incoming := change(base, "Quota 20\nChecks\nRun audit\n")
			object(incoming["resource"])["contextSources"] = []any{refID}
			calls := 0
			unavailable := true
			store.Resolver = memoryResolverFunc(func(_ context.Context, state Object) ([]Object, error) {
				calls++
				if unavailable {
					return nil, memoryUnavailable("jev_network")
				}
				answers := []Object{}
				for range array(state["conflicts"]) {
					answers = append(answers, Object{"choice": "ask"})
				}
				return answers, nil
			})
			target := push + "?memoryDecision=2"
			if tc.selected {
				target = "/v2/sharing/selected?memoryDecision=2"
			}
			call(writer, target, incoming, 503)
			if len(array(action(owner, "requests", Object{}, 200))) != 0 {
				t.Fatal("outage created a review")
			}
			unavailable = false
			ack := call(writer, target, incoming, 200)
			receipt := ack
			if tc.selected {
				if field(ack, "status") != "held" {
					t.Fatalf("held selected share reported %v", field(ack, "status"))
				}
				receipt = field(ack, "receipt")
			}
			if !heldMemoryReceipt(receipt) || number(field(field(receipt, "event"), "revision")) != base {
				t.Fatal("wrong hold receipt")
			}
			if Canonical(call(writer, target, incoming, 200)) != Canonical(ack) || calls != 2 {
				t.Fatalf("unstable hold or repeated inference: %d", calls)
			}
			if field(field(call(writer, push, incoming, 200), "memoryDecision"), "status") != "rejected" {
				t.Fatal("old client cannot retire hold")
			}
			call(writer, target, merge(incoming, Object{"baseRevision": 0}), 409)
			if len(array(action(owner, "requests", Object{}, 200))) != 0 || len(array(action(other, "requests", Object{}, 200))) != 0 {
				t.Fatal("hold surfaced in the review inbox")
			}
			rows := array(action(writer, "requests", Object{}, 200))
			if len(rows) != 1 || field(rows[0], "status") != "rejected" || field(rows[0], "retained") != true || field(rows[0], "unread") != false || field(rows[0], "canReview") != false {
				t.Fatalf("author's legacy queue cannot settle quietly: %v", rows)
			}
			id := Object{"id": incoming["id"]}
			action(other, "request", id, 403)
			detail := action(writer, "request", id, 200)
			d := object(field(field(detail, "content"), "memoryDecision"))
			if d["currentText"] != "Quota 10\nChecks\nRun audit\n" || d["proposedText"] != "Quota 20\nChecks\nRun audit\n" {
				t.Fatal("lost independent edits")
			}
			status := field(detail, "request")
			action(owner, "decide", merge(id, Object{"previewHash": field(status, "previewHash"), "expectedPolicyRevision": field(status, "policyRevision"), "decision": "approve", "memoryChoice": "accept_incoming"}), 409)
			if Canonical(run(func(q *Queries) any { return store.heldMemoryIDs(q, owner, project) })) != Canonical([]string{resource}) {
				t.Fatal("active context included a disputed memory")
			}
			reader := Reader{Store: store, User: owner}
			contextItems := func() []any {
				reply, err := reader.run(t.Context(), "get_project_context", Object{"projectId": project})
				if err != nil {
					t.Fatal(err)
				}
				return array(field(reply, "items"))
			}
			for _, item := range contextItems() {
				if field(item, "id") == resource {
					t.Fatal("disputed resource leaked into connector context")
				}
			}
			if tc.selected {
				// A suggestion cannot suppress an authorized published fact.
				run(func(q *Queries) any {
					q.Exec(`update orka.review_requests set content=jsonb_set(content,'{suggestion}','true') where project_id=$1 and id=$2`, project, incoming["id"])
					return nil
				})
				if len(run(func(q *Queries) any { return store.heldMemoryIDs(q, owner, project) }).([]string)) != 0 {
					t.Fatal("suggestion masked shared context")
				}
				run(func(q *Queries) any {
					q.Exec(`update orka.review_requests set content=jsonb_set(content,'{suggestion}','false') where project_id=$1 and id=$2`, project, incoming["id"])
					return nil
				})
			}
			if tc.selected {
				old := call(writer, "/v2/sharing/selected?memoryDecision=1", incoming, 200)
				if field(old, "status") != "rejected" {
					t.Fatal("old selected uploader did not settle")
				}
			}
			// Retained file bytes must not be readable just by knowing their hash.
			rawHash := text(field(array(field(incoming["resource"], "files"))[0], "hash"))
			if run(func(q *Queries) any { return store.blobReadable(q, other, project, rawHash) }) != false {
				t.Fatal("other member read retained-only bytes")
			}
			if run(func(q *Queries) any { return store.blobReadable(q, writer, project, rawHash) }) != true {
				t.Fatal("author lost retained bytes")
			}
			// Independently accepted exact content is fresh evidence. Its own write
			// is the only revision, and the original sender keeps its immutable ACK.
			store.Resolver = memoryResolverFunc(func(_ context.Context, state Object) ([]Object, error) {
				result := []Object{}
				for range array(state["conflicts"]) {
					result = append(result, Object{"choice": "accept_incoming"})
				}
				return result, nil
			})
			confirmed := call(writer, push, change(base, "Quota 20\nChecks\nRun audit\n"), 200)
			if number(field(field(confirmed, "event"), "revision")) != base+1 || len(run(func(q *Queries) any { return store.heldMemoryIDs(q, owner, project) }).([]string)) != 0 {
				t.Fatal("accepted candidate did not clear context hold")
			}
			found := false
			for _, item := range contextItems() {
				if field(item, "id") == resource {
					found = true
				}
			}
			if !found {
				t.Fatal("resolved context remained hidden")
			}
			if Canonical(call(writer, target, incoming, 200)) != Canonical(ack) {
				t.Fatal("late retry changed held receipt")
			}
			// A mirror can retry without a connected uploader. First bind it while the
			// upstream revision is known. A newer matching source later publishes
			// the exact held proposal and leaves the historical receipt intact.
			withResource := func(id string, rev int64, body, mirror string) Object {
				m := change(rev, body)
				meta := Object{"topic": "Catalog", "scope": "billing", "provider": "codex", "supersedes": []any{}}
				if mirror != "" {
					meta["mirrorOf"] = mirror
				}
				m["resource"] = merge(object(m["resource"]), Object{"resourceId": id, "source": "shared", "logicalPath": "knowledge/" + id + ".md", "memory": meta})
				return m
			}
			src, mir, derived := newID(), newID(), newID()
			sourceAck := call(writer, push, withResource(src, 0, "signed limit 14\n", ""), 200)
			sourceRev := number(field(field(sourceAck, "event"), "revision"))
			mirrorAck := call(writer, push, withResource(mir, 0, "signed limit 14\n", src), 200)
			mirrorRev := number(field(field(mirrorAck, "event"), "revision"))
			child := withResource(derived, 0, "Derived limit.\n", "")
			object(child["resource"])["contextSources"] = []any{mir}
			call(writer, push, child, 200)
			wantMirror := withResource(mir, mirrorRev, "signed limit 22\n", src)
			held := call(writer, push+"?memoryDecision=2", wantMirror, 200)
			if !heldMemoryReceipt(held) || field(field(held, "memoryDecision"), "withholdContext") != true {
				t.Fatal("mirror candidate overrode its source")
			}
			suppressed := stringsOf(run(func(q *Queries) any { return store.heldMemoryIDs(q, owner, project) }))
			if !includes(suppressed, mir) || !includes(suppressed, derived) {
				t.Fatalf("did not withhold derived disputed values: %v", suppressed)
			}
			latest := "signed limit 22\n"
			if tc.selected {
				latest = "signed limit 14\n"
			}
			call(writer, push, withResource(src, sourceRev, latest, ""), 200)
			proved := run(func(q *Queries) any { return store.memoryDecisionText(q, project, store.resource(q, project, mir)) })
			if proved != latest || len(run(func(q *Queries) any { return store.heldMemoryIDs(q, owner, project) }).([]string)) != 0 {
				t.Fatalf("verified source did not settle its mirror: %q", proved)
			}
			if Canonical(call(writer, push+"?memoryDecision=2", wantMirror, 200)) != Canonical(held) {
				t.Fatal("source recheck mutated original receipt")
			}
			if !tc.selected {
				// The provider context bound also makes a passive durable hold.
				store.Resolver = &JevResolver{}
				var large = change(number(field(field(confirmed, "event"), "revision")), strings.Repeat("oversized ", 3000)+"\n")
				heldLarge := call(writer, push+"?memoryDecision=2", large, 200)
				if !heldMemoryReceipt(heldLarge) || Canonical(call(writer, push+"?memoryDecision=2", large, 200)) != Canonical(heldLarge) || len(array(action(owner, "requests", Object{}, 200))) != 0 {
					t.Fatal("oversized input prompted or changed on retry")
				}
			}
			// Simulate an installed service upgrading while an uploader still waits
			// for a v1 owner decision. The row is never an actionable owner review.
			run(func(q *Queries) any {
				q.Exec("delete from orka.receipts where project_id=$1 and id=$2", project, incoming["id"])
				q.Exec(`update orka.review_requests set payload=jsonb_set(payload,'{status}','"pending"') where project_id=$1 and id=$2`, project, incoming["id"])
				return nil
			})
			if len(array(action(owner, "requests", Object{}, 200))) != 0 {
				t.Fatal("legacy pending memory prompted owner")
			}
			if !heldMemoryReceipt(call(writer, push+"?memoryDecision=2", incoming, 200)) {
				t.Fatal("legacy pending upload failed to retire")
			}
		})
	}
}

func TestOwnerVerifiesOnlyMarginalChoicesInSwappedOrder(t *testing.T) {
	cases := []struct {
		first, verify, want   string
		firstVote, secondVote float64
	}{
		{"keep_current", "accept_incoming", "keep_current", .65, .75},
		{"accept_incoming", "keep_current", "accept_incoming", .84, .65},
		{"keep_both", "keep_both", "keep_both", .8, .8},
		{"keep_current", "keep_current", "ask", .8, .8},
		{"accept_incoming", "accept_incoming", "ask", .8, .8},
		{"keep_current", "accept_incoming", "ask", .8, .6},
		{"keep_current", "", "ask", .64, 0},
		{"accept_incoming", "", "accept_incoming", .85, 0},
		{"ask", "", "ask", .9, 0},
	}
	vote := func(choice string, probability float64) Object {
		p := Object{"keep_current": 0., "accept_incoming": 0., "keep_both": 0., "ask": 0.}
		other := "ask"
		if choice == "ask" {
			other = "keep_current"
		}
		p[choice], p[other] = probability, 1-probability
		return Object{"type": "choice", "choice": choice, "confidence": probability, "probabilities": p}
	}
	hunks, swapped := []any{}, []any{}
	first, second := Object{}, Object{}
	for i, tc := range cases {
		base, current, incoming := fmt.Sprintf("base %d", i), fmt.Sprintf("current %d", i), fmt.Sprintf("incoming %d", i)
		hunks = append(hunks, Object{"base": base, "current": current, "incoming": incoming})
		first[fmt.Sprintf("conflict_%d", i)] = vote(tc.first, tc.firstVote)
		if tc.verify != "" {
			second[fmt.Sprintf("conflict_%d", len(swapped))] = vote(tc.verify, tc.secondVote)
			swapped = append(swapped, Object{"base": base, "current": incoming, "incoming": current})
		}
	}
	for _, outage := range []bool{false, true} {
		calls := 0
		var deadline time.Time
		r := &JevResolver{Enabled: true, APIKey: "test", Client: &http.Client{Transport: jevTransportFunc(func(req *http.Request) (*http.Response, error) {
			calls++
			when, ok := req.Context().Deadline()
			if !ok || (calls == 2 && when != deadline) {
				t.Fatal("provider calls must share a deadline")
			}
			deadline = when
			expected, answers := hunks, first
			if calls == 2 {
				if outage {
					return nil, errors.New("verification unavailable")
				}
				expected, answers = swapped, second
			}
			data, _ := io.ReadAll(req.Body)
			body, _ := decode(data)
			if calls > 2 || Canonical(field(field(body, "state"), "conflicts")) != Canonical(expected) {
				t.Fatal("wrong hunks or presentation order")
			}
			response := Object{"model": jevModel, "usage": Object{"input_tokens": 1, "output_tokens": 1}, "answers": answers}
			return &http.Response{StatusCode: 200, Body: io.NopCloser(strings.NewReader(string(jsonBytes(response))))}, nil
		})}}
		answers, err := r.OwnerDecisions().Resolve(t.Context(), Object{"conflicts": hunks})
		if calls != 2 || (err != nil) != outage || (outage && (answers != nil || !strings.Contains(err.Error(), "jev_network"))) {
			t.Fatalf("unexpected verification result: calls=%d answers=%v err=%v", calls, answers, err)
		}
		if !outage {
			for i, tc := range cases {
				if answers[i]["choice"] != tc.want || answers[i]["rawChoice"] != tc.first {
					t.Errorf("hunk %d: got %v, wanted %s", i, answers[i], tc.want)
				}
			}
		}
	}
}
