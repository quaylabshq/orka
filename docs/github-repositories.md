# Connect GitHub repositories

Choose **GitHub repository** when creating a project. After the project is
created, select a GitHub account and repository, then choose **Connect repository**.
Orka adds the source and clones it on this Mac in the same flow. First-run setup
uses the same picker. You can also add a repository later from **Settings → General
→ Source Folder → Connect repository**.

If GitHub is not connected, Orka asks you to authorize it first. Enter the code
on GitHub and confirm the account. Email/password Orka accounts can connect GitHub
too. Each environment uses one GitHub App for sign-in and repository access, with
separate user consent and repository-installation steps. If no repository access
is configured after authorization, Orka opens GitHub’s installation setup. Choose
the repositories and return to Orka to refresh the list; **I’ve configured access**
also refreshes it. Organization owners may need to approve access. Temporary connection
failures keep the same authorization code and retry until it expires. Use
**I’ve authorized GitHub** to check after returning from the browser.

The username dropdown contains **Manage GitHub access**, **Connect another
GitHub account**, and **Disconnect GitHub**. Account and repository selectors
use the same keyboard-accessible controls as other Orka settings. When a selected
repository matches a connected local folder, Orka links that source without
cloning another copy. A repository can be linked only once within a project.

The picker normally asks only for the account and repository. It shows the clone
destination, defaulting to `~/Orka/<repository>`. Open **Change location** only if
you want another directory or checkout name. A folder already connected on this
Mac stays connected and has no clone action. Existing local source folders can
use **⋯ → Link GitHub repository** without cloning again. **Use Local Folder**
keeps ordinary folder setup available.

Source rows check GitHub access automatically and show a status icon. Checks run
in the background when the app opens and daily while it remains open. Results are
stored in the account/service-specific native cache and are invalidated when the
GitHub connection or repository binding changes. Returning from GitHub rechecks
unavailable access. **Refresh access** in a row's menu can recheck explicitly.
A cached status is informational: cloning and attachment always verify current
permissions with the service. A failed refresh does not restore an older green
status. Service failures show a retry icon instead of a verified indicator.

A row needing a checkout offers **Connect**. Clone progress replaces the normal
row status; the close icon cancels the transfer. If a completed checkout could not
be attached, **Finish connecting** retries attachment without another clone.
**⋯** contains existing-folder, unlink and local-disconnect actions. Unlinking
GitHub does not remove local files.

Choose **Add local folders** to select several checkouts or scan a parent
folder. You can also use **Connect folder** beside an existing source. Each
folder has its own result. If a folder needs GitHub access, allow access
and return to the app. Orka checks that folder again. The others can sync
on their own. If you select two copies of the same repository, Orka keeps
the working connection and skips the extra checkout.

On services with automatic repository identification, Orka can remember a
repository’s GitHub ID privately when the owner has connected GitHub and has
access. That lets teammates use different folder names, SSH or HTTPS, and
reconnect after a rename or transfer. **Link GitHub repositories** also
shares repository names with the project and enables cloning. You can leave
it off for private matching.

For older connections Orka checks the previous checkout and its Git clone
record. When GitHub can verify the move, Orka reconnects the existing source
and keeps its history and queued work. It leaves Git remotes and files alone.
If more than one source fits, choose the intended one.

If Orka cannot establish the old connection, the owner can confirm the
current repository in the app. A member can choose **Ask owner** to send
the repository name without their local path. The owner can review **Folder
requests** in **Settings → General** and choose **Confirm repository** or
**Dismiss**. Keep the connection window open to resume automatically after
approval. A conflicting GitHub ID blocks the connection.

If two source entries represent the same repository, a project owner can use
**⋯ → Merge source** in **Settings → Source folders** on a service that supports
source merges. Confirm the destination to use its connection for new work and to
find both entries' shared history under one repository. Existing items keep
their original revisions and access rules. Older versions of Orka may still
display the original source in their repository list.

When access is missing, the row offers **Request access**. Add a reason and send
it to project Owners; follow the request in **Settings → Members → Repository
access requests**. Owner review coordinates a GitHub administrator's grant and
never grants code access itself. Returning to Orka checks access again. If you
already have repository membership, expand **Already have repository access?** to
manage the App's permission or request organization approval. In the picker,
**Can’t find a repository?** provides the same help. Account switching and GitHub
disconnection live in the picker's account menu rather than the General screen.

Cloning uses system Git, isolated configuration and temporary credentials. It
never overwrites an existing destination, changes global Git credentials or runs
dependency/setup scripts. Install Git or Apple's Command Line Tools if needed.
Submodules and Git LFS may need separate setup. Terminal/editor pushes use their
own Git credentials. Disconnecting preserves local checkouts; revocation cannot
remove downloaded code. Interrupted transfers restart rather than resume.

GitHub connection does not change Orka sharing or project membership.
Older/unconfigured services retain local folder setup. Operators should follow
the [shared server configuration and migration guide](../server/docs/github-repositories.md).
Both hosting modes share authorization, bindings and requests. Repository metadata
is shared with the Orka project; local paths remain on each Mac.

Source menus offer **Disconnect folder on this Mac** for local detachment.
Project owners can also **Remove source folder** when the service supports source
removal. Confirmation explains that existing files and shared history are kept;
removal stops future syncing for that source across the project. Removed sources
remain available as historical labels but disappear from connection and new
content destinations. This requires the matching updated backend; older services
keep the existing connection and disconnect behavior.
