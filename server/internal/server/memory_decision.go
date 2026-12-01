package server

// Held memory uploads reuse governance blob retention, the project lock and immutable upload receipts.
const memoryConflict = "memory_conflict"

func memoryRequestHash(input Object) string {
	return Hash(Object{"projectId": input["projectId"], "change": input})
}

// Stored pending/stale rows from the owner-review release become passive on upgrade.
func passiveMemory(request Object) bool {
	return request["decisionKind"] == memoryConflict && includes([]string{"pending", "stale", "held", "reconciled"}, text(request["status"]))
}

func heldSummary(request Object) Object {
	return merge(request, Object{"status": "rejected", "retained": true, "canReview": false, "unread": false})
}

func heldMemoryReceipt(receipt any) bool {
	return field(field(receipt, "memoryDecision"), "status") == "held"
}

// Old clients can retire the immutable upload using the existing no-publication ACK.
func compatibleMemoryReceipt(receipt Object, version string) Object {
	if heldMemoryReceipt(receipt) && version != "2" {
		return merge(receipt, Object{"memoryDecision": merge(object(receipt["memoryDecision"]), Object{"status": "rejected", "retained": true})})
	}
	return receipt
}

func (s *Store) acknowledgeMemoryHold(q *Queries, user string, input, current Object) Object {
	receipt := Object{"conflict": false, "event": Object{"revision": current["revision"], "resource": current, "activity": nil, "conflicts": []any{}}, "memoryDecision": Object{"requestId": input["id"], "status": "held", "withholdContext": s.hasMemoryHold(q, text(input["projectId"]), text(current["resourceId"]))}}
	q.Exec("insert into orka.receipts values($1,$2,$3,$4,$5)", input["projectId"], user, input["id"], Hash(input), receipt)
	return receipt
}

func (s *Store) memoryVersion(q *Queries, project string, base, current, resource Object, body string) Object {
	data := []byte(body)
	if !q.Require(len(data) <= 1000000, 413, "Merged resource exceeds size limit") {
		return nil
	}
	hash := s.putBlob(q, project, data)
	q.Exec("insert into orka.blobs(project_id,hash,size) values($1,$2,$3) on conflict(project_id,hash) do update set created_at=now()", project, hash, len(data))
	first := object(array(resource["files"])[0])
	executable := first["executable"]
	currentFiles, baseFiles := array(current["files"]), array(base["files"])
	if len(currentFiles) > 0 && len(baseFiles) > 0 && field(baseFiles[0], "executable") == executable {
		executable = field(currentFiles[0], "executable")
	}
	return merge(resource, Object{"files": []any{merge(first, Object{"hash": hash, "size": len(data), "executable": executable})}})
}

func (s *Store) queueMemoryDecision(q *Queries, user string, input, policy, base, current, proposed Object, choice *MemoryOwnerDecision, suggest bool) Object {
	project := text(input["projectId"])
	keep, take := resourceInputOnly(current), resourceInputOnly(proposed)
	var sourceRevision any
	if mirror := text(field(proposed["memory"], "mirrorOf")); mirror != "" {
		// Bindings concern entire exact source bytes, including a possible UTF-8 BOM.
		sourceRevision = s.resource(q, project, mirror)["revision"]
	} else {
		if !flag(current["deleted"]) || choice.CurrentText != "" {
			template := current
			if flag(current["deleted"]) {
				template = proposed
			}
			keep = resourceInputOnly(s.memoryVersion(q, project, base, current, template, choice.CurrentText))
			if Hash(keep["files"]) != Hash(current["files"]) && proposed["contextSources"] != nil {
				keep["contextSources"] = proposed["contextSources"]
			}
		}
		take = resourceInputOnly(s.memoryVersion(q, project, base, current, proposed, choice.ProposedText))
	}
	if q.err != nil {
		return nil
	}
	content := Object{"change": input, "resource": take, "keepResource": keep, "suggestion": suggest, "sourceRevision": sourceRevision}
	preview := Hash(Object{"baseRevision": current["revision"], "policyRevision": policy["policyRevision"], "keep": keep, "take": take})
	request := Object{"id": input["id"], "projectId": project, "author": user, "type": "change", "decisionKind": memoryConflict,
		"resourceId": proposed["resourceId"], "title": proposed["title"], "status": "held", "baseRevision": current["revision"],
		"policyRevision": policy["policyRevision"], "previewHash": preview, "createdAt": stamp()}
	inserted := q.One(`insert into orka.review_requests values($1,$2,$3,$4,$5,$6)
		on conflict(project_id,id) do update set payload=excluded.payload,content=excluded.content
		where orka.review_requests.author=excluded.author and orka.review_requests.request_hash=excluded.request_hash
		and orka.review_requests.payload->>'decisionKind'='memory_conflict' and orka.review_requests.payload->>'status' in ('pending','stale')
		returning id`, project, input["id"], user, memoryRequestHash(input), request, content)
	if !q.Require(inserted != nil, 409, "Retry ID reused with different content") {
		return nil
	}
	return s.acknowledgeMemoryHold(q, user, input, current)
}

