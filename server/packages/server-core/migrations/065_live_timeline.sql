-- Keep expanded tool details out of the directory and the durable transcript.
create table if not exists orka.live_timeline (
  project_id uuid not null,
  room_id uuid not null,
  payload jsonb not null,
  primary key (project_id, room_id),
  foreign key (project_id, room_id) references orka.live_rooms on delete cascade
);

create or replace trigger live_timeline_event after insert or update on orka.live_timeline
for each row execute function orka.live_project_event('change');

-- Preserve the immutable insertion order when a writer moves a queued item.
alter table orka.live_commands add column if not exists sort_key bigint;
