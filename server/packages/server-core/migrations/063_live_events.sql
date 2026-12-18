alter table orka.live_rooms
  add column if not exists permission_mode text not null default '',
  add column if not exists account_mode text not null default '',
  add column if not exists activity text not null default '',
  add column if not exists hidden uuid[] not null default '{}';

-- An owner may undo only an override created through this room. A governance
-- edit retires that right even if it writes an identical rule.
create or replace function orka.live_forget_override() returns trigger
language plpgsql as $$
begin
  update orka.live_rooms set hidden=array_remove(hidden,old.user_id)
    where project_id=old.project_id and room_id=old.resource_id and old.user_id=any(hidden);
  return null;
end;
$$;
create or replace trigger live_forget_override after update or delete on orka.resource_access
for each row execute function orka.live_forget_override();

-- Pins always reference a finalized message. Their content never enters the
-- agent queue, the compact transcript, or its saved revisions.
create table if not exists orka.live_annotations (
  project_id uuid not null,
  room_id uuid not null,
  id uuid not null,
  position integer not null,
  kind text not null check (kind in ('note','diff','excerpt')),
  author_id uuid not null,
  input_hash text not null,
  payload jsonb not null,
  created_at timestamptz not null default clock_timestamp(),
  primary key (project_id,room_id,id),
  foreign key (project_id,room_id,position) references orka.live_messages on delete cascade
);

-- PostgreSQL delivers these invalidations only on commit, including across
-- replicas. Never put identities, prompts or other content in the payload.
-- A lease renewal moves the deadline on each listener without waking clients.
create or replace function orka.live_room_event() returns trigger
language plpgsql as $$
declare
  quiet boolean := false;
begin
  if tg_op = 'DELETE' then
    perform pg_notify('orka_live',json_build_object('project',old.project_id,'room',old.room_id,'removed',true)::text);
    return old;
  end if;
  if tg_op = 'UPDATE' then
    quiet := (old.state,old.control,old.turn_id,old.partial,old.collaborate,old.blocked,old.cursor,
              old.ended_at,old.permission_mode,old.account_mode,old.activity) is not distinct from
             (new.state,new.control,new.turn_id,new.partial,new.collaborate,new.blocked,new.cursor,
              new.ended_at,new.permission_mode,new.account_mode,new.activity)
             and (old.updated_at > clock_timestamp()-interval '10 seconds') =
                 (new.updated_at > clock_timestamp()-interval '10 seconds');
    if quiet and old.updated_at = new.updated_at then
      return new;
    end if;
  end if;
  perform pg_notify('orka_live',json_build_object(
    'project',new.project_id,'room',new.room_id,'quiet',quiet,'ended',new.ended_at is not null,
    'age',floor(extract(epoch from clock_timestamp()-coalesce(new.ended_at,new.updated_at))*1000)
  )::text);
  return new;
end;
$$;
create or replace trigger live_room_event after insert or update or delete on orka.live_rooms
for each row execute function orka.live_room_event();

create or replace function orka.live_project_event() returns trigger
language plpgsql as $$
declare
  project uuid;
begin
  if tg_table_name = 'devices' then
    for project in select distinct l.project_id from orka.live_rooms l where l.device_id=old.id and l.ended_at is null
    loop
      perform pg_notify('orka_live',json_build_object('project',project,'access',true)::text);
    end loop;
    return old;
  elsif tg_table_name = 'projects' then
    project := old.id;
  else
    project := coalesce(new.project_id,old.project_id);
  end if;
  perform pg_notify('orka_live',json_build_object('project',project,'access',tg_argv[0]='access')::text);
  return null;
end;
$$;

create or replace trigger live_command_event after insert or update or delete on orka.live_commands
for each row execute function orka.live_project_event('change');
create or replace trigger live_annotation_event after insert or update or delete on orka.live_annotations
for each row execute function orka.live_project_event('change');

-- A member can lose access while watching. Recheck membership on these
-- events and let each new read apply the full resource and context policy.
create or replace trigger live_members_event after insert or update of role,knowledge_role or delete on orka.members
for each row execute function orka.live_project_event('access');
create or replace trigger live_project_access_event after update of governed,policy,role_policies,knowledge_roles,archived_at,deleted_at or delete on orka.projects
for each row execute function orka.live_project_event('access');
create or replace trigger live_member_access_event after insert or update or delete on orka.member_policy
for each row execute function orka.live_project_event('access');
create or replace trigger live_resource_access_event after insert or update or delete on orka.resource_access
for each row execute function orka.live_project_event('access');
create or replace trigger live_source_event after update of removed_at or delete on orka.project_sources
for each row execute function orka.live_project_event('access');
create or replace trigger live_resource_delete_event after delete on orka.resources
for each row execute function orka.live_project_event('access');
create or replace trigger live_resource_event after update of payload on orka.resources
for each row when (
  (new.payload->'deleted',new.payload->'contextSources',new.payload->'owner',new.payload->'sourceId')
  is distinct from (old.payload->'deleted',old.payload->'contextSources',old.payload->'owner',old.payload->'sourceId')
) execute function orka.live_project_event('access');
create or replace trigger live_device_event after delete or update of owner on orka.devices
for each row execute function orka.live_project_event('access');
