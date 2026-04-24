use super::names::NameArena;
use super::tree::{ChildRef, FlatDir, FlatFile, FsTree, ROOT_DIR};
use crossbeam_channel::Sender;
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

#[cfg(windows)]
use windows::core::PCWSTR;
#[cfg(windows)]
use windows::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
#[cfg(windows)]
use windows::Win32::Storage::FileSystem::{
    FindClose, FindFirstFileW, FindNextFileW, FILE_ATTRIBUTE_DIRECTORY,
    FILE_ATTRIBUTE_REPARSE_POINT, WIN32_FIND_DATAW,
};

/// Files below this size are not stored individually — instead they are
/// aggregated into their parent directory's `tiny_files_*` counters. They
/// collectively contribute to the parent's total size and file_count.
pub const TINY_FILE_THRESHOLD: u64 = 4096;

/// Temporary recursive structure used during scanning only. Files carry short
/// String names (to avoid locking a shared interner from rayon workers); after
/// scan completes, names are interned and the tree is flattened.
struct TempDir {
    name: String,
    size: u64,
    subdirs: Vec<TempDir>,
    files: Vec<TempFile>,
    tiny_files_size: u64,
    tiny_files_count: u32,
    accessible: bool,
}

struct TempFile {
    name: String,
    size: u64,
}

#[derive(Clone)]
struct ScanProgress {
    files: Arc<AtomicU64>,
    bytes: Arc<AtomicU64>,
    cancelled: Arc<AtomicBool>,
    current_path: Arc<Mutex<String>>,
}

#[derive(Clone)]
pub enum ScanEvent {
    Progress {
        files: u64,
        bytes: u64,
        current: String,
    },
    Done(Arc<FsTree>),
    Cancelled,
    Error(String),
}

pub fn spawn_scan(root: PathBuf, tx: Sender<ScanEvent>, cancel: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let progress = ScanProgress {
            files: Arc::new(AtomicU64::new(0)),
            bytes: Arc::new(AtomicU64::new(0)),
            cancelled: cancel,
            current_path: Arc::new(Mutex::new(String::new())),
        };

        // Progress reporter thread
        let done_flag = Arc::new(AtomicBool::new(false));
        let reporter = {
            let tx = tx.clone();
            let progress = progress.clone();
            let done_flag = done_flag.clone();
            std::thread::spawn(move || {
                while !done_flag.load(Ordering::Relaxed)
                    && !progress.cancelled.load(Ordering::Relaxed)
                {
                    std::thread::sleep(std::time::Duration::from_millis(120));
                    let cur = progress
                        .current_path
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_default();
                    let _ = tx.send(ScanEvent::Progress {
                        files: progress.files.load(Ordering::Relaxed),
                        bytes: progress.bytes.load(Ordering::Relaxed),
                        current: cur,
                    });
                }
            })
        };

        let display_root = root.display().to_string();

        let scan_result = scan_dir(&root, &progress);
        done_flag.store(true, Ordering::Relaxed);
        let _ = reporter.join();

        if progress.cancelled.load(Ordering::Relaxed) {
            let _ = tx.send(ScanEvent::Cancelled);
            return;
        }

        match scan_result {
            Ok(mut temp_root) => {
                temp_root.name = root
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| display_root.clone());
                sort_temp_tree(&mut temp_root);
                let tree = flatten_tree(temp_root, display_root);
                let _ = tx.send(ScanEvent::Done(Arc::new(tree)));
            }
            Err(e) => {
                let _ = tx.send(ScanEvent::Error(e));
            }
        }
    });
}

