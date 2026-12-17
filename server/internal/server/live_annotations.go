package server

import (
	"slices"
	"strings"
)

func (r *liveRoom) canNote() bool {
	return !r.ended() && r.mode(r.user) == "publish"
}

func (r *liveRoom) annotations() ([]Object, []Object) {
	notes, evidence := []Object{}, []Object{}
	rows := r.q.Rows(`select payload,kind,created_at from orka.live_annotations
		where project_id=$1 and room_id=$2 order by created_at,id`, r.project, r.id)
	for _, row := range rows {
		entry := object(row["payload"])
		if row["kind"] == "note" {
			entry["createdAt"] = row["created_at"]
			notes = append(notes, entry)
		} else {
			evidence = append(evidence, entry)
		}
	}
	return notes, evidence
}

// The room lock serializes retries and the per-room limits. No path is ever
// opened on behalf of a viewer. Only the host can supply a reviewed excerpt.
func (r *liveRoom) annotate(action string, input Object) Object {
	q := r.q
	if action == "note" && !q.Require(r.canNote(), 403, "Live notes unavailable") {
		return nil
	}
	ok := Object{"ok": true}
	existing := q.One("select author_id,input_hash from orka.live_annotations where project_id=$1 and room_id=$2 and id=$3", r.project, r.id, input["id"])
	if existing != nil {
		q.Require(existing["author_id"] == r.user && existing["input_hash"] == Hash(input), 409, "Live annotation ID is already in use")
		return ok
	}
	message := q.One("select message from orka.live_messages where project_id=$1 and room_id=$2 and position=$3", r.project, r.id, input["position"])
	if !q.Require(message != nil, 409, "Select a finalized message") {
		return nil
	}
	kind, limit := "note", int64(128)
	entry := Object{"id": input["id"], "position": input["position"], "text": input["text"]}
	if action == "evidence" {
		path := text(input["path"])
		if !q.Require(len(text(input["text"])) <= 16*1024, 413, "Reviewed source is too large") ||
			!q.Require(safePath(path, false) && !isEnvPath(path) && !strings.Contains(path, ":") &&
				slices.Contains(stringsOf(field(message["message"], "files")), path), 400, "Select a referenced project file") {
			return nil
		}
		kind, limit = text(input["kind"]), 64
		for _, key := range []string{"path", "revision", "kind", "line"} {
			entry[key] = input[key]
		}
	} else {
		entry["authorId"] = r.user
		entry["authorName"] = q.One("select coalesce((select display_name from orka.profiles where user_id=$1),'Member '||left($1::uuid::text,8)) as name", r.user)["name"]
	}
	n := q.One("select count(*) as total from orka.live_annotations where project_id=$1 and room_id=$2 and (kind='note')=$3", r.project, r.id, kind == "note")
	if !q.Require(number(n["total"]) < limit, 429, "Live annotation limit reached") {
		return nil
	}
	q.Exec(`insert into orka.live_annotations(project_id,room_id,id,position,kind,author_id,input_hash,payload)
		values($1,$2,$3,$4,$5,$6,$7,$8)`, r.project, r.id, input["id"], input["position"], kind, r.user, Hash(input), entry)
	return ok
}
