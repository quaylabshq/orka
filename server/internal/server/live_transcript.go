package server

import (
	"slices"
	"strings"
)

func (r *liveRoom) create(input Object, revision int64) {
	s, q := r.store, r.q
	sourceID := text(input["sourceResourceId"])
	if !q.Require(r.id != sourceID && s.resource(q, r.project, r.id) == nil, 409, "Choose a fresh live session ID") ||
		!s.requireActiveSource(q, r.project, input["sourceId"]) || !r.validConfiguration(input, input["control"]) {
		return
	}
	target := Object{"resourceId": r.id, "kind": "session", "source": input["source"], "owner": r.user,
		"liveSession": true, "logicalPath": text(input["source"]) + "/" + r.id, "title": input["title"], "sessionFormat": cloudTranscriptFormat, "deleted": false}
	if input["sourceId"] != nil {
		target["sourceId"] = input["sourceId"]
	}
	s.requireAccess(q, r.user, r.project, target, "publish", true)
	s.requireAccess(q, r.user, r.project, target, "publish", false)
	refs := stringsOf(input["contextSources"])
	if source := s.resource(q, r.project, sourceID); source != nil {
		if !q.Require(source["owner"] == r.user && source["kind"] == "session" && source["source"] == target["source"] &&
			source["sourceId"] == target["sourceId"] && !flag(source["deleted"]), 403, "Only the original session owner can share it live") {
			return
		}
		s.requireAccess(q, r.user, r.project, source, "publish", false)
		refs = append(refs, sourceID)
	}
	target["contextSources"] = unique(refs)
	s.sourcePermissions(q, r.user, r.project, target, nil, false)
	if q.Err() != nil {
		return
	}

	// An owner may have only one live generation of a local session, even
	// across projects. The unique index also fences simultaneous starts.
	q.Exec(`update orka.live_rooms set ended_at=updated_at+interval '60 seconds',partial=null,activity=''
		where owner_id=$1 and source_resource_id=$2 and ended_at is null and updated_at<=clock_timestamp()-interval '60 seconds'`, r.user, sourceID)
	if !q.Require(q.One("select 1 from orka.live_rooms where owner_id=$1 and source_resource_id=$2 and ended_at is null", r.user, sourceID) == nil, 409, "Session is already live") {
		return
	}

	messages := r.attributed(input)
	if !r.archive(target, nil, messages, revision) {
		return
	}
	n := q.Exec(`insert into orka.live_rooms(project_id,room_id,source_resource_id,owner_id,device_id,creation_hash,state,control,turn_id,collaborate,blocked,cursor,permission_mode,account_mode,activity,supports_images)
		values($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16) on conflict do nothing`, r.project, r.id, sourceID, r.user, input["deviceId"], Hash(input),
		input["state"], input["control"], input["turnId"], input["collaborate"], stringsOf(input["blocked"]), len(messages),
		text(input["permissionMode"]), text(input["accountMode"]), text(input["activity"]), flag(input["supportsImages"]))
	if q.Require(n == 1, 409, "Session is already live") {
		r.appendMessages(0, messages)
		r.saveTimeline(input)
	}
}

func (r *liveRoom) saveTimeline(input Object) {
	if t := input["timeline"]; t != nil {
		// Identical host echoes must not generate another invalidation.
		r.q.Exec(`insert into orka.live_timeline as t(project_id,room_id,payload) values($1,$2,$3)
            on conflict(project_id,room_id) do update set payload=excluded.payload
            where t.payload is distinct from excluded.payload`, r.project, r.id, t)
	}
}

func (r *liveRoom) publish(input Object, revision int64) Object {
	q := r.q
	before, cursor := number(input["cursor"]), number(r.row["cursor"])
	if !q.Require(before <= cursor, 409, "Missing earlier live messages") {
		return nil
	}
	// No change to the reviewed audience or provenance via an unattended
	// heartbeat. The host must restart sharing after a new context source.
	for _, ref := range stringsOf(input["contextSources"]) {
		if !q.Require(slices.Contains(stringsOf(r.resource["contextSources"]), ref), 409, "Review the new context before continuing") {
			return nil
		}
	}
	for _, ref := range stringsOf(r.resource["contextSources"]) {
		if !q.Require(r.store.canUseSource(q, r.user, r.project, r.resource, ref), 403, "Source context is unavailable") {
			return nil
		}
	}
	messages := r.attributed(input)
	if q.Err() != nil {
		return nil
	}
	if before < cursor {
		// A lost response can retry the exact acknowledged tail. Its old
		// turn and connectivity must never overwrite a newer heartbeat.
		if !q.Require(before+int64(len(messages)) == cursor && Hash(messages) == Hash(r.messages(before)), 409, "Live history changed") {
			return nil
		}
		return r.snapshot(false)
	}
	if len(messages) > 0 {
		if !q.Require(cursor+int64(len(messages)) <= 50000, 413, "Live session is full") {
			return nil
		}
		all := append(r.messages(0), messages...)
		if !r.archive(clone(r.resource), r.resource, all, revision) {
			return nil
		}
		r.appendMessages(cursor, messages)
		cursor += int64(len(messages))
	}
	q.Exec(`update orka.live_rooms set state=$3,control=$4,turn_id=$5,cursor=$6,partial=$7,updated_at=clock_timestamp(),
        permission_mode=coalesce($8,permission_mode),account_mode=coalesce($9,account_mode),activity=$10,supports_images=coalesce($11,supports_images),
		collaborate=collaborate and $4<>'watch' where project_id=$1 and room_id=$2`,
		r.project, r.id, input["state"], input["control"], input["turnId"], cursor, input["partial"],
		input["permissionMode"], input["accountMode"], text(input["activity"]), input["supportsImages"])
	if flag(r.row["supports_images"]) && input["supportsImages"] == false {
		q.Exec(`update orka.live_commands set status='expired', images='{}',revision=revision+1
            where project_id=$1 and room_id=$2 and status in ('queued','steering') and cardinality(images)>0`, r.project, r.id)
	}
	r.saveTimeline(input)
	r.reload()
	r.expireCommands()
	return r.snapshot(false)
}

