package server

import (
	"net/http"
	"regexp"
	"strings"
)

var githubRecoveryName = regexp.MustCompile(`^[A-Za-z0-9-]{1,39}/[A-Za-z0-9_.-]{1,100}$`)

func githubRecoveryRemote(name string) bool {
	_, repo, _ := strings.Cut(name, "/")
	return githubRecoveryName.MatchString(name) && repo != "." && repo != ".."
}

func githubRepositoryRedirect(req *http.Request, via []*http.Request) error {
	u := req.URL
	if len(via) > 3 || u.Scheme != "https" || u.Host != "api.github.com" || u.User != nil || u.RawQuery != "" || u.Fragment != "" {
		return http.ErrUseLastResponse
	}
	if id, ok := strings.CutPrefix(u.EscapedPath(), "/repositories/"); ok && githubID.MatchString(id) {
		return nil
	}
	if name, ok := strings.CutPrefix(u.EscapedPath(), "/repos/"); ok && githubRecoveryRemote(name) {
		return nil
	}
	return http.ErrUseLastResponse
}

func githubRecoveryUnavailable(err error, signedIn bool) Object {
	reason := "retry"
	if failure, ok := err.(*HTTPError); ok {
		switch failure.Status {
		case 401, 409:
			reason = "github-sign-in"
		case 403:
			reason = "github-access"
			if !signedIn {
				reason = "github-sign-in"
			}
		}
	}
	return Object{"state": "unavailable", "reason": reason}
}

func (g *GitHub) repositoryByRemote(q *Queries, name, token string) (Object, Object) {
	client := http.Client{}
	if g.Client != nil {
		client = *g.Client
	}
	client.CheckRedirect = githubRepositoryRedirect
	lookup := *g
	lookup.Client = &client
	request := &Queries{ctx: q.ctx}
	repo := lookup.normalize(request, lookup.call(request, "/repos/"+name, token, nil, "", false))
	if request.err != nil {
		return nil, githubRecoveryUnavailable(request.err, token != "")
	}
	if token == "" && repo["private"] == true {
		return nil, Object{"state": "unavailable", "reason": "github-sign-in"}
	}
	return repo, nil
}

func githubRecoveryResult(state string, repository Object, revision int64, pin string) Object {
	return Object{"state": state, "repository": repository, "bindingRevision": revision, "remoteKey": pin}
}

func githubRecoveryAlias(binding Object, url string) Object {
	return merge(binding, Object{"previousCloneUrls": append([]string{url}, stringsOf(binding["previousCloneUrls"])...)})
}

func matchingRepairRevision(revision, expected int64) bool {
	return revision > 0 && revision-1 == expected
}

