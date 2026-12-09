package server

import (
	"bytes"
	"sort"
	"strings"
	"unicode/utf8"
)

type ChangeOptions struct {
	Preview, Review, Exact, LegacyReview bool
	memoryEdit                           memoryEditTime
	// A reviewed decision commits the selected bytes against the immutable original upload.
	Original Object
}

func (s *Store) beginChange(q *Queries, user string, input Object) (int64, Object, Object) {
	project := text(input["projectId"])
	locked := q.One("select revision from orka.projects where id=$1 for update", project)
	s.member(q, user, project)
	s.checkDevice(q, user, text(input["deviceId"]))
	prior := q.One(`select r.request_hash,r.payload,m.author as decision_author,m.request_hash as decision_hash,m.payload as decision
		from (select 1) guard left join orka.receipts r on r.project_id=$1 and r.author=$2 and r.id=$3
		left join orka.review_requests m on m.project_id=$1 and m.id=$3 and m.payload->>'decisionKind'=$4`, project, user, input["id"], memoryConflict)
	if prior["payload"] != nil {
		if !q.Require(!flag(field(prior["payload"], "sessionUploadCancelled")), 409, "Session upload request was cancelled") {
			return 0, nil, nil
		}
		if !q.Require(text(prior["request_hash"]) == Hash(input), 409, "Retry ID reused with different content") {
			return 0, nil, nil
		}
		receipt := clone(object(prior["payload"]))
		event := s.visibleEvent(q, user, project, object(receipt["event"]))
		if !q.Require(event != nil, 403, "Receipt access denied") {
			return 0, nil, nil
		}
		receipt["event"] = event
		if decision := object(prior["decision"]); heldMemoryReceipt(receipt) && passiveMemory(decision) {
			content := object(q.One("select content from orka.review_requests where project_id=$1 and id=$2", project, input["id"])["content"])
			// This receipt contains only the visible accepted version. Losing
			// access to a frozen alternative limits inspection, not replay.
			if s.requestReadable(q, user, project, decision, content) {
				s.inspectMemoryHold(q, project, decision, content)
			}
		}
		return number(locked["revision"]), receipt, nil
	}
	pending := object(prior["decision"])
	if pending != nil && !q.Require(prior["decision_author"] == user && prior["decision_hash"] == memoryRequestHash(input), 409, "Retry ID reused with different content") {
		return 0, nil, nil
	}
	return number(locked["revision"]) + 1, nil, pending
}

// Recover the immutable ACK without resending an old snapshot. Cancellation
// shares publication's project lock, so a delayed original cannot commit after
// the client has been told it is safe to replace the request with a fresh ID.
func (s *Store) reconcileSessionUpload(q *Queries, user string, input Object) Object {
	project := text(input["projectId"])
	q.One("select id from orka.projects where id=$1 for update", project)
	s.member(q, user, project)
	s.checkDevice(q, user, text(input["deviceId"]))
	prior := q.One("select payload from orka.receipts where project_id=$1 and author=$2 and id=$3", project, user, input["id"])
	if prior != nil {
		receipt := clone(object(prior["payload"]))
		if flag(receipt["sessionUploadCancelled"]) {
			return Object{"status": "cancelled"}
		}
		if !q.Require(field(field(receipt["event"], "resource"), "kind") == "session", 409, "Request is not a session upload") {
			return nil
		}
		event := s.visibleEvent(q, user, project, object(receipt["event"]))
		if !q.Require(event != nil, 403, "Receipt access denied") {
			return nil
		}
		receipt["event"] = event
		return Object{"status": "accepted", "receipt": receipt}
	}
	if !q.Require(q.One("select 1 from orka.review_requests where project_id=$1 and id=$2 and payload->>'decisionKind'=$3", project, input["id"], memoryConflict) == nil, 409, "Request is not a session upload") {
		return nil
	}
	tombstone := Object{"sessionUploadCancelled": true}
	q.Exec("insert into orka.receipts values($1,$2,$3,$4,$5)", project, user, input["id"], Hash(tombstone), tombstone)
	return Object{"status": "cancelled"}
}

