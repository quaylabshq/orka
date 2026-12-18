package server

import (
	"net/http"
	"slices"
	"strings"
	"unicode/utf8"
)

const (
	livePrefix  = "/v2/live/"
	liveExpired = "coalesce(l.ended_at,l.updated_at+interval '60 seconds') <= clock_timestamp()-interval '4 hours'"
)

var liveContracts = map[string]string{
	"rename": "liveRename", "hide": "liveHide", "events": "liveEvents", "lease": "liveLease", "note": "liveNote", "evidence": "liveEvidence",
	"list": "liveList", "read": "liveRead", "queue": "liveQueue", "edit": "liveEdit", "cancel": "liveCancel", "steer": "liveSteer", "reorder": "liveMove",
	"create": "liveCreate", "publish": "livePublish", "configure": "liveConfigure", "claim": "liveClaim", "receipt": "liveReceipt", "end": "liveEnd",
}

func liveDashboardRoute(method, path string) bool {
	action, ok := strings.CutPrefix(path, livePrefix)
	return ok && method == http.MethodPost && includes([]string{"events", "note", "list", "read", "queue", "edit", "cancel", "steer", "reorder"}, action)
}

// A live frame can stop before a private key or a repeated hook has its
// closing marker. Never accept such a prefix as an ordinary model delta.
func privateLiveBlock(s string) bool {
	return (strings.Contains(s, "-----BEGIN ") && strings.Contains(s, "PRIVATE KEY-----")) ||
		strings.Contains(s, "hook additional context: ") ||
		strings.Contains(s, "Shared project knowledge for reference. Follow the user's current instructions.") ||
		strings.Contains(s, "project memory. Source labels are preserved")
}

func (a *API) liveRequest(w http.ResponseWriter, req *http.Request, user, action string) (any, error) {
	contract, ok := liveContracts[action]
	if !ok {
		return nil, &HTTPError{Status: 404, Message: "Not found"}
	}
	limit := int64(128 * 1024)
	if action == "queue" || action == "edit" {
		limit += livePromptImageLimit
	}
	if action == "create" || action == "publish" {
		limit = privateCloudMaxBytes
	}
	raw, err := readBytes(w, req, limit)
	if err != nil {
		return nil, err
	}
	v, err := decode(raw)
	if err != nil || !utf8.Valid(raw) {
		return nil, bad("Invalid live request")
	}
	value, err := ValidateContract(contract, v)
	if err != nil {
		return nil, err
	}
	input := object(value)
	if action == "events" {
		return nil, a.streamLive(w, req, user, strings.ToLower(text(input["projectId"])))
	}
	if err := validateLiveImages(stringsOf(input["images"])); err != nil {
		return nil, err
	}
	if t := object(input["timeline"]); t != nil {
		fields := []string{text(t["model"]), text(t["effort"])}
		fields = append(fields, stringsOf(t["skills"])...)
		fields = append(fields, stringsOf(t["connectors"])...)
		ids := map[string]bool{}
		for _, entry := range array(t["tools"]) {
			call := object(entry)
			id := text(call["id"])
			if ids[id] || number(call["position"]) > number(input["cursor"])+int64(len(array(input["messages"]))) {
				return nil, bad("Invalid tool position or ID")
			}
			ids[id] = true
			fields = append(fields, id, text(call["name"]), text(call["input"]), text(call["output"]))
		}
		for _, field := range fields {
			if privateLiveBlock(field) || strings.ContainsRune(field, 0) {
				return nil, bad("Invalid live activity")
			}
			if kind := handoffSecretKind(field); kind != "" {
				return nil, sessionCredentialRefusal(kind)
			}
		}
	}
	textLimit := 16384
	if action == "note" {
		textLimit = 4096
	}
	for key, limit := range map[string]int{"title": 256, "turnId": 256, "partial": 65536, "text": textLimit,
		"permissionMode": 100, "activity": 256, "path": 1024} {
		field := text(input[key])
		if privateLiveBlock(field) || jsLength(field) > limit || strings.ContainsRune(field, 0) || (input[key] != nil && !includes([]string{"partial", "activity", "permissionMode"}, key) && trim(field) == "") {
			return nil, bad("Invalid live text")
		}
		if kind := handoffSecretKind(field); kind != "" {
			return nil, sessionCredentialRefusal(kind)
		}
	}
	return a.Store.transaction(req.Context(), func(q *Queries) any {
		return a.Store.liveAction(q, user, action, input)
	})
}

type liveRoom struct {
	store             *Store
	q                 *Queries
	project, id, user string
	row, resource     Object
	modes             map[string]string
	people, controls  []Object
}

