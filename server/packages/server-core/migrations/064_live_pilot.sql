-- Confirmed by the existing account lookup. Old entries fail closed until sign-in.
alter table orka.env_profiles add column if not exists email_verified boolean not null default false;

-- Apply the same audience to saved sessions from earlier preview builds.
update orka.resources as r set payload=jsonb_set(r.payload,'{liveSession}','true')
from orka.live_rooms l
where r.project_id=l.project_id and r.id=l.room_id and not (r.payload ? 'liveSession');

-- A project can share ordinary uploads by default. A Live hash always
-- requires a readable resource, including after the session is superseded.
alter table orka.session_blob_candidates add column if not exists live_session boolean not null default false;
insert into orka.session_blob_candidates(project_id,hash,live_session)
select distinct r.project_id,f->>'hash',true from orka.resources r
cross join lateral jsonb_array_elements(r.payload->'files') f
where r.payload->>'liveSession'='true'
on conflict(project_id,hash) do update set live_session=true;
