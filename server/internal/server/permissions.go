package server

import "strings"

var policyClasses = []string{"instructions", "memory", "skill", "plan", "session", "env"}
var accessRanks = map[string]int{"hidden": 0, "read": 1, "suggest": 2, "publish": 3}

func policyClass(resource Object) string {
	if text(resource["kind"]) == "memory" && text(resource["source"]) == "shared" && strings.HasPrefix(text(resource["logicalPath"]), "instructions/") {
		return "instructions"
	}
	return text(resource["kind"])
}
func defaultProjectRules() Object {
	r := Object{}
	for _, kind := range policyClasses {
		mode, create := "publish", "publish"
		if kind == "env" {
			mode, create = "read", "suggest"
		}
		r[kind] = Object{"mode": mode, "create": create, "canShare": false}
	}
	return r
}
func defaultRolePolicies() Object {
	return Object{"admin": Object{"memory": "write", "session": "write", "plan": "write", "skill": "write"}, "member": Object{"memory": "read", "session": "read", "plan": "write", "skill": "write"}}
}

const projectAccessDenied = "Project access denied"

// projectDenial is why a member may not use a project. It is reported as the
// unchanged 403 message plus a code, so an older client that matches the text
// keeps working while a newer one can classify the access refusal.
// The empty denial means the project is live.
type projectDenial string

const (
	deniedNotMember       projectDenial = "not_member"
	deniedProjectArchived projectDenial = "project_archived"
	deniedProjectDeleted  projectDenial = "project_deleted"
)

// refuse records the standard project 403 for this denial.
func (d projectDenial) refuse(q *Queries) {
	q.RequireCode(false, 403, string(d), projectAccessDenied)
}

// denialOf classifies a member's project row. A deleted project is also
// archived, so deletion is checked first to keep the reason precise.
func denialOf(row Object) projectDenial {
	switch {
	case row == nil:
		return deniedNotMember
	case row["deleted_at"] != nil:
		return deniedProjectDeleted
	case row["archived_at"] != nil:
		return deniedProjectArchived
	}
	return ""
}
func (s *Store) member(q *Queries, user, project string) {
	row := q.One("select p.archived_at,p.deleted_at from orka.members m join orka.projects p on p.id=m.project_id where m.project_id=$1 and m.user_id=$2", project, user)
	if d := denialOf(row); d != "" {
		d.refuse(q)
	}
}
func (s *Store) checkDevice(q *Queries, user, id string) {
	q.Require(q.One("select 1 from orka.devices where id=$1 and owner=$2", id, user) != nil, 403, "Register this device first")
}

// A pull has one reader and holds the project row FOR SHARE. Its permission
// inputs remain stable until the pull transaction ends. Blob reads and source
// permission checks also install a cache for the length of one call and
// restore the previous one when they return. Only a pull sets shareProject.
type pullPermissions struct {
	user, project                         string
	policy                                Object
	shareProject                          bool
	revision                              int64
	resources, resourceRules, memberRules map[string]Object
	decisions                             map[accessInput]Object
}

// Historical events and proposed resources can have the same ID as a current
// resource. These are the caller-supplied fields used by the access rules;
// ownership and context sources from the current row are read separately.
type accessInput struct {
	id, class string
	owned     bool
}

func (q *Queries) permissionsFor(user, project string) *pullPermissions {
	if cache := q.pullPermissions; cache != nil && cache.user == user && cache.project == project {
		return cache
	}
	return nil
}

func (q *Queries) permissionRow(rows map[string]Object, key, sql string, args ...any) Object {
	if q.err != nil {
		return nil
	}
	if row, ok := rows[key]; ok {
		return row
	}
	row := q.One(sql, args...)
	if rows != nil && q.err == nil {
		rows[key] = row // A missing resource or rule is also stable for this pull.
	}
	return row
}

