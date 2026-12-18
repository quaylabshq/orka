package server

import (
	"slices"
	"strings"
)

const liveMemberRows = `select m.user_id,project.governed,m.role,
	coalesce(p.display_name,'Member '||left(m.user_id::text,8)) as name,
	a.rule,mp.rule as member_rule,e.email,e.email_verified
	from orka.members m join orka.projects project on project.id=m.project_id
	left join orka.profiles p on p.user_id=m.user_id
	left join orka.env_profiles e on e.user_id=m.user_id
	left join orka.resource_access a on a.project_id=m.project_id and a.user_id=m.user_id and a.resource_id=$2
	left join orka.member_policy mp on mp.project_id=m.project_id and mp.user_id=m.user_id and mp.class='session'
	where m.project_id=$1 and not exists(select 1 from orka.agent_seats s where s.id=m.user_id and s.project_id=m.project_id)`

func (r *liveRoom) canHide(member Object, hidden bool) bool {
	return !r.ended() && flag(member["email_verified"]) && r.store.livePilot.allows(text(member["email"])) && flag(member["governed"]) && member["role"] != "owner" && member["user_id"] != r.user &&
		r.resource["owner"] == r.user && (hidden || member["rule"] == nil)
}

// The roster represents eligible people. Only the host's private controls
// include prompt permissions and people hidden by this generation.
func (r *liveRoom) loadPeople() {
	if r.people != nil {
		return
	}
	r.people, r.controls = []Object{}, []Object{}
	q := r.q
	saved := q.pullPermissions
	defer func() { q.pullPermissions = saved }()
	// Reuse the current resource and its dependencies across the roster, but
	// always resolve policy and context access for the individual member.
	resources := map[string]Object{r.id: {"payload": r.resource}}
	hiddenIDs := stringsOf(r.row["hidden"])
	for _, member := range q.Rows(liveMemberRows+" order by name,m.user_id", r.project, r.id) {
		if !flag(member["email_verified"]) || !r.store.livePilot.allows(text(member["email"])) {
			continue
		}
		user := text(member["user_id"])
		if q.liveMembers == nil {
			q.liveMembers = map[string]bool{}
		}
		q.liveMembers[user] = true
		if _, known := r.modes[user]; !known {
			cache := newPermissionCache(user, r.project)
			cache.resources = resources
			cache.resourceRules[r.id] = Object{"rule": member["rule"]}
			cache.memberRules["session"] = Object{"rule": member["member_rule"]}
			q.pullPermissions = cache
			r.modes[user] = text(r.store.memberAccess(q, user, r.project, r.resource)["mode"])
		}
		person := Object{"userId": user, "name": member["name"]}
		visible := accessRanks[r.modes[user]] > 0
		if visible {
			r.people = append(r.people, person)
		}
		hidden := slices.Contains(hiddenIDs, user)
		if r.row["owner_id"] == r.user && (visible || hidden) {
			r.controls = append(r.controls, merge(person, Object{"canPrompt": r.canPrompt(user), "hidden": hidden, "canHide": r.canHide(member, hidden)}))
		}
	}
}

// The project and room are locked. Never overwrite a project rule, grant
// read rights directly, or bypass ordinary policy when restoring inheritance.
func (r *liveRoom) hide(input Object) Object {
	q := r.q
	user := strings.ToLower(text(input["userId"]))
	member := q.One(liveMemberRows+" and m.user_id=$3", r.project, r.id, user)
	hidden := slices.Contains(stringsOf(r.row["hidden"]), user)
	if !q.Require(r.canHide(member, hidden), 403, "Cannot change access for this member") {
		return nil
	}
	ok := Object{"ok": true}
	if hidden == flag(input["hidden"]) {
		return ok
	}
	if !hidden {
		if !q.Require(r.mode(user) != "hidden", 409, "Room access changed") {
			return nil
		}
		n := q.Exec(`insert into orka.resource_access(project_id,resource_id,user_id,rule)
            values($1,$2,$3,'{"mode":"hidden","canShare":false}') on conflict do nothing`, r.project, r.id, user)
		if !q.Require(n == 1, 409, "Room access changed") {
			return nil
		}
		q.Exec("update orka.live_rooms set hidden=array_append(hidden,$3) where project_id=$1 and room_id=$2", r.project, r.id, user)
		r.store.appendLog(q, r.project, Object{"action": "access.granted", "actor": r.user, "subject": user, "mode": "hidden"}, false, nil)
	} else {
		// The trigger also clears our marker on a later governance change.
		n := q.Exec(`delete from orka.resource_access where project_id=$1 and resource_id=$2 and user_id=$3
			and rule='{"mode":"hidden","canShare":false}'::jsonb`, r.project, r.id, user)
		if !q.Require(n == 1, 409, "Room access changed") {
			return nil
		}
		r.store.appendLog(q, r.project, Object{"action": "permissions.reset", "actor": r.user, "subject": user}, false, nil)
	}
	q.Exec("update orka.projects set policy_revision=policy_revision+1 where id=$1", r.project)
	r.store.pruneArtifactLinks(q, r.project)
	r.reload()
	r.expireCommands()
	return ok
}