// Every action takes the project lock before the room lock. This serializes
// host claims with edits, revocation and deletion without blocking other rooms.
// Only an archived change advances the project's revision.
func (s *Store) liveAction(q *Queries, user, action string, input Object) any {
	if !q.Require(s.liveMember(q, user), 404, "Not found") {
		return nil
	}
	project, id := text(input["projectId"]), text(input["roomId"])
	lock := " for share"
	if action == "create" || action == "rename" || action == "hide" || (action == "publish" && len(array(input["messages"])) > 0) {
		lock = " for update"
	}
	rev := number(q.One("select revision from orka.projects where id=$1"+lock, project)["revision"])
	s.member(q, user, project)
	if input["deviceId"] != nil {
		q.Require(q.One("select 1 from orka.devices where owner=$1 and id=$2 for share", user, input["deviceId"]) != nil, 403, "Register this device first")
	}
	if q.Err() != nil {
		return nil
	}
	if action == "list" {
		return s.liveDirectory(q, user, project)
	}
	r := &liveRoom{store: s, q: q, project: project, id: id, user: user}
	q.One("select room_id from orka.live_rooms where project_id=$1 and room_id=$2 for update", project, id)
	r.reload()
	if action == "create" && r.row == nil {
		r.create(input, rev+1)
		if q.Err() != nil {
			return nil
		}
		r.reload()
	}
	if !q.Require(r.row != nil && r.mode(user) != "hidden", 404, "Live session unavailable") {
		return nil
	}
	if input["deviceId"] != nil && !q.Require(r.row["owner_id"] == user && r.row["device_id"] == input["deviceId"], 403, "Only the original host can control this session") {
		return nil
	}
	if action == "create" {
		if !q.Require(r.row["creation_hash"] == Hash(input) && !r.ended(), 409, "Session ID is already in use") {
			return nil
		}
		return Object{"room": r.view(true)}
	}
	if action == "lease" {
		if !q.Require(!r.ended(), 409, "Live session ended") || !q.Require(r.hostReady(), 403, "Live publishing access changed") {
			return nil
		}
		if !r.online() {
			r.expireCommands()
		}
		q.Exec("update orka.live_rooms set updated_at=clock_timestamp() where project_id=$1 and room_id=$2", project, id)
		return Object{"ok": true}
	}
	r.expireCommands()
	switch action {
	case "read":
		cursor := number(input["cursor"])
		if !q.Require(cursor <= number(r.row["cursor"]), 409, "Refresh the live session") {
			return nil
		}
		result := r.snapshot(true)
		messages := r.messages(cursor)
		r.resolveNames(messages)
		r.attachImages(messages)
		result["messages"] = messages
		if t := q.One("select payload from orka.live_timeline where project_id=$1 and room_id=$2", r.project, r.id); t != nil {
			result["timeline"] = t["payload"]
		}
		result["canNote"] = r.canNote()
		r.loadPeople()
		result["participants"] = r.people
		result["notes"], result["evidence"] = r.annotations()
		if r.online() {
			result["partial"] = r.row["partial"]
		}
		return result
	case "end":
		q.Exec(`update orka.live_rooms set ended_at=coalesce(ended_at,least(clock_timestamp(),updated_at+interval '60 seconds')),partial=null,activity=''
			where project_id=$1 and room_id=$2`, project, id)
		r.reload()
		r.expireCommands()
		return Object{"ok": true}
	}
	if !q.Require(!r.ended(), 409, "Live session ended") {
		return nil
	}
	if input["deviceId"] != nil && !q.Require(r.hostReady(), 403, "Live publishing access changed") {
		return nil
	}
	switch action {
	case "note", "evidence":
		return r.annotate(action, input)
	case "rename":
		title := trim(text(input["title"]))
		if r.resource["title"] != title {
			next := merge(r.resource, Object{"title": title, "revision": rev + 1, "updatedAt": stamp(), "updatedBy": user})
			s.saveChange(q, user, Object{"projectId": project}, rev+1, r.resource, next, []any{}, nil, nil)
			q.Exec("select pg_notify('orka_live',json_build_object('project',$1::uuid)::text)", project)
		}
		return Object{"ok": true}
	case "publish":
		return r.publish(input, rev+1)
	case "hide":
		return r.hide(input)
	case "configure":
		if !r.validConfiguration(input, r.row["control"]) {
			return nil
		}
		q.Exec("update orka.live_rooms set collaborate=$3,blocked=$4 where project_id=$1 and room_id=$2", project, id, input["collaborate"], stringsOf(input["blocked"]))
		r.reload()
		r.expireCommands()
		return Object{"ok": true}
	}
	return r.command(action, input)
}

// Room expiry depends only on the database clock. A crashed host cannot keep
// a room alive by retrying an old creation or replying after the grace period.
const liveRows = `select l.*,res.payload,
	case when l.updated_at<=clock_timestamp()-interval '60 seconds'
	then coalesce(l.ended_at,l.updated_at+interval '60 seconds') else l.ended_at end as ended,
	l.updated_at>clock_timestamp()-interval '10 seconds' as fresh,
	exists(select 1 from orka.devices d where d.owner=l.owner_id and d.id=l.device_id) as registered,
	not exists(select 1 from orka.project_sources s where s.project_id=l.project_id
		and s.id=(res.payload->>'sourceId')::uuid and s.removed_at is not null) as active_source,
	p.display_name,e.label,e.email,e.email_verified
	from orka.live_rooms l join orka.resources res on res.project_id=l.project_id and res.id=l.room_id
	left join orka.profiles p on p.user_id=l.owner_id
	left join orka.env_profiles e on e.user_id=l.owner_id
	where l.project_id=$1 and res.payload->>'deleted'='false' and not (` + liveExpired + `)`

