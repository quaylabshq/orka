package server

import "strings"

// A folder identity contains only the GitHub ID. It never supplies the public
// repository metadata used by cloning, artifact labels or access requests.
func (g *GitHub) identifyFolder(q *Queries, user, action string, raw any) any {
	remember := action == "remember-folder"
	request := action == "request-folder"
	name := strField(3, 140)
	fields := map[string]Field{"remote": name}
	if !request {
		fields["previousRemote"] = optional(name)
	}
	if remember {
		fields["expectedRemoteKey"] = contractField("digest")
		fields["expectedRevision"] = intField(0)
		fields["expectedRepositoryId"] = contractField("githubRepositoryId")
		fields["confirm"] = optional(boolField())
		fields["requestId"] = optional(strField(1, 20))
	}
	input := q.Parse(raw, githubSourceShape(fields))
	remote, previous := strings.ToLower(text(input["remote"])), strings.ToLower(text(input["previousRemote"]))
	if !q.Require(githubRecoveryRemote(remote) && (previous == "" || githubRecoveryRemote(previous)), 400, "Invalid GitHub repository") {
		return nil
	}

	before := g.source(q, user, input, remember)
	if !q.Require(before["merged_into_source_id"] == nil, 409, "This source was merged into another source") {
		return nil
	}
	pin, revision := text(before["remote_key"]), number(before["revision"])
	binding := object(before["repository"])
	if pin == "" || binding["id"] != nil {
		return Object{"state": "different"}
	}
	project, source := text(input["projectId"]), text(input["sourceId"])
	lookup := g.recoveryLookup(q, user)
	if q.err != nil {
		return nil
	}
	repo, unavailable := lookup(remote)
	if unavailable != nil {
		return unavailable
	}
	id := text(repo["id"])
	if remember && !q.Require(input["expectedRepositoryId"] == id, 409, "The GitHub repository changed. Check the folder again.") {
		return nil
	}
	key := githubCloneRemoteKey("https://github.com/" + remote + ".git")
	state := "confirm"
	switch {
	case binding["privateId"] != nil:
		if binding["privateId"] != id {
			return Object{"state": "different"}
		}
		state = "verified"
	case key == pin:
		state = "repairable"
	case previous != "" && githubCloneRemoteKey("https://github.com/"+previous+".git") == pin:
		old, failure := lookup(previous)
		switch {
		case failure != nil:
			// The current repository was verified. If its old address no longer
			// resolves, an owner can still confirm the new identity explicitly.
			if failure["reason"] == "retry" {
				return failure
			}
		case old["id"] != id:
			return Object{"state": "different"}
		default:
			state = "repairable"
		}
	}

	// Keep network calls outside the transaction. Recheck both the actor and
	// the exact source after acquiring the same lock used to edit sources.
	return g.tx(q, func(db *Queries) any {
		db.One("select id from orka.projects where id=$1 for update", project)
		current := g.source(db, user, input, remember)
		if !db.Require(current["merged_into_source_id"] == nil, 409, "This source was merged into another source") {
			return nil
		}
		currentBinding := object(current["repository"])
		currentRevision := number(current["revision"])
		verified := func(state string, revision int64, key string) Object {
			result := githubRecoveryResult(state, Object{"id": id, "fullName": repo["fullName"]}, revision, key)
			result["private"] = true
			return result
		}
		if remember && currentBinding["privateId"] == id && matchingRepairRevision(currentRevision, number(input["expectedRevision"])) &&
			(current["remote_key"] == input["expectedRemoteKey"] || (input["confirm"] == true && current["remote_key"] == key)) {
			return verified("verified", currentRevision, text(current["remote_key"]))
		}
		unchanged := current["remote_key"] == pin && currentRevision == revision && currentBinding["id"] == nil && currentBinding["privateId"] == binding["privateId"]
		if !db.Require(unchanged && (!remember || (input["expectedRemoteKey"] == pin && number(input["expectedRevision"]) == revision)), 409, "This source changed. Check the folder again.") {
			return nil
		}
		if !db.Require(activeRepositorySource(db, project, id, source) == nil, 409, "This repository is already connected to another source in this project") {
			return nil
		}
		if state == "verified" {
			return verified(state, revision, pin)
		}
		if request {
			// A teammate chooses to show the current repository to owners only.
			db.Exec("delete from orka.repository_events where project_id=$1 and source_id=$2 and actor=$3 and action='request-folder'", project, source, user)
			g.event(db, project, source, user, action, Object{"remote": repo["fullName"], "expectedRepositoryId": id, "expectedRemoteKey": pin, "expectedRevision": revision})
			return Object{"state": "requested"}
		}
		if !remember {
			if current["role"] != "owner" && key != pin {
				return verified("confirm", revision, pin)
			}
			return verified(state, revision, pin)
		}
		if requestID := text(input["requestId"]); requestID != "" {
			pending := pendingFolderRequests(db, project, user, requestID)
			if !db.Require(len(pending) == 1 && pending[0]["sourceId"] == source && pending[0]["expectedRepositoryId"] == id, 409, "This folder request is no longer current.") {
				return nil
			}
		}
		if state == "confirm" {
			if !db.Require(input["confirm"] == true, 409, "Confirm the repository before changing this source.") {
				return nil
			}
			db.Exec("update orka.project_sources set remote_key=$3 where project_id=$1 and id=$2", project, source, key)
			pin = key
		}
		db.Exec("insert into orka.source_repositories values($1,$2,$3,$4) on conflict(project_id,source_id) do update set repository=excluded.repository,revision=excluded.revision", project, source, Object{"privateId": id}, revision+1)
		db.Exec("delete from orka.repository_events where project_id=$1 and source_id=$2 and action='request-folder'", project, source)
		g.event(db, project, source, user, action, Object{"revision": revision + 1, "confirmed": state == "confirm"})
		return verified("verified", revision+1, pin)
	})
}

