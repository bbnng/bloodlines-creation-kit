//! The few things Windows has to be asked: running programs, the registry, what is loaded here.

use std::ffi::{OsStr, OsString, c_void};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::ptr::null_mut;

type Handle = *mut c_void;

const PROCESSES: u32 = 2;
const LIMITED_INFORMATION: u32 = 0x1000;
const CURRENT_USER: Handle = 0x8000_0001_u32 as i32 as isize as Handle;
const ANY_TEXT: u32 = 2;

#[repr(C)]
struct ProcessEntry {
    size: u32,
    usage: u32,
    id: u32,
    heap: usize,
    module: u32,
    threads: u32,
    parent: u32,
    priority: i32,
    flags: u32,
    name: [u16; 260],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateToolhelp32Snapshot(what: u32, process: u32) -> Handle;
    fn Process32FirstW(list: Handle, entry: *mut ProcessEntry) -> i32;
    fn Process32NextW(list: Handle, entry: *mut ProcessEntry) -> i32;
    fn OpenProcess(access: u32, inherit: i32, id: u32) -> Handle;
    fn QueryFullProcessImageNameW(process: Handle, flags: u32, name: *mut u16, len: *mut u32) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
    fn GetModuleHandleW(name: *const u16) -> Handle;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(key: Handle, sub: *const u16, value: *const u16, flags: u32, kind: *mut u32, data: *mut c_void, len: *mut u32) -> i32;
}

fn wide(text: &str) -> Vec<u16> {
    OsStr::new(text).encode_wide().chain([0]).collect()
}

/// Where the running programs with this file name are. A program whose folder Windows does not tell is
/// there with its name alone.
pub fn running(name: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    // SAFETY: the list is closed again, and the entry says how large it is.
    unsafe {
        let list = CreateToolhelp32Snapshot(PROCESSES, 0);
        if list.is_null() || list as isize == -1 {
            return out;
        }
        let mut entry: ProcessEntry = std::mem::zeroed();
        entry.size = size_of::<ProcessEntry>() as u32;
        let mut more = Process32FirstW(list, &mut entry);
        while more != 0 {
            let len = entry.name.iter().position(|c| *c == 0).unwrap_or(entry.name.len());
            let file = OsString::from_wide(&entry.name[..len]);
            if file.eq_ignore_ascii_case(name) {
                out.push(program_of(entry.id).unwrap_or_else(|| file.into()));
            }
            more = Process32NextW(list, &mut entry);
        }
        CloseHandle(list);
    }
    out
}

fn program_of(id: u32) -> Option<PathBuf> {
    let mut path = vec![0u16; 1024];
    let mut len = path.len() as u32;
    // SAFETY: `len` is the room in `path`, and the handle is closed again.
    let read = unsafe {
        let process = OpenProcess(LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            return None;
        }
        let read = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(process);
        read
    };
    (read != 0).then(|| OsString::from_wide(&path[..len as usize]).into())
}

/// A text from the user's part of the registry; an empty name is the key's own value.
pub fn registry(key: &str, value: &str) -> Option<String> {
    let mut data = vec![0u16; 2048];
    let mut len = (data.len() * 2) as u32;
    // SAFETY: `len` is the room in `data`, in bytes.
    let failed = unsafe { RegGetValueW(CURRENT_USER, wide(key).as_ptr(), wide(value).as_ptr(), ANY_TEXT, null_mut(), data.as_mut_ptr().cast(), &mut len) };
    let text = String::from_utf16_lossy(&data[..(len as usize / 2).min(data.len())]);
    (failed == 0).then(|| text.trim_end_matches('\0').to_owned())
}

/// Whether this process has loaded a library.
pub fn has_loaded(library: &str) -> bool {
    // SAFETY: only asks; nothing is kept.
    !unsafe { GetModuleHandleW(wide(library).as_ptr()) }.is_null()
}
