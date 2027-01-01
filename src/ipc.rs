//! The helper's control channel: line-delimited JSON over `\\.\pipe\Akari.<session>`.
//! Requests and replies are JSON objects, one per line. Only the logged-in user (plus SYSTEM and
//! Administrators) may connect: the channel can change fan curves.
//!
//! The server blocks in ConnectNamedPipe/ReadFile — no polling — and hands each request to the
//! service's UI thread through `handler`, which must reply.

use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::FromRawHandle;

/// The pipe both ends use. Everybody signed in to the PC has a helper of their own, and so a name. AKARI_PIPE names another one, so the app can be tried against the
/// stand-in service (examples/mock_service.rs) while the real one keeps running.
fn pipe_name() -> String {
    std::env::var("AKARI_PIPE").ok().filter(|n| n.starts_with(r"\\.\pipe\")).unwrap_or_else(|| {
        let mut session = 0;
        unsafe { windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId(windows_sys::Win32::System::Threading::GetCurrentProcessId(), &mut session) };
        format!(r"\\.\pipe\Akari.{session}")
    })
}

/// A connected client: send a request, get the reply.
pub struct Client {
    reader: BufReader<std::fs::File>,
    writer: std::fs::File,
}

impl Client {
    pub fn connect() -> std::io::Result<Self> {
        Self::to(&pipe_name())
    }

    pub fn to(name: &str) -> std::io::Result<Self> {
        let f = open(name)?;
        Ok(Self { writer: f.try_clone()?, reader: BufReader::new(f) })
    }

    pub fn request(&mut self, req: &Value) -> std::io::Result<Value> {
        let mut line = serde_json::to_string(req)?;
        line.push('\n');
        self.writer.write_all(line.as_bytes())?;
        let mut reply = String::new();
        if self.reader.read_line(&mut reply)? == 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "service closed the connection"));
        }
        Ok(serde_json::from_str(&reply)?)
    }
}

/// Reading and writing, and no right to add further ends to the pipe.
const ONLY_TALK: u32 = 0x0012_019B;
/// Longer requests than this are nobody's honest ones.
const LONGEST: u64 = 1 << 20;
const LONGEST_HARDWARE: u64 = 4096;

pub fn open(name: &str) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    // The one at the other end may not act in our name.
    std::fs::OpenOptions::new().access_mode(ONLY_TALK).security_qos_flags(windows_sys::Win32::Storage::FileSystem::SECURITY_IDENTIFICATION).open(name)
}

/// Starts the pipe server on its own thread. Each client gets a thread; every request line is
/// passed to `handler` and its return value is written back as one line.
pub fn serve(handler: impl Fn(Value) -> Value + Send + Sync + 'static) {
    listen(pipe_name(), security_descriptor(), LONGEST, 255, handler);
}

/// The service's pipe: for whoever sits at the PC.
pub fn serve_hardware(name: &str, handler: impl Fn(Value) -> Value + Send + Sync + 'static) {
    listen(name.into(), Some(format!("D:P(D;;GA;;;NU)(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;OW)(A;;{ONLY_TALK:#x};;;IU)")), LONGEST_HARDWARE, 16, handler);
}

fn listen(name: String, sddl: Option<String>, longest: u64, most: u32, handler: impl Fn(Value) -> Value + Send + Sync + 'static) {
    let handler = std::sync::Arc::new(handler);
    std::thread::Builder::new()
        .name("ipc".into())
        .spawn(move || {
            // The first end has to be ours, or somebody else has taken the name already.
            let mut first = true;
            loop {
                let Ok(end) = make(&name, sddl.as_deref(), most, first) else {
                    std::thread::sleep(std::time::Duration::from_secs(1));
                    continue;
                };
                first = false;
                let Some(file) = wait_on(end) else { continue };
                let h = handler.clone();
                let _ = std::thread::Builder::new().name("ipc client".into()).spawn(move || {
                    let Ok(mut writer) = file.try_clone() else { return };
                    let mut reader = BufReader::new(file);
                    loop {
                        let mut line = vec![];
                        match std::io::Read::take(&mut reader, longest).read_until(b'\n', &mut line) {
                            Ok(n) if n > 0 && line.ends_with(b"\n") => {}
                            _ => break,
                        }
                        let reply = match serde_json::from_slice::<Value>(&line) {
                            Ok(req) => h(req),
                            Err(e) => serde_json::json!({ "error": format!("bad request: {e}") }),
                        };
                        let mut out = reply.to_string();
                        out.push('\n');
                        if writer.write_all(out.as_bytes()).is_err() {
                            break;
                        }
                    }
                });
            }
        })
        .expect("spawn ipc thread");
}

/// Only for the test that nobody can be first a second time.
#[cfg(test)]
pub fn first(name: &str) -> std::io::Result<()> {
    make(name, None, 16, true).map(drop)
}

/// One end of the pipe.
fn make(name: &str, sddl: Option<&str>, most: u32, first: bool) -> std::io::Result<std::fs::File> {
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Security::Authorization::*;
    use windows_sys::Win32::Security::*;
    use windows_sys::Win32::Storage::FileSystem::*;
    use windows_sys::Win32::System::Pipes::*;
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    if let Some(s) = sddl {
        let w: Vec<u16> = s.encode_utf16().chain([0]).collect();
        // Rights that can't be read must not become everybody's rights.
        if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(w.as_ptr(), SDDL_REVISION_1, &mut sd, std::ptr::null_mut()) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    let sa = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 };
    let h = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 },
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            most,
            64 * 1024,
            64 * 1024,
            0,
            if sd.is_null() { std::ptr::null() } else { &sa },
        )
    };
    let e = std::io::Error::last_os_error();
    if !sd.is_null() {
        unsafe { LocalFree(sd as _) };
    }
    if h == INVALID_HANDLE_VALUE { Err(e) } else { Ok(unsafe { std::fs::File::from_raw_handle(h as _) }) }
}

/// Blocks until a client connects.
fn wait_on(end: std::fs::File) -> Option<std::fs::File> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{ERROR_PIPE_CONNECTED, GetLastError};
    let h = end.as_raw_handle() as _;
    let connected = unsafe { windows_sys::Win32::System::Pipes::ConnectNamedPipe(h, std::ptr::null_mut()) } != 0 || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
    connected.then_some(end)
}

/// SYSTEM and Administrators full control, the current user read/write; nobody else.
fn security_descriptor() -> Option<String> {
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows_sys::Win32::Security::*;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut buf = vec![0u8; 256];
        let mut len = 0u32;
        let ok = GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), buf.len() as u32, &mut len);
        CloseHandle(token);
        if ok == 0 {
            return None;
        }
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut sid_str: windows_sys::core::PWSTR = std::ptr::null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut sid_str) == 0 {
            return None;
        }
        let n = (0..).take_while(|&i| *sid_str.add(i) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(sid_str, n));
        LocalFree(sid_str as _);
        Some(format!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;{sid})"))
    }
}
