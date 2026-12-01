package server

import (
	"net/url"
	"strconv"
	"time"
)

const (
	memoryEditedAtField = "memoryEditedAtMs"
	memoryTimeDerived   = "memoryTimeDerived"
)

type memoryEditTime struct {
	ms           int64
	preferNewest bool
}

func memoryEditFromQuery(query url.Values) memoryEditTime {
	if query.Get("memoryDecision") != "2" {
		return memoryEditTime{}
	}
	ms, err := strconv.ParseInt(query.Get(memoryEditedAtField), 10, 64)
	if err != nil || ms <= 0 || ms > time.Now().UnixMilli() {
		return memoryEditTime{}
	}
	return memoryEditTime{ms: ms, preferNewest: query.Get("memoryConflict") == "newest"}
}

// Only the unresolved spans use recency. Both prepared texts already include
// every independent edit and every decision the resolver settled.
func (edit memoryEditTime) resolve(base, current, incoming Object, decision *MemoryOwnerDecision) (body string, winnerTime int64, keepCurrent bool) {
	currentTime := number(current[memoryEditedAtField])
	now := time.Now().UnixMilli()
	if !edit.preferNewest || edit.ms <= 0 || edit.ms > now || currentTime <= 0 || currentTime > now || edit.ms == currentTime ||
		memoryFileHash(base) == "" || memoryFileHash(current) == "" ||
		policyClass(current) != "memory" || policyClass(base) != "memory" {
		return "", 0, false
	}
	incomingScope := text(field(incoming["memory"], "scope"))
	for _, version := range []Object{base, current, incoming} {
		if version["sourceId"] != incoming["sourceId"] || text(field(version["memory"], "mirrorOf")) != "" ||
			text(field(version["memory"], "scope")) != incomingScope {
			return "", 0, false
		}
	}
	if edit.ms > currentTime {
		return decision.ProposedText, edit.ms, false
	}
	return decision.CurrentText, currentTime, true
}

// Keep a local clock only when it identifies accepted bytes, or the explicit
// winner of a time comparison. A server-composed text is otherwise undated.
func (edit memoryEditTime) record(resource, current, incoming Object, winnerTime int64) {
	if policyClass(resource) != "memory" {
		return
	}
	hash := memoryFileHash(resource)
	if hash == "" {
		return
	}
	editedAt := winnerTime
	if hash == memoryFileHash(current) {
		editedAt = number(current[memoryEditedAtField])
	} else if editedAt == 0 && hash == memoryFileHash(incoming) {
		editedAt = edit.ms
	}
	if editedAt > 0 {
		resource[memoryEditedAtField] = editedAt
	}
}

func recordMemoryTimeProvenance(resource, current, input Object, timeDerived bool) {
	if timeDerived {
		resource[memoryTimeDerived] = true
		return
	}
	hash := memoryFileHash(resource)
	if !flag(current[memoryTimeDerived]) || hash == "" {
		return
	}
	// A fresh exact publication can supersede time-derived content. A
	// same-text write must explicitly reaffirm the unchanged current manifest.
	submitted := object(input["resource"])
	if hash == memoryFileHash(submitted) {
		if hash != memoryFileHash(current) {
			return
		}
		if number(input["baseRevision"]) == number(current["revision"]) {
			before := Hash(resourceInputOnly(current))
			if Hash(submitted) == before && Hash(resourceInputOnly(resource)) == before {
				return
			}
		}
	}
	resource[memoryTimeDerived] = true
}
