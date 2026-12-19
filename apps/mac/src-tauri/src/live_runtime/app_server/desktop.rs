//! Start the provider's own local service only on explicit desktop launch.
//! No TCP listener, third-party endpoint, login item or per-project override.
use super::*;
use std::time::Duration;

fn address(socket: &Path) -> Result<String> {
    let path = socket.to_str().ok_or(MISMATCH)?;
    // The desktop parses the first colon as the end of the Unix path.
    if !socket.is_absolute()
        || !path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
    {
        return Err("This local socket path is incompatible with the desktop app.".into());
    }
    Ok(format!("ws+unix://localhost{path}:/rpc"))
}

pub(crate) fn desktop_endpoint() -> Result<String> {
    let home = native::codex_home()?;
    let root = crate::db::home()?;
    let socket = home.join("app-server-control/app-server-control.sock");
    if !socket.try_exists().map_err(|_| MISMATCH)? {
        let mut cmd = pipe::command("codex", &root)?;
        cmd.env("CODEX_HOME", &home)
            .args(["app-server", "daemon", "start"]);
        let result = crate::session_launcher::output(&mut cmd, Duration::from_secs(25))?;
        if !result.status.success() {
            return Err(
                "Couldn’t start the local server. Check the installed CLI and try again.".into(),
            );
        }
    }
    let endpoint = pipe::local_endpoint(&home)?;
    let session = || Session::new(Protocol::Server, root.clone(), None);
    let mut local = handshake(session(), private_pipe(&root, &home)?, &home)?;
    let mut shared = handshake(session(), Pipe::shared(&home)?, &home)?;
    let account = read_account(&mut local)?;
    if !matches!(account_mode(&account), "Subscription" | "Local")
        || auth_fingerprint(&account) != auth_fingerprint(&read_account(&mut shared)?)
        || pipe::local_endpoint(&home)? != endpoint
    {
        return Err("Check that the local server uses the same signed-in account.".into());
    }
    address(&endpoint)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_transport_accepts_only_an_unambiguous_local_socket() {
        assert_eq!(
            address(Path::new("/tmp/runtime/socket")).unwrap(),
            "ws+unix://localhost/tmp/runtime/socket:/rpc"
        );
        for invalid in [
            "relative",
            "ws://host/rpc",
            "/tmp/other:/rpc",
            "/tmp/sock?url=other",
            "/tmp/name%20other",
        ] {
            assert!(address(Path::new(invalid)).is_err());
        }
    }
}