func (g *GitHub) folderRequests(q *Queries, user string, dismiss bool, raw any) any {
	fields := scopeShape(nil)
	if dismiss {
		fields["requestId"] = strField(1, 20)
	}
	input := q.Parse(raw, fields)
	project := text(input["projectId"])
	g.Store.member(q, user, project)
	if !q.Require(q.One("select 1 from orka.members where project_id=$1 and user_id=$2 and role='owner'", project, user) != nil, 403, "Only project owners can review folder connections") {
		return nil
	}
	if dismiss {
		return g.tx(q, func(db *Queries) any {
			db.One("select id from orka.projects where id=$1 for update", project)
			db.Exec(`delete from orka.repository_events e using orka.members m
			where e.project_id=$1 and e.id::text=$2 and e.action='request-folder'
				and m.project_id=e.project_id and m.user_id=$3 and m.role='owner'`, project, input["requestId"], user)
			return Object{"state": "dismissed"}
		})
	}
	return Object{"requests": pendingFolderRequests(q, project, user, "")}
}

func pendingFolderRequests(q *Queries, project, user, requestID string) []Object {
	return q.Rows(`select e.id::text as "requestId",e.source_id as "sourceId",e.actor as requester,p.display_name as "requesterName",
		e.details->>'remote' as remote,e.details->>'expectedRepositoryId' as "expectedRepositoryId",
		s.remote_key as "expectedRemoteKey",coalesce(r.revision,0) as "expectedRevision"
		from orka.repository_events e
		join orka.members m on m.project_id=e.project_id and m.user_id=e.actor
		join orka.members owner on owner.project_id=e.project_id and owner.user_id=$2 and owner.role='owner'
		left join orka.profiles p on p.user_id=e.actor
		join orka.project_sources s on s.project_id=e.project_id and s.id=e.source_id
		left join orka.source_repositories r on r.project_id=e.project_id and r.source_id=e.source_id
		where e.project_id=$1 and e.action='request-folder' and e.created_at>now()-interval '30 days'
			and ($3 = '' or e.id::text=$3) and s.removed_at is null and s.merged_into_source_id is null
			and s.remote_key=e.details->>'expectedRemoteKey' and coalesce(r.revision,0)=(e.details->>'expectedRevision')::bigint
			and not coalesce(r.repository ?| array['privateId','id'],false)
		order by e.id desc`, project, user, requestID)
}

// Requests are addressed to the current owner for the current membership.
// Keep other repository events when a member leaves or ownership changes.
func clearFolderRequests(q *Queries, project string, requester any) {
	q.Exec("delete from orka.repository_events where project_id=$1 and action='request-folder' and ($2::uuid is null or actor=$2)", project, requester)
}
