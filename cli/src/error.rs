use std::fmt;

/// What went wrong, as far as a script is concerned. Each kind has a stable exit code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Failed,
    Usage,
    SignIn,
    Desktop,
}

impl Kind {
    pub fn exit_code(self) -> i32 {
        match self {
            Kind::Failed => 1,
            Kind::Usage => 2,
            Kind::SignIn => 3,
            Kind::Desktop => 4,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Kind::Failed => "failed",
            Kind::Usage => "usage",
            Kind::SignIn => "sign_in_required",
            Kind::Desktop => "desktop_owns_sync",
        }
    }
}

#[derive(Debug)]
pub struct Error {
    pub kind: Kind,
    pub message: String,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn failed(message: impl Into<String>) -> Self {
        Self {
            kind: Kind::Failed,
            message: message.into(),
        }
    }

    pub fn usage(message: impl Into<String>) -> Self {
        Self {
            kind: Kind::Usage,
            message: message.into(),
        }
    }

    pub fn sign_in(message: impl Into<String>) -> Self {
        Self {
            kind: Kind::SignIn,
            message: message.into(),
        }
    }

    pub fn desktop(message: impl Into<String>) -> Self {
        Self {
            kind: Kind::Desktop,
            message: message.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<String> for Error {
    fn from(message: String) -> Self {
        Self::failed(message)
    }
}

impl From<&str> for Error {
    fn from(message: &str) -> Self {
        Self::failed(message)
    }
}

/// Whether `text` may hold a secret, which no error repeats: a link, whose
/// token may be its access, a token, or a thencee ticket or credential.
pub fn may_hold_secret(text: &str) -> bool {
    let text = text.trim();
    text.contains("://")
        || text.starts_with("thencee_")
        || (text.len() >= 32
            && text
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')))
}