fn scan_dir(path: &Path, progress: &ScanProgress) -> Result<TempDir, String> {
    if progress.cancelled.load(Ordering::Relaxed) {
        return Err("cancelled".into());
    }
    if let Ok(mut g) = progress.current_path.lock() {
        *g = path.display().to_string();
    }

    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string());

    let entries = match list_dir(path) {
        Ok(v) => v,
        Err(_) => {
            return Ok(TempDir {
                name,
                size: 0,
                subdirs: Vec::new(),
                files: Vec::new(),
                tiny_files_size: 0,
                tiny_files_count: 0,
                accessible: false,
            });
        }
    };

    let mut files: Vec<TempFile> = Vec::new();
    let mut subdir_paths: Vec<PathBuf> = Vec::new();
    let mut tiny_size: u64 = 0;
    let mut tiny_count: u32 = 0;
    for entry in entries {
        match entry {
            DirEntry::File { name, size } => {
                progress.files.fetch_add(1, Ordering::Relaxed);
                progress.bytes.fetch_add(size, Ordering::Relaxed);
                if size < TINY_FILE_THRESHOLD {
                    tiny_size = tiny_size.saturating_add(size);
                    tiny_count = tiny_count.saturating_add(1);
                } else {
                    files.push(TempFile { name, size });
                }
            }
            DirEntry::Dir { name } => {
                subdir_paths.push(path.join(&name));
            }
        }
    }

    let subdirs: Vec<TempDir> = subdir_paths
        .into_par_iter()
        .filter_map(|p| {
            if progress.cancelled.load(Ordering::Relaxed) {
                return None;
            }
            scan_dir(&p, progress).ok()
        })
        .collect();

    let mut size: u64 = tiny_size;
    for f in &files {
        size = size.saturating_add(f.size);
    }
    for d in &subdirs {
        size = size.saturating_add(d.size);
    }

    Ok(TempDir {
        name,
        size,
        subdirs,
        files,
        tiny_files_size: tiny_size,
        tiny_files_count: tiny_count,
        accessible: true,
    })
}

fn sort_temp_tree(dir: &mut TempDir) {
    // Sort files within this dir by size desc
    dir.files.sort_by(|a, b| b.size.cmp(&a.size));
    for s in &mut dir.subdirs {
        sort_temp_tree(s);
    }
    dir.subdirs.sort_by(|a, b| b.size.cmp(&a.size));
}

/// Flatten the recursive temp tree into a single FsTree with interned names,
/// contiguous children ranges, and shrunk allocations.
fn flatten_tree(root: TempDir, display_root: String) -> FsTree {
    let mut tree = FsTree {
        names: NameArena::new(),
        dirs: Vec::new(),
        files: Vec::new(),
        children: Vec::new(),
        display_root,
    };

    // Reserve root slot at index 0
    tree.dirs.push(FlatDir {
        name: 0,
        size: 0,
        children_start: 0,
        children_end: 0,
        file_count: 0,
        dir_count: 0,
        tiny_files_size: 0,
        tiny_files_count: 0,
        accessible: true,
    });

    // Breadth-first flatten: process a dir, append its children contiguously,
    // queue subdirs with their assigned DirId for later processing.
    let mut queue: std::collections::VecDeque<(TempDir, u32)> =
        std::collections::VecDeque::new();
    queue.push_back((root, ROOT_DIR));

    while let Some((td, dir_id)) = queue.pop_front() {
        let name_id = tree.names.intern(&td.name);

        // Reserve DirIds for subdirs first, and place their FlatDir placeholders
        // into tree.dirs. Actual fields filled when we process that subdir from
        // the queue later.
        let n_subdirs = td.subdirs.len();
        let n_files = td.files.len();

        let children_start = tree.children.len() as u32;
        // We want children sorted DESC by size with subdirs and files mixed.
        // Produce a merge of two pre-sorted sequences into a flat `ChildRef`
        // list, appending FlatDir/FlatFile entries to their respective arenas
        // as we encounter them in the merged order.
        let mut subdirs = td.subdirs.into_iter().peekable();
        let mut files = td.files.into_iter().peekable();

        // Pre-allocate IDs for subdirs (we need the DirId to emit ChildRef even
        // before the subdir's full data is known).
        let subdirs_dir_ids: Vec<u32> = (0..n_subdirs)
            .map(|i| (tree.dirs.len() + i) as u32)
            .collect();
        // Placeholders
        for _ in 0..n_subdirs {
            tree.dirs.push(FlatDir {
                name: 0,
                size: 0,
                children_start: 0,
                children_end: 0,
                file_count: 0,
                dir_count: 0,
                tiny_files_size: 0,
                tiny_files_count: 0,
                accessible: true,
            });
        }

        let mut sub_idx = 0usize;

        while subdirs.peek().is_some() || files.peek().is_some() {
            let pick_sub = match (subdirs.peek(), files.peek()) {
                (Some(s), Some(f)) => s.size >= f.size,
                (Some(_), None) => true,
                (None, Some(_)) => false,
                (None, None) => break,
            };
            if pick_sub {
                let sub = subdirs.next().unwrap();
                let dir_id_child = subdirs_dir_ids[sub_idx];
                sub_idx += 1;
                tree.children.push(ChildRef::Subdir(dir_id_child));
                queue.push_back((sub, dir_id_child));
            } else {
                let f = files.next().unwrap();
                let fn_id = tree.names.intern(&f.name);
                let file_id = tree.files.len() as u32;
                tree.files.push(FlatFile::new(fn_id, f.size));
                tree.children.push(ChildRef::File(file_id));
            }
        }

        let children_end = tree.children.len() as u32;

        // Fill in this dir's metadata
        let dir_slot = &mut tree.dirs[dir_id as usize];
        dir_slot.name = name_id;
        dir_slot.size = td.size;
        dir_slot.children_start = children_start;
        dir_slot.children_end = children_end;
        dir_slot.tiny_files_size = td.tiny_files_size;
        dir_slot.tiny_files_count = td.tiny_files_count;
        dir_slot.accessible = td.accessible;
        // file_count / dir_count computed in a final pass
        let _ = n_files;
    }

    // Compute recursive file_count / dir_count bottom-up. Since children were
    // appended in the queue in breadth-first order, we can iterate dirs in
    // reverse (a dir's children always live at higher indices).
    for i in (0..tree.dirs.len()).rev() {
        let dir = &tree.dirs[i];
        let range = dir.children_start as usize..dir.children_end as usize;
        let mut file_count: u32 = dir.tiny_files_count;
        let mut dir_count: u32 = 0;
        for c in &tree.children[range] {
            match *c {
                ChildRef::File(_) => file_count = file_count.saturating_add(1),
                ChildRef::Subdir(s) => {
                    let child = &tree.dirs[s as usize];
                    dir_count = dir_count
                        .saturating_add(1)
                        .saturating_add(child.dir_count);
                    file_count = file_count.saturating_add(child.file_count);
                }
            }
        }
        let dir = &mut tree.dirs[i];
        dir.file_count = file_count;
        dir.dir_count = dir_count;
    }

    // Shrink to fit all arenas
    tree.dirs.shrink_to_fit();
    tree.files.shrink_to_fit();
    tree.children.shrink_to_fit();
    tree.names.freeze();

    tree
}