func (g *GitHub) recoverSource(q *Queries, user string, repair bool, raw any) any {
	name := strField(3, 140)
	fields := map[string]Field{"remote": name, "previousRemote": optional(name)}
	if repair {
		fields["previousRemote"] = name
		fields["expectedRemoteKey"] = contractField("digest")
		fields["expectedRevision"] = intField(0)
		fields["expectedRepositoryId"] = contractField("githubRepositoryId")
	}
	input := q.Parse(raw, githubSourceShape(fields))
	remote, previous := text(input["remote"]), text(input["previousRemote"])
	if !q.Require(githubRecoveryRemote(remote) && (previous == "" || githubRecoveryRemote(previous)), 400, "Enter a GitHub repository as owner/repo") {
		return nil
	}
	remote, previous = strings.ToLower(remote), strings.ToLower(previous)
	before := g.source(q, user, input, repair)
	if q.err != nil {
		return nil
	}
	binding := object(before["repository"])
	id, pin, revision := text(binding["id"]), text(before["remote_key"]), number(before["revision"])
	if previous == "" {
		previous = remote
	}
	previousURL := "https://github.com/" + previous + ".git"
	legacyProof := pin != "" && githubCloneRemoteKey(previousURL) == pin
	expected := number(input["expectedRevision"])
	if repair {
		newRepair := id == "" && revision == expected
		retry := id != "" && matchingRepairRevision(revision, expected)
		if !q.Require(pin == text(input["expectedRemoteKey"]) && legacyProof && (newRepair || retry), 409, "This source changed. Review its repository and try again.") {
			return nil
		}
	} else if id == "" && (!legacyProof || before["role"] != "owner") {
		return Object{"state": "needs-owner"}
	}
	connection := q.One("select 1 from orka.github_connections where user_id=$1", user)
	if q.err != nil {
		return nil
	}
	token := ""
	var authUnavailable Object
	if connection != nil {
		auth := &Queries{ctx: q.ctx}
		token = text(g.token(auth, user)["accessToken"])
		if auth.err != nil {
			if _, ok := auth.err.(*HTTPError); !ok {
				q.Check(auth.err)
				return nil
			}
			authUnavailable = githubRecoveryUnavailable(auth.err, true)
			if authUnavailable["reason"] == "retry" {
				return authUnavailable
			}
		}
	}
	lookup := func(name string) (Object, Object) {
		repo, unavailable := g.repositoryByRemote(q, name, token)
		if unavailable == nil || unavailable["reason"] == "retry" {
			return repo, unavailable
		}
		if token != "" {
			public, failure := g.repositoryByRemote(q, name, "")
			if failure == nil {
				return public, nil
			}
		}
		if authUnavailable != nil {
			return nil, authUnavailable
		}
		return nil, unavailable
	}
	repo, unavailable := lookup(remote)
	if unavailable != nil {
		return unavailable
	}
	if repair && !q.Require(repo["id"] == input["expectedRepositoryId"], 409, "The GitHub repository changed. Review the connection and try again.") {
		return nil
	}
	if id != "" && repo["id"] != id {
		return Object{"state": "different"}
	}
	if id == "" && previous != remote {
		old, unavailable := lookup(previous)
		if unavailable != nil {
			return unavailable
		}
		if old["id"] != repo["id"] {
			return Object{"state": "different"}
		}
	}
	project, source := text(input["projectId"]), text(input["sourceId"])
	return g.tx(q, func(db *Queries) any {
		db.One("select id from orka.projects where id=$1 for update", project)
		current := g.source(db, user, input, repair)
		currentBinding := object(current["repository"])
		currentRevision := number(current["revision"])
		samePin := current["remote_key"] == before["remote_key"]
		if repair && samePin && matchingRepairRevision(currentRevision, expected) && currentBinding["id"] == repo["id"] && githubRepositoryMatchesRemoteKey(currentBinding, pin) {
			return githubRecoveryResult("verified", currentBinding, currentRevision, pin)
		}
		sameRevision := currentRevision == revision && currentBinding["id"] == binding["id"]
		sameURL := currentBinding["cloneUrl"] == binding["cloneUrl"] || currentBinding["cloneUrl"] == repo["cloneUrl"]
		if !db.Require(samePin && sameRevision && sameURL, 409, "This source changed. Review its repository and try again.") {
			return nil
		}
		if id == "" {
			if !db.Require(current["role"] == "owner", 403, "Only project owners can repair repositories") || !db.Require(db.One("select 1 from orka.source_repositories where project_id=$1 and source_id<>$2 and repository->>'id'=$3", project, source, repo["id"]) == nil, 409, "This repository is already linked to a source in this project") {
				return nil
			}
			if !repair {
				return githubRecoveryResult("repairable", repo, revision, pin)
			}
			payload := githubRepositoryWithAliases(repo, githubRecoveryAlias(repo, previousURL), pin)
			db.Exec("insert into orka.source_repositories(project_id,source_id,repository,revision) values($1,$2,$3,$4) on conflict(project_id,source_id) do update set repository=excluded.repository,revision=excluded.revision", project, source, payload, revision+1)
			g.event(db, project, source, user, "repair-source", Object{"repositoryId": repo["id"], "revision": revision + 1})
			return githubRecoveryResult("verified", payload, revision+1, pin)
		}
		if repair {
			db.Require(false, 409, "This source changed. Review its repository and try again.")
			return nil
		}
		verifiedURL := "https://github.com/" + remote + ".git"
		payload := githubRepositoryWithAliases(repo, githubRecoveryAlias(currentBinding, verifiedURL), pin)
		if Canonical(payload) != Canonical(currentBinding) {
			db.Exec("update orka.source_repositories set repository=$3 where project_id=$1 and source_id=$2", project, source, payload)
		}
		return githubRecoveryResult("verified", payload, revision, pin)
	})
}
