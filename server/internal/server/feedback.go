package server

import (
	"context"
	"log"
	"net/http"
	"strings"
)

const feedbackTool = "get-feedback"
const feedbackPath = "/v2/feedback"
const feedbackClientHeader = "X-Orka-Feedback-Client"
const feedbackPageSize = 40

type feedbackCaller struct {
	user, client string
	// A nil project set represents the local broker's signed-in account.
	// Hosted callers pass their consented active projects separately.
	projects []string
}

func localFeedbackClient(r *http.Request) string {
	values := r.Header.Values(feedbackClientHeader)
	if len(values) == 1 && includes([]string{"claude", "codex", "opencode", "antigravity"}, values[0]) {
		return values[0]
	}
	return "unknown"
}

func logFeedbackCall(user, project, client string) {
	log.Printf("mcp_call %s", jsonBytes(Object{
		"user": user, "team": project, "tool": feedbackTool,
		"client": client, "ownerIds": []string{},
	}))
}

func (a *API) submitFeedback(ctx context.Context, caller feedbackCaller, input any) (any, error) {
	var project string
	defer func() { logFeedbackCall(caller.user, project, caller.client) }()
	parsed, err := ValidateContract("mcp:"+feedbackTool, input)
	if err != nil {
		return nil, bad("Invalid feedback arguments. Check the tool schema.")
	}
	fields := object(parsed)
	body, note := text(fields["text"]), text(fields["context"])
	if strings.ContainsRune(body, 0) || strings.ContainsRune(note, 0) {
		return nil, bad("Invalid feedback text or context")
	}
	requested := strings.ToLower(text(fields["projectId"]))
	return a.Store.transaction(ctx, func(q *Queries) any {
		destinations := q.Rows(`select p.id from orka.projects p
			join orka.members m on m.project_id=p.id and m.user_id=$1
			where p.archived_at is null and p.deleted_at is null
			and ($2::text[] is null or p.id=any($2::text[]::uuid[]))
			and ($3='' or p.id=nullif($3,'')::uuid)
			order by p.id limit 2 for share of p,m`, caller.user, caller.projects, requested)
		if !q.Require(len(destinations) > 0, http.StatusNotFound, "No feedback destination is available for this connection") ||
			!q.Require(len(destinations) == 1, http.StatusBadRequest, "Choose a project with list_projects and pass its projectId") {
			return nil
		}
		project = text(destinations[0]["id"])
		q.Exec(`insert into orka.feedback (id,project_id,user_id,client,text,context)
			values ($1,$2,$3,$4,$5,nullif($6,''))`, newID(), project, caller.user, caller.client, body, note)
		return Object{"message": "Feedback sent to your Orka project.", "projectId": project}
	})
}

func (s *Store) dashboardFeedback(ctx context.Context, user, cursor string) (any, error) {
	if cursor != "" && !validUUID(cursor) {
		return nil, bad("Invalid feedback cursor")
	}
	return s.read(ctx, func(q *Queries) any {
		rows := q.Rows(`with visible_projects as (
			select p.id,p.name from orka.projects p join orka.members m on m.project_id=p.id and m.user_id=$1
			where p.archived_at is null and p.deleted_at is null
		)
		select f.id,f.project_id as "projectId",p.name as "projectName",f.user_id as "userId",
			coalesce(u.display_name,'Orka member') as "userName",f.client,f.text,f.context,f.created_at as "createdAt"
		from orka.feedback f join visible_projects p on p.id=f.project_id
		left join orka.profiles u on u.user_id=f.user_id
		where $2='' or (f.created_at,f.id) < (
			select previous.created_at,previous.id from orka.feedback previous
			join visible_projects on visible_projects.id=previous.project_id where previous.id=nullif($2,'')::uuid
		)
		order by f.created_at desc,f.id desc limit $3`, user, cursor, feedbackPageSize+1)
		var next any
		if len(rows) > feedbackPageSize {
			rows = rows[:feedbackPageSize]
			next = rows[len(rows)-1]["id"]
		}
		return Object{"items": rows, "nextCursor": next}
	})
}