func (s *Store) memoryDecisionText(q *Queries, project string, r Object) string {
	if flag(r["deleted"]) {
		return ""
	}
	file := object(array(r["files"])[0])
	return string(s.readBlob(q, project, text(file["hash"])))
}

// Only unreconciled disputes suppress agent context. Both versions remain
// available under the existing request-detail ACL and history retention rules.
const openMemoryHold = "payload->>'decisionKind'='memory_conflict' and payload->>'status' in ('pending','stale','held')"

// Suggestions cannot suppress an accepted memory. A former publisher's retained
// upload must also stop affecting readers if their access has since been revoked.
func (s *Store) disputedMemoryIDs(q *Queries, project string) []string {
	ids := []string{}
	rows := q.Rows("select author,payload,content from orka.review_requests where project_id=$1 and "+openMemoryHold+
		" and coalesce(content->>'suggestion','false')='false' order by payload->>'resourceId'", project)
	for _, row := range rows {
		request := object(row["payload"])
		id, user := text(request["resourceId"]), text(row["author"])
		if len(ids) > 0 && ids[len(ids)-1] == id {
			continue
		}
		if q.One("select 1 from orka.members where project_id=$1 and user_id=$2", project, user) == nil {
			continue
		}
		if s.access(q, user, project, s.resource(q, project, id))["mode"] == "publish" && s.requestReadable(q, user, project, request, object(field(row["content"], "resource"))) {
			ids = append(ids, id)
		}
	}
	return ids
}

func (s *Store) contextHoldIDs(q *Queries, project string) []string {
	roots := s.disputedMemoryIDs(q, project)
	if len(roots) == 0 {
		return roots
	}
	// A derived note may repeat the disputed value. Suppress its descendants
	// until provenance is restored, including paths through intermediate resources.
	rows := q.Rows(`with recursive suppressed(id) as (
		select unnest($2::text[])
		union select r.id::text from orka.resources r join suppressed p on r.payload->'contextSources' ? p.id where r.project_id=$1
	) select id from suppressed order by id`, project, roots)
	ids := make([]string, 0, len(rows))
	for _, row := range rows {
		ids = append(ids, text(row["id"]))
	}
	return ids
}
func (s *Store) heldMemoryIDs(q *Queries, user, project string) []string {
	ids := []string{}
	for _, id := range s.contextHoldIDs(q, project) {
		if s.canRead(q, user, project, id) {
			ids = append(ids, id)
		}
	}
	return ids
}

func (s *Store) hasMemoryHold(q *Queries, project, id string) bool {
	return includes(s.contextHoldIDs(q, project), id)
}