enum DirEntry {
    File { name: String, size: u64 },
    Dir { name: String },
}

#[cfg(windows)]
fn list_dir(path: &Path) -> Result<Vec<DirEntry>, String> {
    let mut results = Vec::new();
    let pattern = path.join("*");
    let wide: Vec<u16> = to_long_wide(&pattern);

    unsafe {
        let mut find_data: WIN32_FIND_DATAW = std::mem::zeroed();
        let handle: HANDLE = match FindFirstFileW(PCWSTR(wide.as_ptr()), &mut find_data) {
            Ok(h) if h != INVALID_HANDLE_VALUE => h,
            _ => return Err(format!("FindFirstFileW failed for {}", path.display())),
        };

        loop {
            let name = wide_to_string(&find_data.cFileName);
            if name != "." && name != ".." {
                let attrs = find_data.dwFileAttributes;
                let is_reparse = (attrs & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0;
                let is_dir = (attrs & FILE_ATTRIBUTE_DIRECTORY.0) != 0;

                if is_reparse {
                    // skip symlinks/junctions/OneDrive placeholders
                } else if is_dir {
                    results.push(DirEntry::Dir { name });
                } else {
                    let size = ((find_data.nFileSizeHigh as u64) << 32)
                        | (find_data.nFileSizeLow as u64);
                    results.push(DirEntry::File { name, size });
                }
            }

            if FindNextFileW(handle, &mut find_data).is_err() {
                break;
            }
        }

        let _ = FindClose(handle);
    }

    Ok(results)
}

#[cfg(not(windows))]
fn list_dir(path: &Path) -> Result<Vec<DirEntry>, String> {
    let mut out = Vec::new();
    let rd = std::fs::read_dir(path).map_err(|e| e.to_string())?;
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let ft = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            out.push(DirEntry::Dir { name });
        } else if ft.is_file() {
            let md = entry.metadata().map_err(|e| e.to_string())?;
            out.push(DirEntry::File {
                name,
                size: md.len(),
            });
        }
    }
    Ok(out)
}

