use super::{json, Protocol, Session, SessionRedactor, Uuid, Value};
use crate::scan_cache::FileStamp;
use orka_core::paths;
use std::path::Path;

const READ: &str = "read_project_file";
const EDIT: &str = "edit_project_file";
const DENIED: &str =
    "File access was denied or the file changed. Ask the owner to review it locally.";

pub(super) fn tools() -> Value {
    let text = json!({"type":"string"});
    json!([
        {
            "type":"function","name":READ,
            "description":"Request owner approval to read a small project source file. Use a relative path.",
            "inputSchema":{"type":"object","properties":{"file_path":text},"required":["file_path"],"additionalProperties":false}
        },
        {
            "type":"function","name":EDIT,
            "description":"Request owner approval to replace one unique exact string in an existing project source file. Use a relative path.",
            "inputSchema":{"type":"object","properties":{"file_path":text,"old_string":text,"new_string":text},"required":["file_path","old_string","new_string"],"additionalProperties":false}
        }
    ])
}

pub(super) struct Approval {
    id: String,
    request: Value,
    path: String,
    #[cfg(unix)]
    stamp: FileStamp,
    input: Value,
}

fn permitted_path(root: &Path, raw: &str) -> Option<String> {
    let path = Path::new(raw);
    let relative = if path.is_absolute() {
        path.strip_prefix(root).ok()?
    } else {
        path
    };
    let name = paths::portable_relative(relative).ok()?;
    let lower = name.to_ascii_lowercase();
    let ext = lower.rsplit_once('.')?.1;
    if name.len() > 512
        || name.split('/').any(|part| part.starts_with('.'))
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"/-_. ".contains(&c))
        || [
            "secret",
            "credential",
            "password",
            "private_key",
            "auth.json",
            "node_modules/",
        ]
        .iter()
        .any(|part| lower.contains(part))
        || !matches!(
            ext,
            "rs" | "c"
                | "cc"
                | "cpp"
                | "h"
                | "hpp"
                | "go"
                | "java"
                | "kt"
                | "swift"
                | "py"
                | "rb"
                | "md"
                | "txt"
                | "js"
                | "ts"
                | "tsx"
                | "jsx"
                | "html"
                | "css"
                | "scss"
                | "sql"
                | "vue"
                | "svelte"
        )
        || SessionRedactor::text(&name) != name
    {
        return None;
    }
    let full = root.join(&name);
    (full.canonicalize().ok()? == full).then_some(name)
}

impl Approval {
    fn for_request(s: &Session, request: &Value, p: &Value) -> Option<Self> {
        if !cfg!(unix)
            || s.turn.is_none()
            || s.approval.is_some()
            || !(request.is_string() || request.is_i64())
        {
            return None;
        }
        let (name, input) = match s.protocol {
            Protocol::Server if p["namespace"].is_null() => (p["tool"].as_str()?, &p["arguments"]),
            Protocol::Stream if p["subtype"] == "can_use_tool" => {
                let name = match p["tool_name"].as_str()? {
                    "Read" => READ,
                    "Edit" => EDIT,
                    _ => return None,
                };
                (name, &p["input"])
            }
            _ => return None,
        };
        let fields = input.as_object()?;
        match name {
            READ if fields.len() == 1 => (),
            EDIT if fields.len() == 3 || (fields.len() == 4 && input["replace_all"] == false) => {
                let old = input["old_string"].as_str()?;
                let new = input["new_string"].as_str()?;
                if old.is_empty()
                    || new == old
                    || old.len() + new.len() > 8192
                    || ![old, new].iter().all(|value| safe_text(value))
                {
                    return None;
                }
            }
            _ => return None,
        }
        let path = permitted_path(&s.root, input["file_path"].as_str()?)?;
        let stamp = FileStamp::of(&s.root.join(&path))?;
        if stamp.length > 64 * 1024 || stamp.executable {
            return None;
        }
        Some(Self {
            id: Uuid::new_v4().to_string(),
            request: request.clone(),
            path,
            #[cfg(unix)]
            stamp,
            input: input.clone(),
        })
    }

    pub(super) fn id(&self) -> &str {
        &self.id
    }

    pub(super) fn matches(&self, id: &Value) -> bool {
        self.request == *id
    }

    pub(super) fn preview(&self) -> Value {
        let description = if self.input["old_string"].is_string() {
            format!(
                "Edit {} once\n\nReplace\n{}\n\nWith\n{}",
                self.path, self.input["old_string"], self.input["new_string"]
            )
        } else {
            format!("Read {} once and send its contents to the agent", self.path)
        };
        json!({"id":self.id, "description":description})
    }

