package server

// A source of record is selected explicitly when a publisher creates a mirror.
// contextSources alone identifies derived material and does not grant precedence.
func memoryFileHash(r Object) string {
	files := array(r["files"])
	if len(files) != 1 || flag(r["deleted"]) {
		return ""
	}
	return text(field(files[0], "hash"))
}

func (s *Store) memoryMirrorSource(q *Queries, user, project string, current, proposed Object) Object {
	id := text(field(proposed["memory"], "mirrorOf"))
	if id == "" || current != nil && id != text(field(current["memory"], "mirrorOf")) {
		return nil
	}
	if !s.canRead(q, user, project, id) || s.hasMemoryHold(q, project, id) {
		return nil
	}
	source := s.resource(q, project, id)
	if source == nil || source["kind"] != "memory" || policyClass(source) != "memory" || text(field(source["memory"], "mirrorOf")) != "" || source["sourceId"] != proposed["sourceId"] ||
		text(field(source["memory"], "scope")) != text(field(proposed["memory"], "scope")) || memoryFileHash(source) == "" {
		return nil
	}
	return source
}

// Older clients can omit the optional binding on update. It may never be
// silently attached to an existing resource or redirected to a new authority.
func (s *Store) prepareMemoryMirror(q *Queries, user, project string, current, proposed Object) {
	existing := text(field(current["memory"], "mirrorOf"))
	selected := text(field(proposed["memory"], "mirrorOf"))
	if existing == "" && selected == "" {
		return
	}
	if selected == "" {
		meta := object(proposed["memory"])
		if meta == nil {
			meta = clone(object(current["memory"]))
			proposed["memory"] = meta
		}
		meta["mirrorOf"] = existing
		selected = existing
	}
	if !q.Require(current == nil || text(field(current["memory"], "scope")) == text(field(proposed["memory"], "scope")), 409, "A mirror must retain its scope") ||
		!q.Require(current == nil || existing == selected, 409, "The memory source of record is fixed at creation") ||
		!q.Require(proposed["kind"] == "memory" && policyClass(proposed) == "memory" && selected != proposed["resourceId"], 400, "Invalid learned-memory source of record") {
		return
	}
	proposed["contextSources"] = unique(append(stringsOf(proposed["contextSources"]), selected))
	if current == nil {
		source := s.memoryMirrorSource(q, user, project, nil, proposed)
		q.Require(source != nil && memoryFileHash(source) == memoryFileHash(proposed), 409, "A new mirror must match its readable source revision and scope")
	}
}

type verifiedMemoryMirror struct {
	sourceID string
	revision int64
}
