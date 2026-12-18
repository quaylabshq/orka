package server

const liveCommandFields = `id,author_id as "authorId",author_name as "authorName",prompt as text,revision,status,
	due_at as "dueAt",turn_id as "turnId", case when status in ('queued','steering','claimed','unknown') then images end as images`

func (r *liveRoom) snapshot(includeMembers bool) Object {
	// Keep in-flight work and recent outcomes. The saved transcript contains
	// delivered turns, never pending drafts, withdrawn prompts or partials.
	commands := r.q.Rows(`select `+liveCommandFields+` from orka.live_commands c
		where project_id=$1 and room_id=$2 and (status in ('queued','steering','claimed','unknown')
		or id in (select id from orka.live_commands where project_id=$1 and room_id=$2
			and status not in ('queued','steering','claimed','unknown') order by position desc limit 32))
		order by coalesce(sort_key,position)`, r.project, r.id)
	for _, command := range commands {
		if len(array(command["images"])) == 0 {
			delete(command, "images")
		}
	}
	r.resolveNames(commands)
	return Object{"room": r.view(includeMembers), "commands": commands, "cursor": r.row["cursor"],
		"serverTime": r.q.One("select clock_timestamp() as t")["t"]}
}

// A healthy host can keep an owner-away veto running. Once continuity breaks,
// a steer never becomes an ordinary prompt and a claim is never redelivered.
func (r *liveRoom) expireCommands() {
	q := r.q
	if !r.online() {
		q.Exec(`update orka.live_commands set status='unknown',revision=revision+1
			where project_id=$1 and room_id=$2 and status='claimed'`, r.project, r.id)
	}
	q.Exec(`update orka.live_commands set status='expired',images='{}',revision=revision+1
		where project_id=$1 and room_id=$2 and status='steering' and
			(not $3 or turn_id is distinct from $4)`, r.project, r.id,
		r.online() && r.row["state"] == "working", r.row["turn_id"])
	for _, row := range q.Rows("select distinct author_id from orka.live_commands where project_id=$1 and room_id=$2 and status in ('queued','steering')", r.project, r.id) {
		if r.ended() || !r.hostReady() || r.row["control"] == "watch" || !r.writer(text(row["author_id"])) {
			q.Exec(`update orka.live_commands set status='expired',images='{}',revision=revision+1
				where project_id=$1 and room_id=$2 and author_id=$3 and status in ('queued','steering')`, r.project, r.id, row["author_id"])
		}
	}
}

func (r *liveRoom) command(action string, in Object) Object {
	q := r.q
	id := text(in["id"])
	current := q.One(`select `+liveCommandFields+`,initial_hash from orka.live_commands where project_id=$1 and room_id=$2 and id=$3`, r.project, r.id, id)
	ok := Object{"ok": true}
	owner := r.row["owner_id"] == r.user
	if action == "receipt" {
		if !q.Require(current != nil, 404, "No such live prompt") {
			return nil
		}
		if current["status"] == in["status"] {
			return ok
		}
		if !q.Require(current["status"] == "claimed" || current["status"] == "unknown", 409, "Prompt is no longer in flight") {
			return nil
		}
		q.Exec(`update orka.live_commands set status=$4,revision=revision+1,
            images=case when $4='failed' then '{}' else images end
            where project_id=$1 and room_id=$2 and id=$3`, r.project, r.id, id, in["status"])
		// Wait for an observed idle heartbeat before sending a second input.
		if current["turnId"] == nil && in["status"] == "sent" {
			q.Exec("update orka.live_rooms set state='working',turn_id=null where project_id=$1 and room_id=$2 and state='idle'", r.project, r.id)
		}
		return ok
	}
	if action != "cancel" && !q.Require(r.canPrompt(r.user), 403, "Live input unavailable") {
		return nil
	}
	if action == "queue" {
		if current != nil {
			q.Require(current["authorId"] == r.user && current["initial_hash"] == Hash(in), 409, "Prompt ID is already in use")
			return ok
		}
		counts := q.One(`select count(*) as total,count(*) filter(where status in ('queued','steering')) as pending
			from orka.live_commands where project_id=$1 and room_id=$2`, r.project, r.id)
		if !q.Require(number(counts["pending"]) < 64 && number(counts["total"]) < 50000, 429, "Live queue is full") {
			return nil
		}
		images := stringsOf(in["images"])
		if !r.allowImages(id, images) {
			return nil
		}
		q.Exec(`insert into orka.live_commands(project_id,room_id,id,author_id,author_name,prompt,initial_hash,images)
			values($1,$2,$3,$4,$5,$6,$7,$8)`,
			r.project, r.id, id, r.user, r.authorName(r.user), in["text"], Hash(in), images)
		// A keyboard steer is one transaction. A changed turn or competing
		// steer must roll back the insert as well as the promotion.
		if in["turnId"] != nil {
			return r.steer(id, in["turnId"], owner)
		}
		return ok
	}
	if !q.Require(current != nil, 404, "No such live prompt") ||
		!q.Require(current["authorId"] == r.user || (owner && action != "edit"), 403, "Only the author can change this prompt") ||
		!q.Require(number(current["revision"]) == number(in["revision"]) && (current["status"] == "queued" || current["status"] == "steering"), 409, "Prompt changed or already sent") {
		return nil
	}
	switch action {
	case "reorder":
		// The room lock serializes these swaps with claims and cancellations.
		order := "< $4 order by coalesce(sort_key,position) desc"
		if in["direction"] == "down" {
			order = "> $4 order by coalesce(sort_key,position)"
		}
		key := q.One("select coalesce(sort_key,position) as k from orka.live_commands where project_id=$1 and room_id=$2 and id=$3 and status='queued'", r.project, r.id, id)
		if !q.Require(key != nil, 409, "Prompt already in flight") {
			return nil
		}
		next := q.One("select id,coalesce(sort_key,position) as k from orka.live_commands where project_id=$1 and room_id=$2 and id<>$3 and status='queued' and coalesce(sort_key,position) "+order+" limit 1", r.project, r.id, id, key["k"])
		if !q.Require(next != nil, 409, "Queue order changed") {
			return nil
		}
		q.Exec(`update orka.live_commands set sort_key=case when id=$3 then $5::bigint else $6::bigint end, revision=revision+1
            where project_id=$1 and room_id=$2 and id in ($3,$4)`, r.project, r.id, id, next["id"], next["k"], key["k"])
	case "edit":
		images := stringsOf(current["images"])
		if in["images"] != nil {
			images = stringsOf(in["images"])
			if !r.allowImages(id, images) {
				return nil
			}
		}
		q.Exec(`update orka.live_commands set prompt=$4,images=$5,status='queued',turn_id=null,due_at=null,revision=revision+1
			where project_id=$1 and room_id=$2 and id=$3`, r.project, r.id, id, in["text"], images)
	case "cancel":
		q.Exec(`update orka.live_commands set status='canceled',images='{}',revision=revision+1
			where project_id=$1 and room_id=$2 and id=$3`, r.project, r.id, id)
	case "steer":
		return r.steer(id, in["turnId"], owner)
	case "claim":
		return r.claim(in, current)
	}
	return ok
}

