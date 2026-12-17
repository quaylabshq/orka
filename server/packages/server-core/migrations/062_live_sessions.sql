-- The ordinary compact session is durable. These rows only serve Live.
create table if not exists orka.live_rooms (
  project_id uuid not null,
  room_id uuid not null,
  source_resource_id uuid not null,
  owner_id uuid not null,
  device_id uuid not null,
  creation_hash text not null,
  state text not null check (state in ('working','idle','approval')),
  control text not null check (control in ('watch','steer','redirect')),
  turn_id text,
  partial text,
  collaborate boolean not null,
  blocked uuid[] not null default '{}',
  cursor integer not null check (cursor between 1 and 50000),
  created_at timestamptz not null default clock_timestamp(),
  updated_at timestamptz not null default clock_timestamp(),
  ended_at timestamptz,
  primary key (project_id,room_id),
  foreign key (project_id,room_id) references orka.resources(project_id,id) on delete cascade
);
create index if not exists live_directory on orka.live_rooms(project_id,updated_at desc);
create unique index if not exists live_source on orka.live_rooms(owner_id,source_resource_id) where ended_at is null;

create table if not exists orka.live_messages (
  project_id uuid not null,
  room_id uuid not null,
  position integer not null,
  message jsonb not null,
  primary key (project_id,room_id,position),
  foreign key (project_id,room_id) references orka.live_rooms on delete cascade
);
create unique index if not exists live_attribution on orka.live_messages(project_id,room_id,(message->>'commandId'))
  where message->>'commandId' is not null;

create table if not exists orka.live_commands (
  project_id uuid not null,
  room_id uuid not null,
  id uuid not null,
  position bigint generated always as identity,
  author_id uuid not null,
  author_name text not null,
  prompt text not null,
  initial_hash text not null,
  revision integer not null default 1,
  status text not null default 'queued' check (status in
    ('queued','steering','claimed','sent','failed','unknown','expired','canceled')),
  turn_id text,
  due_at timestamptz,
  primary key (project_id,room_id,id),
  foreign key (project_id,room_id) references orka.live_rooms on delete cascade
);
create index if not exists live_queue on orka.live_commands(project_id,room_id,position);
create unique index if not exists live_steer on orka.live_commands(project_id,room_id) where status='steering';
create unique index if not exists live_dispatch on orka.live_commands(project_id,room_id) where status in ('claimed','unknown');
