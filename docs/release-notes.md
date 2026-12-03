# Release notes

## Unreleased

### Project sharing

Memories and Skills default to automatic sharing when you create or join a
project. Plans and Sessions default to **Only when asked**. Changes in
**Settings → General → Sharing** save on selection. Local browsing and
authorized incoming sync, including skill installation, continue with
**Only when asked**.

### Session redaction

Session redaction now also covers credential names with hyphens, such as `client-secret` or `X-Api-Key`, and quoted fields such as `"password"` that follow an unmatched quote on the same line, as in a pasted error message. A session with such a value gets a new hash on its next scan and uploads once more as a redacted revision. Earlier revisions on the server are unchanged, so rotate any credential that was shared.

### Local session storage

Browsing native sessions keeps a local index and reads the original transcript on demand. Orka saves a transcript snapshot when it needs exact bytes for sharing, an upload, or offline work. The desktop includes an [offline cleanup command](desktop-updates.md#reclaiming-old-session-snapshots) that reports reclaimable disk space before applying any changes.

### Devices

If you clear Orka’s local data or reinstall it, the same Mac now reuses its entry in Settings → Devices. If your Mac was first registered on an older version, the first reset after upgrading can leave two entries. Later resets reuse the new entry. On updated services, the older entry disappears from the list 30 days after its last sync.

With an updated service, you can see your computer name in your account’s Devices list. Other project members see “Mac”.