func (r *liveRoom) steer(id string, turn any, owner bool) Object {
	q := r.q

	if !q.Require(r.row["state"] == "working" && r.row["turn_id"] == turn, 409, "Turn has changed") ||
		!q.Require(q.One(`select 1 from orka.live_commands where project_id=$1 and room_id=$2
				and status in ('steering','claimed','unknown')`, r.project, r.id) == nil, 409, "Resolve the current prompt first") {
		return nil
	}
	// A null deadline on a steer records an owner promotion. Preserve
	// the prompt author for attribution even when the owner promoted it.
	q.Exec(`update orka.live_commands set status='steering',turn_id=$4,revision=revision+1,
			due_at=case when $5 then null else clock_timestamp()+interval '8 seconds' end
			where project_id=$1 and room_id=$2 and id=$3`, r.project, r.id, id, turn, owner)
	return Object{"ok": true}
}

// The room row is still locked. Mark the winner before returning the one
// dispatchable copy, including when two hosts race or a reply goes missing.
func (r *liveRoom) claim(in, current Object) Object {
	q := r.q
	if !q.Require(r.canPrompt(text(current["authorId"])), 403, "Author can no longer send prompts") {
		return nil
	}
	if current["status"] == "steering" {
		if !q.Require(in["turnId"] == current["turnId"] && in["turnId"] == r.row["turn_id"] && r.row["state"] == "working", 409, "Turn has changed") {
			return nil
		}
	} else {
		head := q.One("select id from orka.live_commands where project_id=$1 and room_id=$2 and status='queued' order by coalesce(sort_key,position) limit 1", r.project, r.id)
		if !q.Require(r.row["state"] == "idle" && in["turnId"] == nil && head["id"] == in["id"], 409, "Wait for the next eligible turn") {
			return nil
		}
	}
	claimed := q.One(`update orka.live_commands set status='claimed',revision=revision+1 where project_id=$1 and room_id=$2 and id=$3
		and (due_at is null or due_at<=clock_timestamp())
		and not exists(select 1 from orka.live_commands where project_id=$1 and room_id=$2 and status in ('claimed','unknown'))
		and exists(select 1 from orka.live_rooms where project_id=$1 and room_id=$2
			and ended_at is null and updated_at>clock_timestamp()-interval '10 seconds')
		returning `+liveCommandFields, r.project, r.id, in["id"])
	if !q.Require(claimed != nil, 409, "Prompt is not ready for delivery") {
		return nil
	}
	if len(array(claimed["images"])) == 0 {
		delete(claimed, "images")
	}
	r.resolveNames([]Object{claimed})
	return Object{"command": claimed}
}