func (r *liveRoom) messages(cursor int64) []Object {
	messages := []Object{}
	for _, row := range r.q.Rows("select message from orka.live_messages where project_id=$1 and room_id=$2 and position >= $3 order by position", r.project, r.id, cursor) {
		messages = append(messages, object(row["message"]))
	}
	return messages
}

func (r *liveRoom) appendMessages(cursor int64, messages []Object) {
	r.q.Exec(`insert into orka.live_messages(project_id,room_id,position,message)
		select $1,$2,$3::integer+idx-1,value from jsonb_array_elements($4::jsonb) with ordinality as m(value,idx)`,
		r.project, r.id, cursor, jsonBytes(messages))
}

// An ID never grants attribution on its own. The exact input must have been
// delivered or claimed by this generation, and may be recorded only once.
func (r *liveRoom) attributed(input Object) []Object {
	out := []Object{}
	seen := map[string]bool{}
	for _, raw := range array(input["messages"]) {
		message := clone(object(raw))
		if id := text(message["commandId"]); id != "" {
			id = strings.ToLower(id)
			message["commandId"] = id
			claim := r.q.One(`select author_id,author_name,prompt from orka.live_commands
				where project_id=$1 and room_id=$2 and id=$3 and status in ('claimed','sent','unknown')
				and not exists(select 1 from orka.live_messages where project_id=$1 and room_id=$2
				and message->>'commandId'=$3::uuid::text and position<$4)`, r.project, r.id, id, number(input["cursor"]))
			if !r.q.Require(!seen[id] && message["role"] == "user" && claim["prompt"] == message["text"], 409, "Prompt does not match the delivered message") {
				return nil
			}
			seen[id] = true
			message["authorId"], message["authorName"] = claim["author_id"], claim["author_name"]
		}
		out = append(out, message)
	}
	return out
}

// Use the ordinary team archive and latest-only blob retention. A successful
// publication is already readable after a crash. Only finalized messages and
// relative file paths belong in the compact transcript.
func (r *liveRoom) archive(resource, previous Object, messages []Object, revision int64) bool {
	q, s := r.q, r.store
	if !q.Require(len(jsonBytes(messages)) <= privateCloudMaxBytes, 413, "Live session is full") {
		return false
	}
	transcript := cloudTranscript{Format: cloudTranscriptFormat, Provider: text(resource["source"])}
	for _, message := range messages {
		content := text(message["text"])
		if !q.Require(!privateLiveBlock(content) && !strings.ContainsRune(content, 0), 400, "Invalid live message") {
			return false
		}
		if name := r.projectedName(message); name != "" {
			content = name + ": " + content
		}
		transcript.Turns = append(transcript.Turns, cloudTurn{Role: text(message["role"]), Text: content})
		transcript.Files = append(transcript.Files, stringsOf(message["files"])...)
	}
	transcript.Files = unique(transcript.Files)
	plain := jsonBytes(transcript)
	if !q.Require(len(plain) <= privateCloudMaxBytes, 413, "Live session is full") {
		return false
	}
	if _, err := validateCloudTranscript(plain, text(resource["title"])); err != nil {
		q.Check(requestError(err))
		return false
	}
	compressed, err := encodePrivateCloudContent(plain)
	if !q.Check(err) {
		return false
	}
	hash := s.putBlob(q, r.project, compressed)
	q.Exec(`insert into orka.blobs(project_id,hash,size) values($1,$2,$3)
		on conflict(project_id,hash) do update set created_at=now()`, r.project, hash, len(compressed))
	q.Exec("insert into orka.blob_uploads values($1,$2,$3) on conflict do nothing", r.project, hash, r.user)
	q.Exec("insert into orka.session_blob_candidates(project_id,hash,live_session) values($1,$2,true) on conflict(project_id,hash) do update set live_session=true", r.project, hash)
	resource["files"] = []Object{{"path": teamSessionFilePath, "hash": hash, "size": len(compressed), "executable": false}}
	resource["projectId"], resource["revision"], resource["updatedBy"], resource["updatedAt"] = r.project, revision, r.user, stamp()
	s.saveChange(q, r.user, Object{"projectId": r.project}, revision, previous, resource, []any{}, nil, nil)
	return q.Err() == nil
}