func (s *Store) projectAccess(q *Queries, project, user string) Object {
	cache := q.permissionsFor(user, project)
	if cache != nil && cache.policy != nil && q.err == nil {
		return cache.policy
	}
	lock := ""
	if cache != nil && cache.shareProject {
		lock = " for share of p"
	}
	row := q.One("select p.governed,p.policy,p.policy_revision,p.role_policies,p.revision,m.role,p.archived_at,p.deleted_at from orka.projects p join orka.members m on m.project_id=p.id where p.id=$1 and m.user_id=$2"+lock, project, user)
	if d := denialOf(row); d != "" {
		d.refuse(q)
		return Object{}
	}
	policy := row["policy"]
	if policy == nil {
		policy = defaultProjectRules()
	}
	access := Object{"governed": flag(row["governed"]), "policyRevision": number(row["policy_revision"]), "policy": policy, "owner": text(row["role"]) == "owner", "role": row["role"], "rolePolicies": row["role_policies"]}
	if cache != nil {
		cache.policy = access
		cache.revision = number(row["revision"])
	}
	return access
}
func (s *Store) resource(q *Queries, project, id string) Object {
	var rows map[string]Object
	if cache := q.pullPermissions; cache != nil && cache.project == project {
		rows = cache.resources
	}
	return object(q.permissionRow(rows, id, "select payload from orka.resources where project_id=$1 and id=$2", project, id)["payload"])
}
func (s *Store) access(q *Queries, user, project string, resource Object) Object {
	return s.accessTrail(q, user, project, resource, map[string]bool{})
}
func (s *Store) accessTrail(q *Queries, user, project string, r Object, trail map[string]bool) Object {
	p := s.projectAccess(q, project, user)
	if q.err != nil {
		return Object{}
	}
	if !flag(p["governed"]) || flag(p["owner"]) {
		return Object{"mode": "publish", "canShare": p["owner"], "create": "publish", "governed": p["governed"], "policyRevision": p["policyRevision"]}
	}
	category, id := policyClass(r), text(r["resourceId"])
	if trail[id] {
		// Only the recursive caller sees this provisional result. A cycle makes
		// the enclosing dependencies hidden, never a reusable partial grant.
		return Object{"mode": "hidden"}
	}
	cache := q.permissionsFor(user, project)
	input := accessInput{id: id, class: category, owned: text(r["owner"]) == user}
	var resourceRules, memberRules map[string]Object
	if cache != nil {
		if decision, ok := cache.decisions[input]; ok {
			return decision
		}
		resourceRules, memberRules = cache.resourceRules, cache.memberRules
	}
	current := s.resource(q, project, id)
	mode, create := "hidden", "hidden"
	if policies := object(p["rolePolicies"]); policies != nil && category != "env" {
		key := category
		if key == "instructions" {
			key = "memory"
		}
		role := "member"
		if text(p["role"]) == "admin" {
			role = "admin"
		}
		level := text(field(policies[role], key))
		switch level {
		case "write":
			mode = "publish"
		case "add":
			if text(current["owner"]) == user {
				mode = "read"
			}
		case "read":
			mode = "read"
		}
		if level == "write" || level == "add" {
			create = "publish"
		}
		restriction := object(q.permissionRow(resourceRules, id, "select rule from orka.resource_access where project_id=$1 and resource_id=$2 and user_id=$3", project, id, user)["rule"])
		if restriction != nil && accessRanks[text(restriction["mode"])] < accessRanks[mode] {
			mode = text(restriction["mode"])
		}
	} else {
		rule := object(q.permissionRow(memberRules, category, "select rule from orka.member_policy where project_id=$1 and user_id=$2 and class=$3", project, user, category)["rule"])
		if rule == nil {
			rule = object(field(p["policy"], category))
		}
		specific := object(q.permissionRow(resourceRules, id, "select rule from orka.resource_access where project_id=$1 and resource_id=$2 and user_id=$3", project, id, user)["rule"])
		selected := rule
		if specific != nil {
			selected = specific
		}
		mode, create = text(selected["mode"]), text(rule["create"])
		if specific == nil && text(r["owner"]) == user && includes([]string{"session", "plan"}, category) && create == "publish" {
			mode = "publish"
		}
	}
	trail[id] = true
	for _, sourceID := range stringsOf(current["contextSources"]) {
		source := s.resource(q, project, sourceID)
		if source == nil || text(s.accessTrail(q, user, project, source, trail)["mode"]) == "hidden" {
			mode = "hidden"
			break
		}
	}
	delete(trail, id)
	access := Object{"mode": mode, "canShare": false, "create": create, "governed": true, "policyRevision": p["policyRevision"]}
	if cache != nil && q.err == nil {
		cache.decisions[input] = access
	}
	return access
}
func (s *Store) requireAccess(q *Queries, user, project string, r Object, mode string, create bool) Object {
	a := s.access(q, user, project, r)
	fieldName := "mode"
	if create {
		fieldName = "create"
	}
	message := "Resource access denied"
	if mode == "publish" {
		message = "Publishing requires permission; save a draft or submit a suggestion"
	}
	q.Require(accessRanks[text(a[fieldName])] >= accessRanks[mode], 403, message)
	return a
}
func (s *Store) canRead(q *Queries, user, project, id string) bool {
	r := s.resource(q, project, id)
	return r != nil && accessRanks[text(s.access(q, user, project, r)["mode"])] >= 1
}
func (s *Store) visibleEvent(q *Queries, user, project string, event Object) Object {
	r := object(event["resource"])
	if !s.canRead(q, user, project, text(r["resourceId"])) {
		return nil
	}
	out := clone(event)
	if related, exists := event["related"]; exists {
		items := []any{}
		for _, raw := range array(related) {
			if s.canRead(q, user, project, text(field(field(raw, "resource"), "resourceId"))) {
				items = append(items, raw)
			}
		}
		out["related"] = items
	}
	a := object(event["activity"])
	if a == nil || !s.canRead(q, user, project, text(a["resourceId"])) || !s.canRead(q, user, project, text(a["copyId"])) {
		out["activity"] = nil
	}
	return out
}
func (s *Store) canReview(q *Queries, user, project string, r Object) bool {
	current := s.resource(q, project, text(r["resourceId"]))
	target := current
	if target == nil {
		target = r
	}
	a := s.access(q, user, project, target)
	for _, id := range stringsOf(r["contextSources"]) {
		if !s.canRead(q, user, project, id) {
			return false
		}
	}
	return text(a["mode"]) == "publish" && (current != nil || text(a["create"]) == "publish") && (text(r["kind"]) != "session" || current == nil || text(current["owner"]) == user)
}
func (s *Store) requestReadable(q *Queries, user, project string, request, content Object) bool {
	resource := object(content["resource"])
	if request["decisionKind"] == memoryConflict && user != text(request["author"]) && !flag(s.projectAccess(q, project, user)["owner"]) {
		return false
	}
	if user != text(request["author"]) && !s.canReview(q, user, project, resource) {
		return false
	}
	current := s.resource(q, project, text(request["resourceId"]))
	if current != nil && !s.canRead(q, user, project, text(current["resourceId"])) {
		return false
	}
	links := stringsOf(resource["contextSources"])
	if request["decisionKind"] == memoryConflict {
		// Detail and retained blob access include the frozen alternatives and
		// original upload. Check their sources even if the live target moved.
		links = unique(append(links, stringsOf(field(content["keepResource"], "contextSources"))...))
		links = unique(append(links, stringsOf(field(field(content["change"], "resource"), "contextSources"))...))
	}
	for _, id := range links {
		if !s.canRead(q, user, project, id) {
			return false
		}
	}
	return true
}
func (s *Store) blobReadable(q *Queries, user, project, hash string) bool {
	if q.permissionsFor(user, project) == nil {
		saved := q.pullPermissions
		defer func() { q.pullPermissions = saved }()
		q.pullPermissions = &pullPermissions{
			user:          user,
			project:       project,
			resources:     map[string]Object{},
			resourceRules: map[string]Object{},
			memberRules:   map[string]Object{},
			decisions:     map[accessInput]Object{},
		}
	}
	governed := flag(s.projectAccess(q, project, user)["governed"])
	pattern := string(jsonBytes([]any{Object{"hash": hash}}))
	// Ungoverned projects share their accepted blobs. A retained upload and its
	// private variants still belong to the uploader and the authorized owner.
	heldFiles := "(content->'resource'->'files' @> $2::jsonb or content->'keepResource'->'files' @> $2::jsonb or content->'change'->'resource'->'files' @> $2::jsonb)"
	if !governed && q.One("select 1 from orka.review_requests where project_id=$1 and payload->>'decisionKind'='memory_conflict' and "+heldFiles+" limit 1", project, pattern) == nil {
		return q.err == nil
	}

	resources := q.Rows("select id as resource_id from orka.resources where project_id=$1 and payload->'files' @> $2::jsonb union select resource_id from orka.snapshots where project_id=$1 and payload->>'kind'<>'session' and payload->'files' @> $2::jsonb union select resource_id from orka.conflicts where project_id=$1 and not resolved and payload->'candidate'->'files' @> $2::jsonb", project, pattern)
	for _, r := range resources {
		if s.canRead(q, user, project, text(r["resource_id"])) {
			return true
		}
	}
	proposals := q.Rows("select payload,content from orka.review_requests where project_id=$1 and (content->'resource'->>'kind'<>'session' or payload->>'status'='pending') and "+heldFiles, project, pattern)
	for _, row := range proposals {
		if s.requestReadable(q, user, project, object(row["payload"]), object(row["content"])) {
			return true
		}
	}
	return len(resources) == 0 && len(proposals) == 0 && q.One("select 1 from orka.blob_uploads where project_id=$1 and hash=$2 and author=$3", project, hash, user) != nil
}
func (s *Store) setRule(q *Queries, project, id, user string, rule Object) {
	q.Exec("insert into orka.resource_access values($1,$2,$3,$4) on conflict(project_id,resource_id,user_id) do update set rule=excluded.rule", project, id, user, rule)
}
func (s *Store) sourcePermissions(q *Queries, user, project string, r, current Object, preview bool) {
	s.prepareMemoryMirror(q, user, project, current, r)
	if q.err != nil {
		return
	}
	supersedes := stringsOf(field(r["memory"], "supersedes"))
	refs := append(stringsOf(current["contextSources"]), stringsOf(r["contextSources"])...)
	refs = unique(append(refs, supersedes...))
	for _, id := range supersedes {
		previous := s.resource(q, project, id)
		if !q.Require(previous != nil && text(previous["kind"]) == "memory" && !strings.HasPrefix(text(previous["logicalPath"]), "instructions/") && text(field(previous["memory"], "scope")) == text(field(r["memory"], "scope")) && previous["sourceId"] == r["sourceId"], 400, "Superseded knowledge must belong to the same repository and scope") {
			return
		}
	}
	if len(refs) == 0 {
		return
	}
	if !q.Require(len(refs) <= 100, 400, "Too many context references") || !q.Require(!includes(refs, text(r["resourceId"])), 400, "A resource cannot derive from itself") {
		return
	}
	saved := q.pullPermissions
	defer func() { q.pullPermissions = saved }()
	sharedResources := map[string]Object{}
	userCaches := map[string]*pullPermissions{}
	withUserCache := func(u string) {
		cache := userCaches[u]
		if cache == nil {
			cache = &pullPermissions{
				user:          u,
				project:       project,
				resources:     sharedResources,
				resourceRules: map[string]Object{},
				memberRules:   map[string]Object{},
				decisions:     map[accessInput]Object{},
			}
			userCaches[u] = cache
		}
		q.pullPermissions = cache
	}
	withUserCache(user)

	var reaches func(string, map[string]bool) bool
	reaches = func(id string, seen map[string]bool) bool {
		if id == text(r["resourceId"]) {
			return true
		}
		if seen[id] {
			return false
		}
		seen[id] = true
		for _, next := range stringsOf(s.resource(q, project, id)["contextSources"]) {
			if reaches(next, seen) {
				return true
			}
		}
		return false
	}
	for _, id := range refs {
		if !q.Require(!reaches(id, map[string]bool{}), 400, "Context references cannot form a cycle") {
			return
		}
	}
	r["contextSources"] = refs
	for _, id := range refs {
		if !q.Require(s.canRead(q, user, project, id), 403, "Source context is unavailable") {
			return
		}
	}
	for _, member := range q.Rows("select user_id from orka.members where project_id=$1", project) {
		reader := text(member["user_id"])
		withUserCache(reader)
		allowed := true
		for _, id := range refs {
			if !s.canRead(q, reader, project, id) {
				allowed = false
				break
			}
		}
		if allowed {
			continue
		}
		if current == nil && !preview {
			s.setRule(q, project, text(r["resourceId"]), reader, Object{"mode": "hidden", "canShare": false})
		} else if current != nil && !q.Require(!s.canRead(q, reader, project, text(current["resourceId"])), 403, "Restricted source context requires sharing review before widening its audience") {
			return
		}
	}
}