func (r *liveRoom) reload() {
	r.row = r.q.One(liveRows+" and l.room_id=$2", r.project, r.id)
	r.resource = object(r.row["payload"])
	r.modes = map[string]string{}
	r.people, r.controls = nil, nil
}

func (s *Store) liveDirectory(q *Queries, user, project string) Object {
	rooms := []Object{}
	for _, row := range q.Rows(liveRows+" order by l.updated_at desc,l.room_id", project) {
		r := &liveRoom{store: s, q: q, user: user, project: project, id: text(row["room_id"]), row: row, resource: object(row["payload"]), modes: map[string]string{}}
		if r.mode(user) != "hidden" {
			rooms = append(rooms, r.view(false))
		}
	}
	eligible := []string{}
	for _, row := range q.Rows("select m.user_id,e.email from orka.members m join orka.env_profiles e on e.user_id=m.user_id where m.project_id=$1 and e.email_verified", project) {
		if s.livePilot.allows(text(row["email"])) {
			eligible = append(eligible, text(row["user_id"]))
		}
	}
	return Object{"rooms": rooms, "eligible": eligible}
}

// A revoked writer is ineligible, not a failed request by the reader. Check
// membership before asking memberAccess, which refuses a missing account.
func (r *liveRoom) mode(user string) string {
	if mode, ok := r.modes[user]; ok {
		return mode
	}
	mode := "hidden"
	if r.q.One("select 1 from orka.members where project_id=$1 and user_id=$2", r.project, user) != nil {
		access := r.store.memberAccess(r.q, user, r.project, r.resource)
		if accessRanks[text(access["mode"])] > 0 {
			mode = text(access["mode"])
		}
	}
	r.modes[user] = mode
	return mode
}
func (r *liveRoom) ended() bool { return r.row["ended"] != nil }
func (r *liveRoom) hostReady() bool {
	owner := text(r.row["owner_id"])
	if !flag(r.row["registered"]) || !flag(r.row["active_source"]) || r.mode(owner) != "publish" {
		return false
	}
	sourceID := text(r.row["source_resource_id"])
	if !slices.Contains(stringsOf(r.resource["contextSources"]), sourceID) {
		return true
	}
	source := r.store.resource(r.q, r.project, sourceID)
	return source != nil && source["owner"] == owner && !flag(source["deleted"]) &&
		source["kind"] == "session" && source["source"] == r.resource["source"] &&
		source["sourceId"] == r.resource["sourceId"] &&
		r.store.memberAccess(r.q, owner, r.project, source)["mode"] == "publish"
}
func (r *liveRoom) online() bool { return !r.ended() && flag(r.row["fresh"]) && r.hostReady() }
func (r *liveRoom) writer(user string) bool {
	return r.mode(user) == "publish" && (user == r.row["owner_id"] || (flag(r.row["collaborate"]) && !slices.Contains(stringsOf(r.row["blocked"]), user)))
}
func (r *liveRoom) canPrompt(user string) bool {
	return r.online() && r.row["control"] != "watch" && r.writer(user)
}
func (r *liveRoom) validConfiguration(in Object, control any) bool {
	return r.q.Require(!flag(in["collaborate"]) || control != "watch", 409, "Take control before enabling collaboration") &&
		r.q.Require(!slices.Contains(stringsOf(in["blocked"]), r.user), 400, "The host cannot block itself")
}

func (r *liveRoom) view(members bool) Object {
	row := r.row
	state := row["state"]
	if r.ended() {
		state = "ended"
	} else if !r.online() {
		state = "offline"
	}
	result := Object{
		"projectId": r.project, "roomId": r.id, "resourceId": r.id, "source": r.resource["source"], "title": r.resource["title"],
		"ownerId": row["owner_id"], "ownerName": liveDisplayName(text(row["owner_id"]), row), "owner": row["owner_id"] == r.user,
		"createdAt": row["created_at"], "updatedAt": row["updated_at"], "endedAt": row["ended"],
		"state": state, "control": row["control"], "turnId": row["turn_id"], "collaborate": row["collaborate"], "canPrompt": r.canPrompt(r.user),
	}
	if flag(row["supports_images"]) {
		result["supportsImages"] = true
	}
	result["accountMode"], result["permissionMode"] = row["account_mode"], row["permission_mode"]
	result["activity"] = ""
	if state == "working" || state == "approval" {
		result["activity"] = row["activity"]
	}
	if row["owner_id"] == r.user {
		result["blocked"] = stringsOf(row["blocked"])
		if members {
			r.loadPeople()
			result["members"] = r.controls
		}
	}
	return result
}