#[cfg(windows)]
fn to_long_wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    let s = path.as_os_str();
    if s.to_string_lossy().starts_with(r"\\?\") {
        s.encode_wide().chain(std::iter::once(0)).collect()
    } else {
        let mut v: Vec<u16> = r"\\?\".encode_utf16().collect();
        v.extend(s.encode_wide());
        v.push(0);
        v
    }
}

#[cfg(windows)]
fn wide_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;
    use std::sync::atomic::AtomicBool;

    fn unique_test_dir(name: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        let uniq = format!(
            "spaci-test-{}-{}",
            name,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        p.push(uniq);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn write_file(dir: &Path, name: &str, size: usize) {
        let mut f = fs::File::create(dir.join(name)).unwrap();
        let buf = vec![0u8; size];
        f.write_all(&buf).unwrap();
    }

    fn make_progress() -> ScanProgress {
        ScanProgress {
            files: Arc::new(AtomicU64::new(0)),
            bytes: Arc::new(AtomicU64::new(0)),
            cancelled: Arc::new(AtomicBool::new(false)),
            current_path: Arc::new(Mutex::new(String::new())),
        }
    }

    #[test]
    fn walker_scans_simple_tree_end_to_end() {
        let root = unique_test_dir("simple");
        write_file(&root, "big.bin", 10 * 1024);
        write_file(&root, "tiny.txt", 100);
        write_file(&root, "another_tiny.md", 2 * 1024);
        let sub = root.join("sub");
        fs::create_dir(&sub).unwrap();
        write_file(&sub, "inner.bin", 8 * 1024);

        let temp = scan_dir(&root, &make_progress()).expect("scan should succeed");
        let tree = flatten_tree(temp, root.display().to_string());

        let _ = fs::remove_dir_all(&root);

        let root_dir = tree.root();
        assert!(root_dir.accessible);
        assert_eq!(root_dir.size, 10 * 1024 + 100 + 2 * 1024 + 8 * 1024);
        // Two sub-4KB files at root aggregated
        assert_eq!(root_dir.tiny_files_count, 2);
        assert_eq!(root_dir.tiny_files_size, 100 + 2 * 1024);
        // Recursive file_count includes tiny ones + inner.bin + big.bin
        assert_eq!(root_dir.file_count, 4);
        assert_eq!(root_dir.dir_count, 1);
    }

    #[test]
    fn walker_marks_missing_path_inaccessible() {
        let missing = PathBuf::from("C:\\__spaci_nonexistent_path_for_test__");
        let temp = scan_dir(&missing, &make_progress()).unwrap();
        assert!(!temp.accessible);
        assert_eq!(temp.size, 0);
    }

    #[test]
    fn tiny_threshold_is_strict_less_than() {
        let root = unique_test_dir("boundary");
        write_file(&root, "exactly_4k.bin", 4096);
        write_file(&root, "just_under.bin", 4095);

        let temp = scan_dir(&root, &make_progress()).unwrap();
        let tree = flatten_tree(temp, root.display().to_string());
        let _ = fs::remove_dir_all(&root);

        // size < THRESHOLD is aggregated; size == THRESHOLD is NOT
        assert_eq!(tree.root().tiny_files_count, 1);
        assert_eq!(tree.root().tiny_files_size, 4095);
        // One "real" file: exactly_4k.bin
        let kids = tree.children_of(tree.root());
        let files = kids
            .iter()
            .filter(|c| matches!(c, ChildRef::File(_)))
            .count();
        assert_eq!(files, 1);
    }

    #[test]
    fn walker_handles_empty_directory() {
        let root = unique_test_dir("empty");
        let temp = scan_dir(&root, &make_progress()).unwrap();
        let tree = flatten_tree(temp, root.display().to_string());
        let _ = fs::remove_dir_all(&root);

        assert_eq!(tree.root().size, 0);
        assert_eq!(tree.root().file_count, 0);
        assert_eq!(tree.root().dir_count, 0);
        assert!(tree.children_of(tree.root()).is_empty());
    }
}
