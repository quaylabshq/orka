-- Move retired set data and governance records out of the live tables.
-- The archive follows the same project deletion lifecycle as the source rows.
create table if not exists orka.retired_environment_records(
  project_id uuid not null references orka.projects on delete cascade,
  source text not null,
  record jsonb not null
);
create index if not exists retired_environment_records_project on orka.retired_environment_records(project_id);

insert into orka.retired_environment_records
select id,'projects.policy',jsonb_build_object('env',policy->'env')
from orka.projects where policy ? 'env';
update orka.projects set policy=policy-'env' where policy ? 'env';

with moved as (
  delete from orka.member_policy where class='env' returning *
)
insert into orka.retired_environment_records
select project_id,'member_policy',to_jsonb(moved) from moved;

-- The earliest servers allowed set and resource IDs to overlap.
-- Existing resource targets keep their overrides and uncategorized requests.
with moved as (
  delete from orka.resource_access a using orka.env_sets s
  where a.project_id=s.project_id and a.resource_id=s.id
    and not exists (
      select 1 from orka.resources live where live.project_id=a.project_id and live.id=a.resource_id
    )
  returning a.*
)
insert into orka.retired_environment_records
select project_id,'resource_access',to_jsonb(moved) from moved;

-- Old item access requests could omit the category. Synthetic ENV targets
-- embedded in older requests used a memory-shaped resource.
create temporary table environment_requests on commit drop as
select r.project_id,r.id from orka.review_requests r
where r.payload->>'requestedClass'='env' or r.content->'resource'->>'kind'='env'
  or (pg_input_is_valid(r.payload->>'resourceId','uuid')
    and r.content->'resource'->>'logicalPath'='env/' || (r.payload->>'resourceId')
    and r.content->'resource'->>'kind'='memory'
    and r.content->'resource'->>'source'='shared'
    and r.content->'resource'->>'title'='ENV set'
    and r.content->'resource'->'files'='[]'::jsonb)
  or (r.payload->>'requestedClass' is null and r.payload->>'type'='access'
    and exists (
      select 1 from orka.env_sets s where s.project_id=r.project_id
        and s.id=case when pg_input_is_valid(r.payload->>'resourceId','uuid')
          then (r.payload->>'resourceId')::uuid end
        and not exists (
          select 1 from orka.resources live where live.project_id=s.project_id and live.id=s.id
        )
    ));
alter table environment_requests add primary key(project_id,id);

with moved as (
  delete from orka.notification_reads n using environment_requests r
  where n.project_id=r.project_id and n.request_id=r.id returning n.*
)
insert into orka.retired_environment_records
select project_id,'notification_reads',to_jsonb(moved) from moved;

-- The migration and its ledger entry are transactional. Enable normal
-- append-only protection again before releasing the table lock.
alter table orka.management_logs disable trigger management_log_immutable;
with moved as (
  delete from orka.management_logs l
  where l.payload->>'category'='env' or l.payload->>'action'='env.replaced'
    or exists (
      select 1 from environment_requests r where r.project_id=l.project_id
        and r.id=case when pg_input_is_valid(l.payload->>'requestId','uuid')
          then (l.payload->>'requestId')::uuid end
    )
  returning l.*
)
insert into orka.retired_environment_records
select project_id,'management_logs',to_jsonb(moved) from moved;
alter table orka.management_logs enable trigger management_log_immutable;

with moved as (
  delete from orka.review_requests q using environment_requests r
  where q.project_id=r.project_id and q.id=r.id returning q.*
)
insert into orka.retired_environment_records
select project_id,'review_requests',to_jsonb(moved) from moved;

-- Archive dependants before the set so its delete cannot cascade away history.
-- Empty set tables also keep the previous retired server from mistaking a new
-- ordinary resource that reuses a historical ID for a retired set.
with moved as (
  delete from orka.env_headers returning *
)
insert into orka.retired_environment_records
select project_id,'env_headers',to_jsonb(moved) from moved;

with moved as (
  delete from orka.env_nonces returning *
)
insert into orka.retired_environment_records
select project_id,'env_nonces',to_jsonb(moved) from moved;

with moved as (
  delete from orka.env_sets returning *
)
insert into orka.retired_environment_records
select project_id,'env_sets',to_jsonb(moved) from moved;
