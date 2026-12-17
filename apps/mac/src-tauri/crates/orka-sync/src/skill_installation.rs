//! Both sync modes hold the same global lock. A record from the other mode
//! can prevent a write or removal, but can never authorize one.
use std::path::{Path, PathBuf};

pub fn source(server: &serde_json::Value, account: &serde_json::Value, id: &str) -> String {
    orka_core::digest(
        serde_json::json!([server, account, id])
            .to_string()
            .as_bytes(),
    )
}

pub fn native_record(home: &Path, package: &Path) -> PathBuf {
    let key = orka_core::digest(package.to_string_lossy().as_bytes());
    home.join(".thencee")
        .join(format!("installation-{key}.json"))
}

pub fn receiver_record(home: &Path, server: &str, account: &str) -> PathBuf {
    let key = orka_core::digest(serde_json::json!([server, account]).to_string().as_bytes());
    home.join(".thencee").join(format!("skills-{key}.json"))
}
