package server

import (
	"context"
)

const feedbackTool = "get-feedback"
const feedbackPath = "/v2/feedback"
const feedbackPageSize = 40

// Historical project submissions retain their original audience.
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