func (s *Store) conflicts(q *Queries, project, id string) []any {
	result := []any{}
	for _, row := range q.Rows("select payload from orka.conflicts where project_id=$1 and resource_id=$2 and not resolved order by id", project, id) {
		result = append(result, row["payload"])
	}
	return result
}
func (s *Store) verifyFiles(q *Queries, project, user string, files []any) {
	for _, raw := range files {
		f := object(raw)
		uploaded := q.One("select 1 from orka.blob_uploads where project_id=$1 and hash=$2 and author=$3", project, f["hash"], user) != nil
		if !q.Require(uploaded || s.blobReadable(q, user, project, text(f["hash"])), 403, "Blob access denied") {
			return
		}
		row := q.One("select size from orka.blobs where project_id=$1 and hash=$2", project, f["hash"])
		if !q.Require(row != nil && number(row["size"]) == number(f["size"]), 400, "Upload and verify every blob before its manifest") {
			return
		}
	}
}
func (s *Store) saveChange(q *Queries, user string, input Object, revision int64, resource Object, conflicts []any, activity any, resolutions []any) Object {
	if !s.requireActiveSource(q, text(input["projectId"]), resource["sourceId"]) {
		return nil
	}
	resource = merge(resource, Object{"hash": Hash(Object{"files": resource["files"], "deleted": resource["deleted"]})})
	project := text(input["projectId"])
	q.Exec("insert into orka.resources values($1,$2,$3,$4) on conflict(project_id,id) do update set revision=excluded.revision,payload=excluded.payload", project, resource["resourceId"], resource["revision"], resource)
	s.saveSnapshot(q, project, resource)
	event := Object{"revision": revision, "resource": resource, "conflicts": conflicts, "activity": activity}
	if proof := object(resource["memorySource"]); !flag(resource[memoryTimeDerived]) && proof["resourceId"] != nil && number(proof["revision"]) > 0 {
		event["evidenceScore"], event["evidenceReason"] = 2, "verified_source_revision"
	}
	if len(resolutions) > 0 {
		event["memoryResolutions"] = resolutions
	}
	receipt := Object{"event": event, "conflict": len(conflicts) > 0}
	q.Exec("update orka.projects set revision=$2 where id=$1", project, revision)
	q.Exec("insert into orka.events values($1,$2,$3)", project, revision, event)
	if policyClass(resource) == "memory" {
		q.memoryChanges = append(q.memoryChanges, resource)
	}
	q.Exec("insert into orka.receipts values($1,$2,$3,$4,$5)", project, user, input["id"], Hash(input), receipt)
	return receipt
}
func fileMap(resource Object) map[string]Object {
	m := map[string]Object{}
	for _, raw := range array(resource["files"]) {
		f := object(raw)
		m[text(f["path"])] = f
	}
	return m
}
func (s *Store) mergeFiles(q *Queries, project string, base, current, incoming Object) []any {
	b, c, n := fileMap(base), fileMap(current), fileMap(incoming)
	paths := []string{}
	for _, files := range []map[string]Object{b, c, n} {
		for path := range files {
			paths = append(paths, path)
		}
	}
	paths = unique(paths)
	sort.Strings(paths)
	result := []any{}
	for _, path := range paths {
		old, now, next := b[path], c[path], n[path]
		if Canonical(next) == Canonical(old) {
			if now != nil {
				result = append(result, now)
			}
			continue
		}
		if next == nil {
			continue
		}
		merged := clone(next)
		if old != nil && now != nil && next["hash"] == old["hash"] {
			merged = merge(now, Object{"executable": next["executable"]})
		}
		if old != nil && now != nil && next["hash"] != old["hash"] && now["hash"] != old["hash"] && now["hash"] != next["hash"] {
			buffers := [][]byte{}
			valid := true
			for _, f := range []Object{old, now, next} {
				data := s.readBlob(q, project, text(f["hash"]))
				buffers = append(buffers, data)
				valid = valid && !bytes.ContainsRune(data, 0) && utf8.Valid(data)
			}
			if valid && q.err == nil {
				data := []byte(MergeText(strings.TrimPrefix(string(buffers[0]), "\ufeff"), strings.TrimPrefix(string(buffers[1]), "\ufeff"), strings.TrimPrefix(string(buffers[2]), "\ufeff")))
				hash := s.putBlob(q, project, data)
				q.Exec("insert into orka.blobs(project_id,hash,size) values($1,$2,$3) on conflict(project_id,hash) do update set created_at=now()", project, hash, len(data))
				merged = merge(next, Object{"hash": hash, "size": len(data)})
			}
		}
		if old != nil && now != nil && next["executable"] == old["executable"] {
			merged["executable"] = now["executable"]
		}
		result = append(result, merged)
	}
	return result
}
func (s *Store) change(q *Queries, user string, input Object, options ChangeOptions) Object {
	identity := input
	if options.Original != nil {
		identity = options.Original
	}
	revision, prior, previous := s.beginChange(q, user, identity)
	if prior != nil || q.err != nil {
		return prior
	}
	project := text(input["projectId"])
	incoming := clone(object(input["resource"]))
	delete(incoming, "memorySource") // Proof is computed at admission from the locked project.
	delete(incoming, memoryEditedAtField)
	delete(incoming, memoryTimeDerived)
	id := text(incoming["resourceId"])
	if !s.requireActiveSource(q, project, incoming["sourceId"]) {
		return nil
	}
	existing := s.resource(q, project, id)
	if existing == nil {
		if !q.Require(q.One("select 1 from orka.resources where project_id=$1 and payload->>'kind'=$2 and payload->>'logicalPath'=$3 and coalesce(payload->>'sourceId','')=$4", project, incoming["kind"], incoming["logicalPath"], text(incoming["sourceId"])) == nil, 409, "Resource path already exists; edit the accepted resource") {
			return nil
		}
		if !q.Require(q.One("select 1 from orka.env_sets where project_id=$1 and id=$2", project, id) == nil, 409, "Resource ID is already used by an ENV set") {
			return nil
		}
	}
	target := existing
	if target == nil {
		target = incoming
	}
	mode := "publish"
	if options.Preview || options.Review {
		mode = "suggest"
	}
	var access Object
	if options.LegacyReview {
		access = s.access(q, user, project, target)
	} else {
		access = s.requireAccess(q, user, project, target, mode, existing == nil)
	}
	p := s.projectAccess(q, project, user)
	if p["rolePolicies"] != nil && flag(incoming["deleted"]) && !q.Require(flag(p["owner"]) || text(p["role"]) == "admin" && text(access["mode"]) == "publish", 403, "Only the Owner or an Admin with write access can delete shared content") {
		return nil
	}
	s.verifyFiles(q, project, user, array(incoming["files"]))
	s.sourcePermissions(q, user, project, incoming, existing, options.Preview)
	var timeDerivedSource bool
	if !flag(incoming["deleted"]) && text(field(incoming["memory"], "mirrorOf")) != "" {
		source := s.memoryMirrorSource(q, user, project, existing, incoming)
		if source != nil && memoryFileHash(source) == memoryFileHash(incoming) {
			incoming["memorySource"] = Object{"resourceId": source["resourceId"], "revision": source["revision"]}
			timeDerivedSource = flag(source[memoryTimeDerived])
		} else if options.Exact {
			q.Require(false, 409, "The source of record changed; refresh the memory")
			return nil
		}
	}
	if !s.validateNativeSnapshot(q, project, incoming) {
		return nil
	}
	// A composed skill must come from a client that verified the package
	// against the current revision. Generic text merging can break its steps.
	exactVersion := text(existing["kind"]) == "skill" ||
		flag(incoming["deleted"]) && text(incoming["kind"]) != "session" ||
		flag(access["governed"]) && includes([]string{"instructions", "plan"}, policyClass(existing))
	if existing != nil && exactVersion && !q.Require(number(input["baseRevision"]) == number(existing["revision"]), 409, "Resource changed; refresh and review the exact version again") {
		return nil
	}
	if text(incoming["kind"]) == "plan" && !flag(incoming["deleted"]) {
		files := array(incoming["files"])
		data := s.readBlob(q, project, text(field(files[0], "hash")))
		if !q.Require(utf8.Valid(data) && !bytes.ContainsRune(data, 0), 400, "Plans must contain UTF-8 Markdown") {
			return nil
		}
	}
	current := s.resource(q, project, id)
	conflicts := s.conflicts(q, project, id)
	if current != nil && !q.Require(current["kind"] == incoming["kind"] && current["sourceId"] == incoming["sourceId"] && current["source"] == incoming["source"] && current["logicalPath"] == incoming["logicalPath"], 409, "Resource identity cannot change") {
		return nil
	}
	if current == nil && !q.Require(number(input["baseRevision"]) == 0, 409, "Unknown base revision") {
		return nil
	}
	s.checkSkillLinks(q, project, current, incoming)
	if q.err != nil {
		return nil
	}
	var base Object
	if current != nil {
		if number(input["baseRevision"]) == number(current["revision"]) {
			base = current
		} else if text(current["kind"]) == "session" {
			// Sessions are append-oriented snapshots. A stale edit is retained as
			// a conflict below; its previous transcript bytes are never merged.
			if !q.Require(number(input["baseRevision"]) == 0 || s.sessionRevisionKnown(q, project, id, number(input["baseRevision"])), 409, "Unknown base revision") {
				return nil
			}
		} else {
			base = object(q.One("select payload from orka.snapshots where project_id=$1 and resource_id=$2 and revision=$3", project, id, input["baseRevision"])["payload"])
			if !q.Require(base != nil || number(input["baseRevision"]) == 0, 409, "Unknown base revision") {
				return nil
			}
		}
	}
	owner := user
	if current != nil {
		owner = text(current["owner"])
	}
	revisionFields := Object{"projectId": project, "revision": revision, "owner": owner, "updatedBy": user, "updatedAt": stamp()}
	resource := merge(incoming, merge(revisionFields, Object{"hash": Hash(Object{"files": incoming["files"], "deleted": incoming["deleted"]})}))
	if text(current["kind"]) == "session" && user != text(current["owner"]) {
		if !q.Require(p["rolePolicies"] != nil && flag(incoming["deleted"]) && (len(array(incoming["files"])) == 0 || Hash(incoming["files"]) == Hash(current["files"])), 403, "Copy a teammate session before editing it") {
			return nil
		}
		if !q.Require(number(input["baseRevision"]) == number(current["revision"]), 409, "Session changed; review the current version before deleting it") {
			return nil
		}
		resource = merge(current, Object{"files": []any{}, "deleted": true, "hash": Hash(Object{"files": []any{}, "deleted": true}), "revision": revision, "updatedBy": user, "updatedAt": resource["updatedAt"]})
	}
	differs := current != nil && (Hash(current["files"]) != Hash(resource["files"]) || current["deleted"] != resource["deleted"])
	resolutions := []any{}
	var winnerTime int64
	if text(resource["kind"]) == "memory" && !flag(resource["deleted"]) && !options.Exact && !(flag(access["governed"]) && policyClass(resource) == "instructions") {
		read := func(r Object) string {
			if r == nil || flag(r["deleted"]) || len(array(r["files"])) == 0 {
				return ""
			}
			data := s.readBlob(q, project, text(field(array(r["files"])[0], "hash")))
			q.Require(!bytes.ContainsRune(data, 0) && utf8.Valid(data), 400, "Memory must contain UTF-8 text")
			return strings.TrimPrefix(string(data), "\ufeff")
		}
		original, accepted, proposed := read(base), read(current), read(resource)
		if q.err != nil {
			return nil
		}
		details := Object{"logicalPath": resource["logicalPath"], "title": resource["title"], "source": resource["source"], "baseRevision": input["baseRevision"], "currentRevision": number(current["revision"]), "incomingAuthor": user}
		if current != nil {
			details["currentAuthor"] = current["updatedBy"]
		}
		planner := ConsolidateMemory
		if policyClass(resource) == "memory" {
			planner = ConsolidateLearnedMemory
			details["sharedBaseKnown"] = base != nil
			if text(field(resource["memory"], "mirrorOf")) != "" {
				details["verifiedMirror"] = verifiedMemoryMirror{sourceID: text(field(resource["memorySource"], "resourceId")), revision: number(field(resource["memorySource"], "revision"))}
			}
			if passiveMemory(previous) {
				// The older owner-review path already retained both versions on disk.
				content := object(q.One("select content from orka.review_requests where project_id=$1 and id=$2", project, identity["id"])["content"])
				return s.acknowledgeMemoryHold(q, user, identity, current, s.inspectMemoryHold(q, project, previous, content))
			}
		}
		resolver := s.Resolver
		if jev, ok := resolver.(*JevResolver); ok && policyClass(resource) == "memory" {
			resolver = jev.OwnerDecisions()
		}
		merged, answers, err := planner(q.ctx, original, accepted, proposed, details, resolver)
		var keepCurrent bool
		if choice, ok := err.(*MemoryOwnerDecision); ok && policyClass(resource) == "memory" {
			if !options.Preview && !options.Review && !options.LegacyReview {
				merged, winnerTime, keepCurrent = options.memoryEdit.resolve(base, current, incoming, choice)
			}
			if winnerTime == 0 {
				return s.queueMemoryDecision(q, user, identity, p, base, current, resource, choice, options.Preview)
			}
			err = nil
		}
		if !q.Check(err) {
			return nil
		}
		if _, mirror := details["verifiedMirror"].(verifiedMemoryMirror); keepCurrent {
			resource = merge(s.keepMemoryVersion(q, project, base, current, resource, merged), revisionFields)
		} else if !mirror {
			resource = s.memoryVersion(q, project, base, current, resource, merged)
		}
		resolutions = answers
	} else if text(current["kind"]) == "session" && differs && (number(input["baseRevision"]) != number(current["revision"]) || len(conflicts) > 0) {
		candidate := Object{"id": input["id"], "resourceId": id, "author": user, "deviceId": input["deviceId"], "candidate": resource, "revision": revision}
		conflicts = append(conflicts, candidate)
		q.Exec("insert into orka.conflicts(id,project_id,resource_id,payload) values($1,$2,$3,$4)", input["id"], project, id, candidate)
		resource = merge(current, Object{"revision": revision})
	} else if current != nil && text(current["kind"]) != "session" && !flag(resource["deleted"]) && !flag(current["deleted"]) && number(input["baseRevision"]) != number(current["revision"]) {
		if base == nil {
			base = merge(current, Object{"files": []any{}})
		}
		resource["files"] = s.mergeFiles(q, project, base, current, resource)
		var size int64
		for _, raw := range array(resource["files"]) {
			size += number(field(raw, "size"))
		}
		if !q.Require(size <= 1000000, 413, "Merged resource exceeds size limit") {
			return nil
		}
	}
	if options.Preview {
		return Object{"event": Object{"revision": revision, "resource": resource, "conflicts": conflicts, "activity": nil, "memoryResolutions": resolutions}, "conflict": len(conflicts) > 0}
	}
	options.memoryEdit.record(resource, current, incoming, winnerTime)
	recordMemoryTimeProvenance(resource, current, identity, winnerTime != 0 || timeDerivedSource)
	return s.saveChange(q, user, identity, revision, resource, conflicts, nil, resolutions)
}
func (s *Store) resolve(q *Queries, user string, input Object) Object {
	revision, prior, _ := s.beginChange(q, user, input)
	if prior != nil || q.err != nil {
		return prior
	}
	project, id := text(input["projectId"]), text(input["resourceId"])
	current := s.resource(q, project, id)
	conflicts := s.conflicts(q, project, id)
	var candidate Object
	for _, raw := range conflicts {
		if field(raw, "id") == input["conflictId"] {
			candidate = object(raw)
		}
	}
	if !q.Require(current != nil && number(current["revision"]) == number(input["expectedRevision"]) && candidate != nil, 409, "Conflict changed; refresh before resolving") {
		return nil
	}
	s.requireAccess(q, user, project, current, "read", false)
	if text(input["action"]) != "copy" {
		s.requireAccess(q, user, project, current, "publish", false)
	} else {
		s.requireAccess(q, user, project, merge(current, Object{"resourceId": input["id"]}), "publish", true)
		selected := current
		if text(input["selected"]) == "candidate" {
			selected = object(candidate["candidate"])
		}
		if !q.Require(text(selected["owner"]) == user, 403, "Only the selected version owner can promote it to a copy") {
			return nil
		}
		if !s.validateNativeSnapshot(q, project, selected) {
			return nil
		}
		q.Exec("update orka.conflicts set resolved=true where id=$1", candidate["id"])
		copyID := text(input["id"])
		copy := merge(selected, Object{"resourceId": copyID, "logicalPath": sessionCopyPath(selected, copyID), "title": text(current["title"]) + " (copy)", "revision": revision, "owner": user, "updatedBy": user, "updatedAt": stamp()})
		remaining := []any{}
		for _, raw := range conflicts {
			if field(raw, "id") != candidate["id"] {
				remaining = append(remaining, raw)
			}
		}
		updated := merge(current, Object{"revision": revision})
		q.Exec("update orka.resources set revision=$3,payload=$4 where project_id=$1 and id=$2", project, id, revision, updated)
		s.saveSnapshot(q, project, updated)
		copy["contextSources"] = unique(append(stringsOf(copy["contextSources"]), id))
		s.sourcePermissions(q, user, project, copy, nil, false)
		receipt := s.saveChange(q, user, input, revision, copy, []any{}, Object{"id": input["id"], "type": "session_copied", "resourceId": id, "copyId": copyID, "author": user, "notifyOwner": current["owner"]}, nil)
		payload := merge(object(receipt["event"]), Object{"related": []any{Object{"resource": updated, "conflicts": remaining}}})
		q.Exec("update orka.events set payload=$3 where project_id=$1 and revision=$2", project, revision, payload)
		result := merge(receipt, Object{"event": payload})
		q.Exec("update orka.receipts set payload=$4 where project_id=$1 and author=$2 and id=$3", project, user, input["id"], result)
		return result
	}
	if !q.Require(text(current["owner"]) == user, 403, "Only the session owner can resolve its versions") {
		return nil
	}
	selected := object(candidate["candidate"])
	if text(input["selected"]) == "current" {
		selected = current
	}
	if !s.validateNativeSnapshot(q, project, selected) {
		return nil
	}
	q.Exec("update orka.conflicts set resolved=true where project_id=$1 and resource_id=$2", project, id)
	return s.saveChange(q, user, input, revision, merge(selected, Object{"revision": revision, "updatedBy": user, "updatedAt": stamp()}), []any{}, nil, nil)
}
func (s *Store) copySession(q *Queries, user string, input Object) Object {
	revision, prior, _ := s.beginChange(q, user, input)
	if prior != nil || q.err != nil {
		return prior
	}
	project, id := text(input["projectId"]), text(input["resourceId"])
	current := s.resource(q, project, id)
	if !q.Require(current != nil && text(current["kind"]) == "session" && !flag(current["deleted"]), 409, "Session unavailable") {
		return nil
	}
	s.requireAccess(q, user, project, current, "read", false)
	s.requireAccess(q, user, project, merge(current, Object{"resourceId": input["id"]}), "publish", true)
	source := current
	if snapshot := object(input["sourceSnapshot"]); snapshot != nil {
		if !q.Require(snapshot["resourceId"] == current["resourceId"] && snapshot["kind"] == "session" && snapshot["sourceId"] == current["sourceId"] && snapshot["source"] == current["source"] && snapshot["logicalPath"] == current["logicalPath"] && !flag(snapshot["deleted"]), 409, "Cached session identity changed") {
			return nil
		}
		if !q.Require(number(input["expectedRevision"]) == number(current["revision"]) || s.sessionRevisionKnown(q, project, id, number(input["expectedRevision"])), 409, "Cached session revision unavailable") {
			return nil
		}
		s.verifyFiles(q, project, user, array(snapshot["files"]))
		if q.err != nil {
			return nil
		}
		source = merge(current, snapshot)
	} else if !q.Require(number(current["revision"]) == number(input["expectedRevision"]), 409, "Cached session revision unavailable") {
		return nil
	}
	copyID := text(input["id"])
	resource := merge(source, Object{"resourceId": copyID, "logicalPath": sessionCopyPath(source, copyID), "title": text(source["title"]) + " (copy)", "revision": revision, "owner": user, "updatedBy": user, "updatedAt": stamp()})
	resource["contextSources"] = unique(append(stringsOf(resource["contextSources"]), id))
	s.sourcePermissions(q, user, project, resource, nil, false)
	if !s.validateNativeSnapshot(q, project, resource) {
		return nil
	}
	return s.saveChange(q, user, input, revision, resource, []any{}, Object{"id": input["id"], "type": "session_copied", "resourceId": id, "copyId": copyID, "author": user, "notifyOwner": current["owner"]}, nil)
}

func sessionCopyPath(source Object, id string) string {
	if nativeSnapshotSource(source["source"]) {
		return text(source["source"]) + "/" + id
	}
	return "copies/" + id
}

// saveSnapshot keeps revision history for documents, but a session's complete
// current transcript and lineage replace its earlier snapshot manifests.
func (s *Store) saveSnapshot(q *Queries, project string, resource Object) {
	if text(resource["kind"]) == "session" {
		q.Exec("delete from orka.snapshots where project_id=$1 and resource_id=$2", project, resource["resourceId"])
	}
	q.Exec("insert into orka.snapshots values($1,$2,$3,$4) on conflict do nothing", project, resource["resourceId"], resource["revision"], resource)
}

// Events are lightweight proof that a stale session revision existed. They do
// not require retaining the transcript bytes of that revision.
func (s *Store) sessionRevisionKnown(q *Queries, project, id string, revision int64) bool {
	return q.One(`select 1 from orka.events where project_id=$1 and revision=$3 and
		(payload->'resource'->>'resourceId'=$2 or payload->'related' @> $4::jsonb)`,
		project, id, revision, string(jsonBytes([]any{Object{"resource": Object{"resourceId": id}}}))) != nil
}