// Revisit only records for this accepted target or its explicitly bound mirrors.
// A matching source revision authorizes the held bytes; a different timestamp,
// lineage-free edit, or delayed provider response cannot trigger publication.
func (s *Store) reconcileMemoryHolds(q *Queries, accepted Object) {
	project, resource := text(accepted["projectId"]), text(accepted["resourceId"])
	hash := memoryFileHash(accepted)
	if hash == "" {
		return
	}
	for _, row := range q.Rows("select id,author,payload,content from orka.review_requests where project_id=$1 and "+openMemoryHold+" and (payload->>'resourceId'=$2 or content->'resource'->'memory'->>'mirrorOf'=$2) order by (payload->>'resourceId'=$2) desc,id for update", project, resource) {
		request, content := object(row["payload"]), object(row["content"])
		input, proposal := object(content["change"]), object(content["resource"])
		target := s.resource(q, project, text(request["resourceId"]))
		matchedProposal := memoryFileHash(proposal) == hash
		outcome := "proposal"
		if target["resourceId"] == resource && (!matchedProposal || number(target["revision"]) != number(accepted["revision"]) || memoryFileHash(target) != hash || text(field(target["memory"], "scope")) != text(field(proposal["memory"], "scope"))) {
			continue
		}
		sourceRevision := accepted["revision"]
		if target["resourceId"] != resource {
			user := text(row["author"])
			// A suggestion can never gain publication rights through delayed reconciliation.
			if q.One("select 1 from orka.members where project_id=$1 and user_id=$2", project, user) == nil || flag(content["suggestion"]) || flag(target["deleted"]) || text(field(target["memory"], "mirrorOf")) != resource || !s.requestReadable(q, user, project, request, proposal) {
				continue
			}
			source := s.memoryMirrorSource(q, user, project, target, proposal)
			if source == nil || memoryFileHash(source) != hash || number(request["baseRevision"]) != number(target["revision"]) || number(source["revision"]) <= number(content["sourceRevision"]) {
				continue
			}
			sourceRevision = source["revision"]
			if !matchedProposal {
				if memoryFileHash(object(content["keepResource"])) != hash || memoryFileHash(target) != hash || s.access(q, user, project, target)["mode"] != "publish" {
					continue
				}
				outcome = "current"
			} else {
				// Keep the original receipt and historical variants immutable. Publish only
				// the proved file content, retaining the target's latest metadata and access.
				update := resourceInputOnly(target)
				files := array(update["files"])
				if len(files) != 1 {
					continue
				}
				file := object(files[0])
				provedFile := object(array(proposal["files"])[0])
				update["files"] = []any{merge(file, Object{"hash": hash, "size": provedFile["size"]})}
				update["contextSources"] = unique(append(stringsOf(update["contextSources"]), stringsOf(proposal["contextSources"])...))
				change := merge(input, Object{"id": newID(), "baseRevision": target["revision"], "resource": update})
				if !s.applyProvedMemory(q, user, change) {
					continue
				}
			}
		}
		q.Exec("update orka.review_requests set payload=payload || $3::jsonb where project_id=$1 and id=$2", project, row["id"], Object{"status": "reconciled", "resolvedByResource": resource, "resolvedByRevision": sourceRevision, "resolvedAlternative": outcome})
	}
}

// Permission, device and size limits can change while a variant is retained.
// A failed replay must leave the new authoritative source independently writable.
func (s *Store) applyProvedMemory(q *Queries, user string, change Object) bool {
	q.Exec("savepoint proved_memory")
	if q.err != nil {
		return false
	}
	attempt := &Queries{ctx: q.ctx, db: q.db}
	s.change(attempt, user, change, ChangeOptions{Exact: true})
	if attempt.err != nil {
		q.Exec("rollback to savepoint proved_memory")
		q.Exec("release savepoint proved_memory")
		// A storage or transaction failure must retry the whole source operation
		// so the source-change trigger is not lost.
		if reason, ok := attempt.err.(*HTTPError); !ok || reason.Status >= 500 {
			q.Check(attempt.err)
		}
		return false
	}
	q.Exec("release savepoint proved_memory")
	q.memoryChanges = append(q.memoryChanges, attempt.memoryChanges...)
	return q.err == nil
}
