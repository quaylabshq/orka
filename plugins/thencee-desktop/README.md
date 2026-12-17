# Thencee desktop plugin package

Thencee desktop installs the [Thencee plugin](../thencee/README.md) for Codex, Claude Code, OpenCode, Pi and Antigravity, and chooses how each assistant connects:

- **Hosted MCP.** The assistant connects to the service itself, and you sign in from the assistant. Codex and Claude Code connect this way when the service offers Hosted MCP for them, as Thencee Cloud does, and so do OpenCode, Pi and Antigravity when the service offers it for that assistant.
- **Local connector.** The assistant connects through the running Thencee desktop and uses the account signed in there. Any assistant that the service doesn't offer Hosted MCP for connects this way.

This folder holds what only the desktop install uses: the local connector's launcher, the context plugins for OpenCode and Pi, Codex's listing details, and the packager. The skills, icon and Claude manifest come from the [plugin folder](../thencee). [Access and tools](../thencee/README.md#access-and-tools) lists the tools each connection offers.

Assistants register the desktop install as `orka`: the plugin, its `orka` server, and its folders and files in each assistant. Thencee desktop finds, updates and signs out its installs by those names, so they are unchanged and the commands below use them.

## Connect

1. Install an updated Thencee desktop and sign in. For Hosted MCP, Thencee desktop writes the URL the service advertises at `/v2/instance` into the plugin. The local connector needs `desktopConnector: 1` for shared tools.
2. In the default Thencee profile, open **Settings → Connections** and select **Install** next to the assistant you want to set up. If prompted to update the local plugin package first, select **Update plugin**, then install. Reopen the assistant when installation completes. OpenCode, Pi and Antigravity have their own steps in [Connect OpenCode](#connect-opencode), [Connect Pi](#connect-pi) and [Connect Antigravity](#connect-antigravity).
3. With Hosted MCP, sign in from the assistant. It opens a browser where you sign in to Thencee, choose the projects and data it can use, and approve. In Claude Code, run `/mcp` if it asks you to sign in. With the local connector, review the account, service and requested permissions in Thencee and choose **Allow connection**. A local connection without a verified assistant can open **Settings → Connections → Review request**.

### Hosted MCP

Each assistant keeps its own Hosted MCP sign-in, separate from Thencee desktop's. The [plugin guide](../thencee/README.md#hosted-mcp) says how long it lasts and where to manage it.

When you sign out of Thencee desktop, sign in as another account, or switch to another service, Thencee signs each assistant that it connected through Hosted MCP out of Thencee, so that its next Thencee call asks you to sign in and the approval shows the account you use now. It runs the assistant's own command: `codex mcp logout orka`, `claude mcp logout plugin:orka:orka`, `opencode mcp logout orka` or `pi mcp logout orka`. A new service, chosen in Settings or on the sign-in screen, also moves each assistant whose connector it changes, as **Update plugin** does, and that assistant signs out before and after the move, so that neither service keeps its sign-in. If the sign-out before the move fails, the sign-in to the service it left stays until the assistant moves back to that service, which signs it out. Antigravity has no such command, so **Settings → Connections** asks you to sign out of Thencee there from **MCP Servers → Sign Out**, and names the command for any other assistant whose sign-out failed. Select **Done** once you have. Thencee doesn't sign out an assistant in which you turned Thencee off, so sign it out yourself when you turn Thencee back on there. An assistant that is running may keep its sign-in until you reopen it. This happens in the default Thencee profile only, where Thencee sets up the assistants. Signing in again as the same account after your session ends signs nothing out.

### Local connector

```text
Assistant → local stdio bridge → running Thencee desktop → Thencee API
                                   ├─ signed-in account / Keychain
                                   ├─ connector approval and scopes
                                   └─ local files, skills and sync
```

The plugin starts the bridge through its bundled `libexec/thencee-mcp` script, which finds the installed Thencee app without starting it. It checks, in order:

1. `ORKA_PLUGIN_BIN`, if set. It must be an absolute path to the Thencee executable, otherwise the script stops with an error.
2. The path Thencee desktop records for the current profile when it opens or starts the bridge. Thencee only records a packaged app, not a copy running from a disk image, App Translocation or a development build. Desktops before this plugin release do not record it.
3. `/Applications/Thencee.app`, then `~/Applications/Thencee.app`, then an `Orka.app` from before the app was renamed, in the same two folders.
4. Spotlight results for the Thencee bundle ID inside `/Applications`, then `~/Applications`. Results anywhere else are ignored.

Every candidate must be a `portable-workspace-mac` or `orka-desktop` executable. Inside an app bundle, the bundle ID must be Thencee's, and anything under Thencee's update folder (`com.orka.updates`) is skipped. Apps found in steps 3 and 4 must also pass `/usr/bin/codesign --verify --deep --strict` against Thencee's Developer ID requirement (Thencee's team ID and bundle ID). That verifies the whole bundle, including the `portable-workspace-mac` helper the script runs, so unsigned, ad-hoc, modified or differently signed copies are skipped. If `codesign` is unavailable, those steps find nothing. The first two steps don't check the signature, so an explicit override or a recorded development app still works. If nothing matches, the script prints an error and exits. Thencee desktops before this plugin release don't record their location, so if one of those lives outside the two Applications folders, set `ORKA_PLUGIN_BIN`.

The bridge forwards requests over a private, profile-local Unix socket. The desktop executes local tools and calls the API with its own session for shared tools. Desktop credentials stay in Thencee.

When the service offers Hosted MCP, a Codex or Claude Code local connector left from an earlier install stops with a message to update the plugin in **Settings → Connections**. OpenCode's and Antigravity's stop only once Thencee has moved that assistant to the service's Hosted MCP, and only while its `orka` server is still that one, so a setup Thencee hasn't updated keeps working. For Antigravity, that is the plugin's connector, which Antigravity names `orka_orka`, and the message says to reopen Antigravity and sign in to it. The local connector checks the service before running a tool, so the service must be reachable. Running the update again retries a failed switch as well as installing a new version. Thencee can't verify Pi by its signature, so Pi's local connector never stops, and **Update plugin** replaces the one Thencee added.

Thencee remembers the selected access for Codex, Claude Code, Claude, OpenCode and Antigravity when macOS verifies the app's signing identity. Reopening a verified assistant restores those same permissions for the same Thencee account and service. Other setups can still connect with approval for the running assistant. If a returning verified assistant needs attention, Thencee shows a quiet toast with a link to **Connections**. Existing process-only approvals stay valid for their original connection. Review one fresh request to save access across restarts.

**Settings → Connections** shows pending requests, active sessions and saved access when an assistant is closed. Revoking access, signing out, or switching account or service invalidates the old grant and its sessions, even after switching back. To change approved access, revoke the grant, reconnect from the assistant, and review the new request with the desired scopes.

The local connector's `get_connection_status` works before approval and reports if Thencee is closed or busy, without exposing project content. Background project syncs don't delay registration. Registration waits a few seconds for an account-wide sync, a retry of a single project, an account change or another operation on the whole workspace. While Thencee is closed or still busy, the status is `unavailable` or `busy` and has no `connection`. The connector keeps retrying and connects on a later call, without restarting the assistant.

Tools that the Thencee service answers, and `get_sync_status`, don't wait for syncs. `share_selected`, and listing, previewing and installing a project's skills, run beside other projects' syncs. While that project syncs, or Thencee works on the whole workspace, they wait up to a few seconds, then report that Thencee is busy. Listing or previewing memories, sessions and plans, a consumer's preview or share, installing a skill into an assistant's own skills folder, `retry_sync` and `repair_sync` need the whole workspace, so any sync makes them wait the same way.

### Update from Thencee desktop

Open **Settings → Connections** and select **Update plugin** when an update is available. Thencee applies the package bundled with your desktop build to existing Codex and user-scope Claude Code installs from Thencee’s local `orka-production` marketplace, and to the OpenCode, Pi and Antigravity setups it installed. This works wherever Thencee is installed and requires the assistant’s plugin-management CLI to be available. Packages up to 0.3.3 that point at `/Applications/Orka.app` are updated to the bundled resolver.

Plugin 0.4.0 names the skills `thencee-*`. The update takes away the `orka-*` skills Thencee installed, except a skill folder you changed in OpenCode, Pi or Antigravity, which stays beside the new one until you delete it.

After the update, reopen the assistants shown as updated to load the new skills. For Pi, restart it or run `/reload`. If the update moved an assistant between Hosted MCP and the local connector, Settings says what to do next: sign in once from the assistant, or approve its request in Thencee. While Thencee runs from a disk image, a switch can wait until you move Thencee to Applications, and the assistant's row says so. For a disabled Codex plugin, enable it in Codex if you want Thencee to update it. Claude Code keeps its current enabled or disabled state. Installs from other sources can be updated through their original marketplace.

If you still have plugin 0.2.0, replace it from Thencee Settings. A remaining remote `orka` plus local `orka_local` pair indicates the old package and can cause repeated OAuth startup errors against retired endpoints.

Closing the main window keeps Thencee available through its menu bar. Explicit Quit stops the broker. Open Thencee to use the local connector after Quit.

## Connect Pi

Pi connects through Hosted MCP when the service offers it for Pi, and through the local connector otherwise. Use Pi 1.6.0 or later. Sign in to Thencee desktop first. In the default Thencee profile, open **Settings → Connections** and select **Install** next to Pi. That one action:

- writes Thencee's context extension to `extensions/orka/index.ts` in Pi's agent folder (`PI_CODING_AGENT_DIR`, or `~/.pi/agent`), with an `orka-hook.json` file beside it that names the Thencee app and profile;
- registers the `orka` server by running Pi's own `pi mcp add orka --exposure direct`, with `--url` and the service's Hosted MCP URL, or with the local connector's command. `pi mcp add` replaces the whole entry, so Thencee replaces an `orka` server only when it is Thencee's and no longer fits: one that runs the Thencee app for your profile, even one you added by hand or one from before you moved the app, once the service offers Hosted MCP for Pi or the app moves, or the remote server Thencee added, after the service's Hosted MCP moves or stops accepting Pi. A remote `orka` server already at the service's Hosted MCP URL counts as Thencee's. An `orka` server you turned off stays as it is, and so does any other;
- copies the workflow skills into `skills/` in the same folder.

If another server in Pi's `mcp.json` already connects to the service's Hosted MCP, such as one you added under another name, **Install** and **Update plugin** name it and change nothing. Remove that server from Pi's configuration, then try again.

Without a record of its setup, such as before the first **Install** or after **Remove**, Thencee can't tell a remote `orka` server you added from one it added for another service. **Install** then stops at a remote `orka` server other than the service's Hosted MCP for Pi and changes nothing, so that Pi isn't left on another service. Remove that server from Pi's configuration, then install again.

Thencee never edits Pi's `mcp.json` itself and doesn't use `pi install`. Installing again leaves an unchanged setup alone. Pi loads extensions only when it starts, so restart Pi, or run `/reload` in a session that is already open.

With Hosted MCP, run `pi mcp login orka`. It opens a browser where you sign in to Thencee, choose what Pi can use, and approve. `pi mcp list` then shows Thencee's tools. With the local connector, ask Pi to check the Thencee connection, then approve the live session in Thencee under **Settings → Connections → Review request**. Thencee can't verify Pi by its signature, so an approval lasts only while that Pi process runs. Start with read access if you only need project context.

Thencee uses `PI_CODING_AGENT_DIR` only when Thencee itself was started with it. Thencee opened from the Finder or the Dock doesn't see variables set in your shell, so it uses `~/.pi/agent`.

The context extension gives Pi the same automatic context as Claude Code and Codex hooks, with either connector. When a session starts and on each prompt, it asks Thencee for matching shared memory and adds it to the conversation as a hidden message, which Pi keeps for later turns and resumed sessions. Thencee's transcript view doesn't show that message, but it is saved in Pi's session file, so sharing the complete Pi session includes it. Like a Claude Code transcript, a shared Pi session lists the memories Thencee delivered into it, so the service shows it only to people who can read those memories. A Pi started from another Pi, such as a subagent, gets none. If Thencee is slow or fails, the prompt continues without context after at most three seconds. Pi sends all added context with every request, so Thencee adds at most 16,000 bytes to one Pi session, and a resumed session doesn't receive again what it already holds. After that, Pi can still ask Thencee's tools for task-specific context.

**Update plugin** also refreshes the Pi setup, including the app path if Thencee has moved, and the connector when the service starts or stops offering Hosted MCP for Pi or moves its Hosted MCP address. A skill folder that differs from Thencee's copy, because you edited it or copied it there yourself, is left as it is, and Thencee lists what it kept. **Remove** deletes the files Thencee wrote, except any you have changed since, and lists what it left. It runs `pi mcp remove orka` first while the `orka` entry is Thencee's, turned on or off: one that runs Thencee for your profile, including from an earlier location, or Thencee's remote server. If a file then can't be removed, **Update plugin** adds the connector back. An entry that runs anything else, Thencee for another profile, or a remote server you pointed at another URL, stays. If you delete the entry yourself, Thencee leaves it deleted: Pi still shows as up to date and **Install** isn't offered. To add it back, select **Remove**, then **Install**. Restart Pi or run `/reload` after an update or removal.

`skills/` and `extensions/` can be links to folders you own, as dotfile setups often make them, but not into a folder another assistant reads, such as `~/.agents/skills`, OpenCode's configuration folder, `~/.gemini`, `~/.claude` or `~/.codex`, where Thencee's Pi skills would load in that assistant too. Thencee doesn't follow any other link in its folders. If one is in the way, **Install** and **Remove** say which one to move away. **Remove** still deletes the files it can reach and the connector, and keeps its record of the rest, so you can select **Remove** again after you move that link.

If you followed earlier instructions that ran `pi install` on the extracted Thencee plugin, run `pi remove /absolute/path/to/extracted/orka` after installing, so Pi doesn't load two copies of the skills. The `orka` connector you added then keeps working. If it runs the Thencee app, Thencee treats it as its own, so on a service that offers Hosted MCP for Pi, **Install** replaces it with the remote server. Otherwise Thencee leaves it as it is.

**Install** is the supported way to add the skills and automatic context. If you can't use it, for example with a named Thencee profile, you can register just the bridge by hand:

```sh
pi mcp add orka --exposure direct -- \
  /Applications/Thencee.app/Contents/MacOS/portable-workspace-mac --orka-plugin
```

For a named Thencee profile, append `--profile <name>` after `--orka-plugin`. On a service that offers Hosted MCP for Pi, add the remote server instead: run `pi mcp add orka --url` with the `hostedMcpServer.url` from the service's `/v2/instance` and `--exposure direct`, then `pi mcp login orka`. Pi then has Thencee's tools, but not the workflow skills or automatic context. To remove it, run `pi mcp remove orka`.

Pi can fetch existing shared memories, skills, and sessions. Thencee lists Pi's own sessions whether or not this setup is installed; see [Pi session discovery and sharing](../../docs/session-compatibility.md#pi-session-discovery-and-sharing).

## Connect OpenCode

OpenCode connects through Hosted MCP when the service offers it for OpenCode, and through the local connector otherwise. Use OpenCode 2.4 or later, either the `opencode` CLI or the OpenCode desktop app. Sign in to Thencee desktop first. In the default Thencee profile, open **Settings → Connections** and select **Install** next to OpenCode. That one action:

- writes Thencee's context plugin to `plugins/orka/index.ts` in OpenCode's global configuration folder (`$XDG_CONFIG_HOME/opencode`, or `~/.config/opencode`), with an `orka-hook.json` file beside it that names the Thencee app and profile;
- registers the `orka` server by running the OpenCode CLI's own `mcp add --global orka`, with `--url` and the service's Hosted MCP URL, or with the local connector's command. Thencee replaces an `orka` server only when it is Thencee's and no longer fits: its local connector once the service offers Hosted MCP for OpenCode, one that runs Thencee from an earlier location, such as before you moved the app, or the remote server Thencee added, after the service's Hosted MCP moves or stops accepting OpenCode. A remote `orka` server already at the service's Hosted MCP URL counts as Thencee's. An `orka` server you turned off stays as it is, and so does any other;
- copies the workflow skills into `skills/` in the same folder, where only OpenCode loads them.

If another server in OpenCode's global configuration already connects to the service's Hosted MCP, such as one you added under another name, **Install** names it and changes nothing. Remove that server from OpenCode's configuration, then install again.

Without a record of its setup, such as before the first **Install** or after **Remove**, Thencee can't tell a remote `orka` server you added from one it added for another service. **Install** then stops at a remote `orka` server other than the service's Hosted MCP for OpenCode and changes nothing, so that OpenCode isn't left on another service. Remove that server from OpenCode's configuration, then install again.

Thencee never edits OpenCode's configuration files itself and never reads OpenCode's database. Installing again leaves an unchanged setup alone. If only the OpenCode desktop app is installed, Thencee uses the CLI inside it. Reopen OpenCode. If it doesn't show the `orka` server, restart its background service with `opencode service restart`, or with the app's CLI (`/Applications/OpenCode.app/Contents/Resources/opencode-cli`) if you use the app, which can leave that service running after you quit it.

With Hosted MCP, run `opencode mcp auth orka`. It opens a browser where you sign in to Thencee, choose what OpenCode can use, and approve. `opencode mcp list` then shows `orka` as connected. With the local connector, ask OpenCode to check the Thencee connection, then approve the request in Thencee under **Settings → Connections → Review request**. Thencee recognizes the app and the standalone CLI as OpenCode, so access you approve is remembered for either.

The context plugin gives OpenCode the same automatic context as Claude Code and Codex hooks, with either connector. On each prompt it asks Thencee for matching shared memory and adds it to that message, so later turns and restarts keep it. Subagent sessions are skipped. If Thencee is slow or fails, the prompt continues without context after at most three seconds. OpenCode keeps all added context for the life of a session, so Thencee adds at most 16,000 bytes to one OpenCode session. After that, OpenCode can still ask the bridge for task-specific context.

**Update plugin** also refreshes the OpenCode setup, including the app path if Thencee has moved, and the connector when the service starts or stops offering Hosted MCP for OpenCode. A skill folder that differs from Thencee's copy, because you edited it or copied it there yourself, is left as it is, and Thencee lists what it kept. **Remove** deletes the files Thencee wrote, except any you have changed since, and lists what it left. OpenCode has no command that removes an MCP server, so the `orka` entry stays in your OpenCode configuration until you delete it there. If you delete it yourself, Thencee leaves it deleted: OpenCode still shows as up to date and **Install** isn't offered. To add it back, select **Remove**, then **Install**.

`skills/` and `plugins/` can be links to folders you own, as dotfile setups often make them, but not into a folder another assistant reads, such as `~/.agents/skills`, Pi's agent folder, `~/.gemini`, `~/.claude` or `~/.codex`, where Thencee's OpenCode skills would load in that assistant too. Thencee doesn't follow any other link in its folders. If one is in the way, **Install** and **Remove** say which one to move away. **Remove** still deletes the files it can reach and keeps its record of the rest, so you can select **Remove** again after you move that link.

If you followed earlier instructions that copied Thencee's skills into `~/.agents/skills/`, delete those `thencee-*` or `orka-*` folders after installing. Codex reads that folder too, and OpenCode would otherwise load both copies.

**Install** is the supported way to add the skills and automatic context, because Thencee keeps track of the files it writes under its own names. If you can't use it, for example with a named Thencee profile, you can register just the bridge by hand:

```sh
opencode mcp add --global orka -- \
  /Applications/Thencee.app/Contents/MacOS/portable-workspace-mac --orka-plugin
```

If you installed only the OpenCode desktop app, there is no `opencode` command on your `PATH`, so use `/Applications/OpenCode.app/Contents/Resources/opencode-cli` in its place. For a named Thencee profile, append `--profile <name>` after `--orka-plugin`. On a service that offers Hosted MCP for OpenCode, you can instead run `opencode mcp add --global orka --url` with the `hostedMcpServer.url` from the service's `/v2/instance`, then `opencode mcp auth orka`. OpenCode then has Thencee's tools, but not the workflow skills or automatic context. Don't copy Thencee's skill or plugin files into OpenCode's configuration folder yourself. **Install** keeps a skill folder you copied instead of updating it, and stops if it finds a plugin file Thencee didn't write. To remove a manual setup, delete the `orka` entry in `~/.config/opencode/opencode.json`.

## Connect Antigravity

Antigravity connects through Hosted MCP when the service offers it for Antigravity, and through the local connector otherwise. Sign in to Thencee desktop first. In the default Thencee profile, open **Settings → Connections** and select **Install** next to Antigravity. Thencee lists Antigravity once the `agy` CLI or the Antigravity app is installed, or once Antigravity has created its own folders in `~/.gemini`. That one action writes one global plugin, `~/.gemini/config/plugins/orka/`, the folder the Antigravity app, IDE and CLI load plugins from:

- `hooks.json` runs Thencee when a conversation starts, before each model call and when a turn stops;
- `mcp_config.json` adds Thencee's connector, which Antigravity names `orka_orka`: the service's Hosted MCP URL as `serverUrl`, or the bridge. If `~/.gemini/config/mcp_config.json` already has a turned-on `orka` server that is that connector, Thencee leaves that one in charge and adds no second connector: with Hosted MCP, one at the service's Hosted MCP URL, and with the bridge, one that runs this Thencee app for your profile, such as one you added with `agy mcp add`. Any other `orka` server there doesn't count, so the plugin's connector is added;
- `skills/` holds the workflow skills, beside `plugin.json`, its icon, and an `orka-hook.json` file that records what Thencee wrote.

With Hosted MCP, a turned-on `orka` server in `~/.gemini/config/mcp_config.json` that runs Thencee's local connector for your profile, from this Thencee app or one at another location, such as one you added by hand before, would show beside the plugin's. Thencee takes it away by running `agy mcp remove orka`. If it can't, because the `agy` CLI isn't installed or the file has comments, which `agy mcp` doesn't read, **Install** and **Update** stop before changing anything and say to remove `orka` from that file. If `agy` runs but fails, or leaves the server, the plugin's files are already in place, so while the server is still there Antigravity lists both, until the next **Update** takes it away or you remove it. If another server there already connects to the service's Hosted MCP, such as one you added under another name, **Install**, and an **Update** that moves Thencee's connector, name it and change nothing. Remove that server, then try again. Thencee never edits that file itself, or `~/.gemini/config/config.json`, where Antigravity keeps whether a plugin is turned on. Installing again leaves an unchanged setup alone.

With Hosted MCP, reopen Antigravity and sign in to its `orka_orka` server: in the CLI, `/mcp` lists it under Plugins as `[Auth Needed]` until you do, and in the app it is on the Thencee plugin's page. Sign in to Thencee in your browser, choose what Antigravity can use and approve, then paste the code you are shown into Antigravity. With the local connector, reopen Antigravity, ask it to check the Thencee connection, then approve the request in Thencee under **Settings → Connections → Review request**.

The hooks give Antigravity the same automatic context as Claude Code and Codex hooks. A new conversation learns how to ask Thencee for more, and the first model call of each turn gets the shared memory that matches your prompt, as a system message that Antigravity keeps in the conversation. A conversation Thencee hasn't reached before, such as one resumed with `agy --conversation`, which starts no session, first gets what a resumed Claude Code session gets. Later model calls in a turn and subagents get nothing. If Thencee is slow or fails, Antigravity stops waiting for it after five seconds and the turn continues without context. Antigravity sends all added context with every request, so Thencee adds at most 16,000 bytes to one conversation. After that, Antigravity can still ask Thencee's server for task-specific context. Like a Claude Code transcript, a shared Antigravity conversation lists the memories Thencee delivered into it, so the service shows it only to people who can read those memories.

**Update plugin** also refreshes the plugin, including the app path if Thencee has moved, moves the plugin's connector when the service starts or stops offering Hosted MCP for Antigravity, and adds or takes away the plugin's connector when such an `orka` server leaves or joins `~/.gemini/config/mcp_config.json`. **Install** and **Update** write Thencee's own plugin files, `plugin.json`, `hooks.json`, `mcp_config.json` and the icon, exactly as Thencee ships them and replace them even if you edited them, because Antigravity needs them that way. Only a skill folder you edited is kept as it is, and Thencee lists it. **Remove** deletes the files Thencee wrote, except any you have changed since, and lists what it left; the folder goes once it is empty. An `orka` server in `~/.gemini/config/mcp_config.json` stays until you run `agy mcp remove orka` or delete it there.

Antigravity names a plugin after its folder, so **Install** stops if `plugins/orka/` holds another plugin: a `plugin.json` Thencee didn't write, or, without one, anything other than the names of Thencee's own files, `thencee-*` or `orka-*` skill folders and Finder's `.DS_Store`. Otherwise **Install** takes the folder over by the same rules as **Update**, so a skill you edited before a **Remove** is kept. If you ran `agy plugin install` on Thencee's package, it is already installed as `orka` and **Install** says so: run `agy plugin uninstall orka` first. If you copied Thencee's skills into `~/.gemini/config/skills/` or `~/.agents/skills/` by hand, delete those `thencee-*` or `orka-*` folders after installing, so Antigravity doesn't load two copies. `plugins/` can be a link to a folder you own, but not into a folder another assistant reads, such as `~/.agents/skills`, OpenCode's configuration folder, Pi's agent folder, `~/.claude` or `~/.codex`. Thencee doesn't follow any other link in its folder. If one is in the way, **Install** and **Remove** say which one to move away.

This setup was checked with the `agy` 1.5.27 CLI: the plugin, its hooks, skills and connector load, and Thencee's context reaches the model. With `agy` 1.5.31, the plugin with its Hosted MCP connector passes `agy plugin validate --strict`, and `agy mcp remove` takes away the global server, but signing in to `orka_orka` wasn't checked. The Antigravity app and the IDE weren't checked. They load plugins from the same folder, but whether they run its hooks the same way, and which of their processes Thencee sees, is unverified. Thencee doesn't check Antigravity's version. Its hooks need the event details that CLI 1.5.4 added, so an older CLI gets Thencee's tools and skills but no automatic context.

**Install** is the supported way to add the skills and automatic context. If you can't use it, for example with a named Thencee profile, you can register just the bridge by hand:

```sh
agy mcp add orka /Applications/Thencee.app/Contents/MacOS/portable-workspace-mac --orka-plugin
```

For the Antigravity IDE or App, add the same server to its MCP config file. In the IDE, **Manage MCP Servers → View raw config** opens `~/.gemini/config/mcp_config.json`. In the App, **Customizations → Installed → MCP Servers → Copy Config File Path** gives the file's location:

```json
{
  "mcpServers": {
    "orka": {
      "command": "/Applications/Thencee.app/Contents/MacOS/portable-workspace-mac",
      "args": ["--orka-plugin"]
    }
  }
}
```

For a named Thencee profile, add `--profile <name>` after `--orka-plugin`. On a service that offers Hosted MCP for Antigravity, you can instead run `agy mcp add orka` with the `hostedMcpServer.url` from the service's `/v2/instance`, or give that URL as `serverUrl` in the file, then sign in from `/mcp`. Antigravity then has Thencee's tools, but not the workflow skills or automatic context. To remove it, run `agy mcp remove orka` or delete the entry.

OpenCode and Antigravity can fetch shared memories, skills and sessions, and both read `AGENTS.md` instructions. Thencee desktop lists OpenCode sessions and Antigravity conversations from connected folders in your Sessions collection. Share one from there, or set the project to share sessions automatically. Connecting the plugin doesn't change which sessions are shared.

## Package locally

```sh
node plugins/thencee-desktop/scripts/package.mjs artifacts/thencee-plugin-0.4.0.zip
```

This creates one ZIP containing Codex and Claude manifests, a Pi skills package manifest, desktop bridge configurations for each host, the `libexec/thencee-mcp` resolver, the OpenCode context plugin in `opencode/`, the Pi context extension in `pi/`, skills, and assets. Packaging works offline and contains no account credentials. By default the package does not name an app path. Claude Code runs `${CLAUDE_PLUGIN_ROOT}/libexec/thencee-mcp` from `.mcp.json`. Codex reads `.codex-plugin/mcp.json`, which runs `./libexec/thencee-mcp` with `"cwd": "."`; Codex resolving that `cwd` to the installed plugin root was verified on Codex 0.171.0-alpha. Codex forwards `ORKA_PLUGIN_BIN` and `ORKA_PROFILE` through the config's `env_vars`, so set them in the environment Codex starts from. Other hosts only pass them on if they forward the environment. The resolver lives in `libexec/` because Claude Code adds a plugin's `bin/` to its Bash tool's `PATH`. To bake in one executable instead, for example an isolated development app/profile:

```sh
node plugins/thencee-desktop/scripts/package.mjs artifacts/thencee-dev.zip /absolute/path/to/orka-desktop demo-profile
```

A profile only selects the desktop instance; it never supplies account authority. The package always holds the local connector: URL arguments and `--remote-only` are rejected. For Hosted MCP, Thencee desktop rewrites the Codex and Claude Code manifests with the service's URL when it installs the plugin. The remote MCP and OAuth routes that plugin 0.2.0 used are retired and return HTTP 410; replace that plugin from Thencee Settings. Older API services produce an explicit upgrade error for shared tools.

For Claude Code:

```sh
unzip artifacts/thencee-plugin-0.4.0.zip -d artifacts/thencee-plugin
claude plugin validate artifacts/thencee-plugin/orka --strict
claude --plugin-dir artifacts/thencee-plugin/orka
```

Run `bun run test:plugin-native` against a debug build for isolated broker/bridge/account-switch acceptance. Add `--pi /absolute/path/to/pi` when running `python3 -B scripts/plugin-native-acceptance.py` to verify that Pi loads the packaged skills and discovers the bridge tools without a model call. Add `--opencode` or `--agy` with the CLI path to check that each one registers the bridge in an isolated home. With `--pi`, `--opencode` or `--agy`, Thencee's own setup for that assistant then runs with its CLI against the fixture service, moving the `orka` server between the bridge and Hosted MCP and stopping at a server already in the way. The native fixture separately verifies approval and revocation. Signed installation, plugin publication and production service deployment remain separate release steps.
