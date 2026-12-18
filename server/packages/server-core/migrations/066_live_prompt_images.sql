-- Prompt media stays on the room queue. Expiring a room removes the media
-- with its commands, independently of the saved text transcript.
alter table orka.live_rooms
  add column if not exists supports_images boolean not null default false;
alter table orka.live_commands
  add column if not exists images text[] not null default '{}';

create or replace trigger live_media_support_event after update of supports_images on orka.live_rooms
for each row when (old.supports_images is distinct from new.supports_images)
execute function orka.live_project_event('change');
