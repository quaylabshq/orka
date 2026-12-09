package server

import (
	"reflect"
	"strings"
	"testing"
)

func readNativeTestSession(t *testing.T, source string, records []string) ([]SessionMessage, error) {
	t.Helper()
	const project = "12345678-1234-4123-8123-123456789012"
	data := []byte(strings.Join(records, "\n") + "\n")
	store := &Store{Blobs: &Blobs{Root: t.TempDir()}}
	hash, err := store.Blobs.Put(project, data)
	if err != nil {
		t.Fatal(err)
	}
	q := &Queries{}
	got := store.readSession(q, Object{"kind": "session", "source": source, "projectId": project,
		"files": []Object{{"path": "session.jsonl", "hash": hash, "size": len(data)}}})
	return got, q.Err()
}

func checkNativeTestSession(t *testing.T, source string, records []string, want []SessionMessage) {
	t.Helper()
	got, err := readNativeTestSession(t, source, records)
	if want == nil {
		if e, ok := err.(*HTTPError); !ok || e.Status != 422 || got != nil {
			t.Fatalf("invalid history accepted: %v, %v", got, err)
		}
	} else if err != nil || !reflect.DeepEqual(got, want) {
		t.Fatalf("got %v, %v; want %v", got, err, want)
	}
}

func TestReadOpenCodeSessionShowsPromptsAndReplies(t *testing.T) {
	const header = `{"type":"opencode.session","version":1,"id":"ses_dfae584a6ffeeEcWZiZ8nx1utc","cwd":"/project","info":{"id":"ses_dfae584a6ffeeEcWZiZ8nx1utc","title":"Fix","location":{"directory":"/project"}}}`
	const prompt = `{"type":"opencode.message","message":{"id":"msg_1","type":"user","text":"Start here","time":{"created":1}}}`
	const reply = `{"type":"opencode.message","message":{"id":"msg_2","type":"assistant","content":[{"type":"reasoning","text":"not shown"},{"type":"text","text":"First"},{"type":"tool","name":"read","state":{"status":"completed"}},{"type":"text","text":"Second"}]}}`
	const synthetic = `{"type":"opencode.message","message":{"id":"msg_3","type":"synthetic","text":"not shown"}}`
	const system = `{"type":"opencode.message","message":{"id":"msg_4","type":"system","text":"not shown"}}`
	const idle = `{"type":"opencode.message","message":{"id":"msg_5","type":"idle","outcome":"succeeded"}}`

	for _, tc := range []struct {
		name    string
		records []string
		want    []SessionMessage
	}{
		{"conversation", []string{header, synthetic, prompt, reply, system, idle}, []SessionMessage{{"user", "Start here"}, {"assistant", "First\n\nSecond"}}},
		{"header only", []string{header}, []SessionMessage{}},
		{"unknown version", []string{strings.Replace(header, `"version":1`, `"version":2`, 1), prompt}, nil},
		{"invalid session id", []string{strings.ReplaceAll(header, "ses_dfae584a6ffeeEcWZiZ8nx1utc", "../x"), prompt}, nil},
		{"relative directory", []string{strings.ReplaceAll(header, `"/project"`, `"project"`), prompt}, nil},
		{"noncanonical directory", []string{strings.ReplaceAll(header, `"/project"`, `"/project/.."`), prompt}, nil},
		{"info for another session", []string{strings.Replace(header, `"info":{"id":"ses_dfae584a6ffeeEcWZiZ8nx1utc"`, `"info":{"id":"ses_other"`, 1), prompt}, nil},
		{"info in another directory", []string{strings.Replace(header, `"location":{"directory":"/project"}`, `"location":{"directory":"/other"}`, 1), prompt}, nil},
		{"pi header", []string{strings.Replace(header, `"opencode.session"`, `"session"`, 1), prompt}, nil},
		{"missing header", []string{prompt}, nil},
		{"invalid user text", []string{header, strings.Replace(prompt, `"Start here"`, "42", 1)}, nil},
		{"invalid assistant content", []string{header, `{"type":"opencode.message","message":{"id":"msg_2","type":"assistant","content":false}}`}, nil},
		{"duplicate message", []string{header, prompt, prompt}, nil},
		{"message without type", []string{header, `{"type":"opencode.message","message":{"id":"msg_9"}}`}, nil},
		{"unknown record", []string{header, `{"type":"message","message":{"id":"msg_9","type":"user"}}`}, nil},
		{"invalid record", []string{header, "null"}, nil},
		{"unpaired surrogate", []string{header, strings.Replace(prompt, "Start here", `\ud83d`, 1)}, nil},
	} {
		t.Run(tc.name, func(t *testing.T) { checkNativeTestSession(t, "opencode", tc.records, tc.want) })
	}
}