    pub(super) fn answer(self, s: &mut Session, allow: bool) -> Value {
        let result = if allow { self.apply(s) } else { None };
        if result.is_some() && !s.files.contains(&self.path) {
            s.files.push(self.path);
        }
        answer(s.protocol, &self.request, self.input, result)
    }

    #[cfg(not(unix))]
    fn apply(&self, _: &Session) -> Option<String> {
        None
    }

    #[cfg(unix)]
    fn apply(&self, s: &Session) -> Option<String> {
        use std::{
            ffi::CString,
            fs::OpenOptions,
            io::{Read, Write},
            os::unix::{
                fs::{MetadataExt, OpenOptionsExt},
                io::AsRawFd,
            },
        };

        let path = s.root.join(&self.path);
        if permitted_path(&s.root, &self.path)? != self.path {
            return None;
        }
        let mut directory = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(&s.root)
            .ok()?;
        // Use the same held directory for verification and replacement. A
        // newly substituted symlink at any level must not redirect either.
        for part in Path::new(&self.path).parent()?.iter() {
            let name = CString::new(part.as_encoded_bytes()).ok()?;
            directory = open_at(&directory, &name, libc::O_RDONLY | libc::O_DIRECTORY)?;
        }
        let name = CString::new(path.file_name()?.as_encoded_bytes()).ok()?;
        let source = open_at(&directory, &name, libc::O_RDONLY)?;
        let meta = source.metadata().ok()?;
        if FileStamp::from_metadata(&meta)? != self.stamp
            || meta.nlink() != 1
            || meta.uid() != unsafe { libc::geteuid() }
        {
            return None;
        }
        let mut text = String::new();
        source.take(64 * 1024 + 1).read_to_string(&mut text).ok()?;
        if text.len() as u64 != self.stamp.length
            || !safe_text(&text)
            || FileStamp::of(&path).as_ref() != Some(&self.stamp)
        {
            return None;
        }
        let Some(old) = self.input["old_string"].as_str() else {
            return Some(text);
        };
        let new = self.input["new_string"].as_str()?;
        if text.matches(old).count() != 1 {
            return None;
        }
        let edited = text.replacen(old, new, 1);
        if !safe_text(&edited) {
            return None;
        }

        // The streaming agent applies its own single, reviewed edit. The
        // app-server delegates this tool to us, so replace the file atomically.
        if s.protocol == Protocol::Server {
            let temp = CString::new(format!(".live-{}", Uuid::new_v4())).ok()?;
            let mut file = open_at(
                &directory,
                &temp,
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
            )?;
            let dir = directory.as_raw_fd();
            let ok = file.write_all(edited.as_bytes()).is_ok()
                && file.set_permissions(meta.permissions()).is_ok()
                && file.sync_all().is_ok()
                && FileStamp::of(&path).as_ref() == Some(&self.stamp)
                && unsafe { libc::renameat(dir, temp.as_ptr(), dir, name.as_ptr()) } == 0;
            if !ok {
                unsafe { libc::unlinkat(dir, temp.as_ptr(), 0) };
                return None;
            }
        }
        Some("Edited once.".into())
    }
}

fn safe_text(text: &str) -> bool {
    !text.chars().any(|c| {
        (c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
            || matches!(c,'\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    }) && SessionRedactor::text(text) == text
}

#[cfg(unix)]
fn open_at(directory: &std::fs::File, name: &std::ffi::CStr, flags: i32) -> Option<std::fs::File> {
    use std::os::fd::{AsRawFd, FromRawFd};
    let fd = unsafe {
        libc::openat(
            directory.as_raw_fd(),
            name.as_ptr(),
            flags | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
            0o600 as libc::c_uint,
        )
    };
    (fd >= 0).then(|| unsafe { std::fs::File::from_raw_fd(fd) })
}

pub(super) fn request(s: &mut Session, id: &Value, params: &Value) -> Option<Value> {
    if let Some(request) = Approval::for_request(s, id, params) {
        s.approval = Some(request);
        None
    } else {
        Some(answer(s.protocol, id, Value::Null, None))
    }
}

fn answer(protocol: Protocol, id: &Value, input: Value, text: Option<String>) -> Value {
    match protocol {
        Protocol::Server => json!({"id":id,"result":{
            "success":text.is_some(),"contentItems":[{"type":"inputText","text":text.as_deref().unwrap_or(DENIED)}]
        }}),
        Protocol::Stream => {
            let response = if text.is_some() {
                json!({"behavior":"allow","updatedInput":input})
            } else {
                json!({"behavior":"deny","message":DENIED})
            };
            json!({"type":"control_response","response":{"subtype":"success","request_id":id,"response":response}})
        }
    }
}
