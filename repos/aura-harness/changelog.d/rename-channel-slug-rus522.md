### Rename a channel from its edit form

##### Added

- The edit-channel form lets you change a channel's slug, with the same
  rules as a new one (1-40 characters of a-z, 0-9 and -). The form opens
  on the title as before; the slug is a Shift+Tab away. The slug of
  another listed channel is refused as you type it.
- The session checks and writes a new slug under the channel store's
  write lock, together with the rest of the edit, so two renames, or a
  rename and a new channel, can't take the same slug. When it refuses a
  slug, nothing of the edit is saved and the form opens again with
  everything you typed and the reason under the slug: another channel's
  slug, a renamed channel's former slug, or an archived channel's.

##### Changed

- A renamed channel keeps its old slug: `#old` still leads to it and no
  other channel can take it, so text that names it (posts, agents'
  histories and memories, plans) keeps pointing at the right channel. A
  channel without a project keeps working in the folder named after the
  slug it was made with. A channel may take back a slug it had.
- `ChannelStore::stage_update`, which took no lock, is replaced by
  `ChannelStore::update_with`, which commits another store's rows with
  the channel's under the write lock. `UiEvent::UpdateChannel` carries a
  `slug`, and `ChannelCommand::SlugRefused` reports a refused one.