func TestReadAntigravityConversationShowsInputsAndReplies(t *testing.T) {
	const header = `{"type":"antigravity.conversation","version":1,"id":"aaa64c4e-2924-4033-a771-ed85a1914824","cwd":"/project","surface":"app","title":"Locator"}`
	const prompt = `{"type":"antigravity.step","index":0,"stepType":14,"role":"user","text":"Build it"}`
	const tool = `{"type":"antigravity.step","index":3,"stepType":8,"role":"tool","tool":{"name":"view_file","arguments":"{}"}}`
	const reply = `{"type":"antigravity.step","index":4,"stepType":15,"role":"assistant","text":"Done","thinking":"not shown"}`

	for _, tc := range []struct {
		name    string
		records []string
		want    []SessionMessage
	}{
		{"conversation", []string{header, prompt, tool, reply}, []SessionMessage{{"user", "Build it"}, {"assistant", "Done"}}},
		{"cli surface", []string{strings.Replace(header, `"app"`, `"cli"`, 1), prompt}, []SessionMessage{{"user", "Build it"}}},
		{"unknown surface", []string{strings.Replace(header, `"app"`, `"web"`, 1), prompt}, nil},
		{"unknown version", []string{strings.Replace(header, `"version":1`, `"version":2`, 1), prompt}, nil},
		{"invalid id", []string{strings.Replace(header, "aaa64c4e-2924-4033-a771-ed85a1914824", "x", 1), prompt}, nil},
		{"relative workspace", []string{strings.Replace(header, `"/project"`, `"project"`, 1), prompt}, nil},
		{"pi header", []string{strings.Replace(header, `"antigravity.conversation"`, `"session"`, 1), prompt}, nil},
		{"missing header", []string{prompt}, nil},
		{"invalid user text", []string{header, strings.Replace(prompt, `"Build it"`, "42", 1)}, nil},
		{"repeated step", []string{header, prompt, prompt}, nil},
		{"steps out of order", []string{header, reply, prompt}, nil},
		{"fractional step", []string{header, strings.Replace(prompt, `"index":0`, `"index":0.5`, 1)}, nil},
		{"unknown role", []string{header, strings.Replace(prompt, `"user"`, `"system"`, 1)}, nil},
	} {
		t.Run(tc.name, func(t *testing.T) { checkNativeTestSession(t, "antigravity", tc.records, tc.want) })
	}
}

func TestNativeSnapshotCopiesUseTheirSourcePath(t *testing.T) {
	const id = "12345678-1234-4123-8123-123456789012"
	for source, want := range map[string]string{"pi": "pi/" + id, "opencode": "opencode/" + id, "antigravity": "antigravity/" + id, "claude": "copies/" + id, "codex": "copies/" + id} {
		if got := sessionCopyPath(Object{"source": source}, id); got != want {
			t.Fatalf("%s copy path = %q, want %q", source, got, want)
		}
	}
	if !validNativeSnapshotPath("pi", "copies/"+id, id) || validNativeSnapshotPath("opencode", "copies/"+id, id) || validNativeSnapshotPath("antigravity", "pi/x", id) {
		t.Fatal("native snapshot paths are not scoped to their source")
	}
}
