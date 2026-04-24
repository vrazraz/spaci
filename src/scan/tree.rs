use super::names::{NameArena, NameId};

pub type DirId = u32;
pub type FileId = u32;

pub const ROOT_DIR: DirId = 0;

#[derive(Copy, Clone, Debug)]
pub enum ChildRef {
    Subdir(DirId),
    File(FileId),
}

/// File entry. Layout-tight at 12 bytes: one u32 name + two u32 for size
/// halves (so the struct stays naturally aligned without `#[repr(packed)]`).
#[derive(Clone, Copy, Debug)]
pub struct FlatFile {
    pub name: NameId, // 4
    size_lo: u32,     // 4
    size_hi: u32,     // 4
}
// 12 bytes total.

impl FlatFile {
    pub fn new(name: NameId, size: u64) -> Self {
        Self {
            name,
            size_lo: size as u32,
            size_hi: (size >> 32) as u32,
        }
    }

    pub fn size(&self) -> u64 {
        ((self.size_hi as u64) << 32) | (self.size_lo as u64)
    }
}

#[derive(Clone, Debug)]
pub struct FlatDir {
    pub name: NameId,            // 4
    pub size: u64,               // 8 — recursive total (includes tiny files)
    pub children_start: u32,     // 4 — index into tree.children
    pub children_end: u32,       // 4
    pub file_count: u32,         // 4 — recursive (includes tiny)
    pub dir_count: u32,          // 4 — recursive
    pub tiny_files_size: u64,    // 8 — sum of direct files < TINY_THRESHOLD
    pub tiny_files_count: u32,   // 4 — count of direct files < TINY_THRESHOLD
    pub accessible: bool,        // 1
}
// ~48 bytes after padding

#[derive(Clone)]
pub struct FsTree {
    pub names: NameArena,
    pub dirs: Vec<FlatDir>,
    pub files: Vec<FlatFile>,
    /// Flat list of children, packed by parent. Each dir stores a range.
    pub children: Vec<ChildRef>,
    /// Display string for the scan root (e.g. "C:\\" or "E:\\github\\Spaci").
    pub display_root: String,
}

impl FsTree {
    pub fn root(&self) -> &FlatDir {
        &self.dirs[ROOT_DIR as usize]
    }

    pub fn name(&self, id: NameId) -> &str {
        self.names.get(id)
    }

    pub fn children_of(&self, dir: &FlatDir) -> &[ChildRef] {
        &self.children[dir.children_start as usize..dir.children_end as usize]
    }

    pub fn child_size(&self, c: &ChildRef) -> u64 {
        match *c {
            ChildRef::Subdir(i) => self.dirs.get(i as usize).map(|d| d.size).unwrap_or(0),
            ChildRef::File(i) => self.files.get(i as usize).map(|f| f.size()).unwrap_or(0),
        }
    }

    pub fn child_is_dir(&self, c: &ChildRef) -> bool {
        matches!(c, ChildRef::Subdir(_))
    }

    /// Remove the node at `path` (relative to ROOT_DIR) from the tree. Parent
    /// sizes and direct counts are decremented; the child slot is overwritten
    /// with a sentinel so later absolute indices remain valid. Returns the
    /// number of bytes freed.
    pub fn remove(&mut self, path: &NodePath) -> Option<u64> {
        if path.steps.is_empty() {
            return None;
        }
        // Walk to parent of target, collecting ancestors along the way.
        let mut ancestors: Vec<DirId> = Vec::with_capacity(path.steps.len());
        ancestors.push(ROOT_DIR);
        let mut dir_id = ROOT_DIR;
        let last = path.steps.len() - 1;
        for (i, &step) in path.steps.iter().enumerate() {
            let dir = &self.dirs[dir_id as usize];
            let slot = dir.children_start + step;
            if slot >= dir.children_end {
                return None;
            }
            if i == last {
                let child = self.children[slot as usize];
                let (freed, sub_dirs, sub_files): (u64, u32, u32) = match child {
                    ChildRef::Subdir(s) => {
                        let s_usize = s as usize;
                        if s_usize >= self.dirs.len() {
                            return None;
                        }
                        // Snapshot the subtree's aggregates BEFORE hollowing so
                        // every ancestor can subtract the full contribution of
                        // the whole removed subtree, not just the root dir.
                        let freed = self.dirs[s_usize].size;
                        let sub_dirs = self.dirs[s_usize].dir_count;
                        let sub_files = self.dirs[s_usize].file_count;
                        self.dirs[s_usize].size = 0;
                        self.dirs[s_usize].file_count = 0;
                        self.dirs[s_usize].dir_count = 0;
                        self.dirs[s_usize].tiny_files_size = 0;
                        self.dirs[s_usize].tiny_files_count = 0;
                        self.dirs[s_usize].children_end = self.dirs[s_usize].children_start;
                        (freed, sub_dirs, sub_files)
                    }
                    ChildRef::File(f) => {
                        let f_usize = f as usize;
                        if f_usize >= self.files.len() {
                            return None;
                        }
                        let freed = self.files[f_usize].size();
                        self.files[f_usize] = FlatFile::new(0, 0);
                        (freed, 0, 0)
                    }
                };
                let is_dir = matches!(child, ChildRef::Subdir(_));
                self.children[slot as usize] = ChildRef::File(u32::MAX);
                for anc in &ancestors {
                    let d = &mut self.dirs[*anc as usize];
                    d.size = d.size.saturating_sub(freed);
                    if is_dir {
                        // removed dir itself + any nested dirs + all nested files
                        d.dir_count = d.dir_count.saturating_sub(1).saturating_sub(sub_dirs);
                        d.file_count = d.file_count.saturating_sub(sub_files);
                    } else {
                        d.file_count = d.file_count.saturating_sub(1);
                    }
                }
                return Some(freed);
            }
            let child = self.children[slot as usize];
            match child {
                ChildRef::Subdir(s) => {
                    dir_id = s;
                    ancestors.push(dir_id);
                }
                ChildRef::File(_) => return None,
            }
        }
        None
    }

    pub fn total_size(&self) -> u64 {
        self.root().size
    }
}

#[derive(Clone, Debug)]
pub enum ResolvedNode<'a> {
    Dir(DirId, &'a FlatDir),
    File(FileId, &'a FlatFile),
}

impl<'a> ResolvedNode<'a> {
    pub fn size(&self) -> u64 {
        match self {
            ResolvedNode::Dir(_, d) => d.size,
            ResolvedNode::File(_, f) => f.size(),
        }
    }

    pub fn name_id(&self) -> NameId {
        match self {
            ResolvedNode::Dir(_, d) => d.name,
            ResolvedNode::File(_, f) => f.name,
        }
    }

    pub fn is_dir(&self) -> bool {
        matches!(self, ResolvedNode::Dir(_, _))
    }
}

/// Sequence of "Nth child at this level" steps from the scan root.
///
/// An empty NodePath points at ROOT_DIR. Each element is the zero-based index
/// within the parent dir's children slice. If a File is encountered mid-path
/// resolution, the path is invalid (files are always leaves).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct NodePath {
    pub steps: Vec<u32>,
}

impl NodePath {
    pub fn root() -> Self {
        Self { steps: Vec::new() }
    }

    pub fn push(&self, n: u32) -> Self {
        let mut s = self.steps.clone();
        s.push(n);
        Self { steps: s }
    }

    pub fn pop(&self) -> Option<Self> {
        if self.steps.is_empty() {
            return None;
        }
        let mut s = self.steps.clone();
        s.pop();
        Some(Self { steps: s })
    }

    pub fn resolve<'a>(&self, tree: &'a FsTree) -> Option<ResolvedNode<'a>> {
        let mut dir_id = ROOT_DIR;
        for (i, &step) in self.steps.iter().enumerate() {
            let dir = tree.dirs.get(dir_id as usize)?;
            let slot = dir.children_start.checked_add(step)?;
            if slot >= dir.children_end {
                return None;
            }
            let child = tree.children.get(slot as usize)?;
            match *child {
                ChildRef::Subdir(s) => {
                    dir_id = s;
                }
                ChildRef::File(f) => {
                    if i != self.steps.len() - 1 {
                        return None;
                    }
                    return Some(ResolvedNode::File(f, tree.files.get(f as usize)?));
                }
            }
        }
        Some(ResolvedNode::Dir(
            dir_id,
            tree.dirs.get(dir_id as usize)?,
        ))
    }

    pub fn resolve_dir<'a>(&self, tree: &'a FsTree) -> Option<(DirId, &'a FlatDir)> {
        match self.resolve(tree)? {
            ResolvedNode::Dir(id, d) => Some((id, d)),
            _ => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn from_raw_steps(steps: Vec<u32>) -> Self {
        Self { steps }
    }

    /// Reconstruct the full OS path for this node, prefixed by `display_root`.
    pub fn full_path(&self, tree: &FsTree) -> std::path::PathBuf {
        let mut p = std::path::PathBuf::from(&tree.display_root);
        let mut dir_id = ROOT_DIR;
        for &step in &self.steps {
            let Some(dir) = tree.dirs.get(dir_id as usize) else { break };
            let slot = dir.children_start + step;
            if slot >= dir.children_end {
                break;
            }
            let Some(child) = tree.children.get(slot as usize) else { break };
            match *child {
                ChildRef::Subdir(s) => {
                    let name = tree.name(tree.dirs[s as usize].name);
                    p.push(name);
                    dir_id = s;
                }
                ChildRef::File(f) => {
                    let name = tree.name(tree.files[f as usize].name);
                    p.push(name);
                    break;
                }
            }
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build this tree:
    ///
    ///   root (1000)
    ///   ├── dir_a (600)
    ///   │   ├── file_x.txt (400)
    ///   │   └── file_y.log (200)
    ///   └── dir_b (400)
    ///       └── file_z.bin (400)
    fn make_tree() -> FsTree {
        let mut names = NameArena::new();
        let n_root = names.intern("root");
        let n_a = names.intern("dir_a");
        let n_b = names.intern("dir_b");
        let n_x = names.intern("file_x.txt");
        let n_y = names.intern("file_y.log");
        let n_z = names.intern("file_z.bin");

        let dirs = vec![
            FlatDir {
                name: n_root,
                size: 1000,
                children_start: 0,
                children_end: 2,
                file_count: 3,
                dir_count: 2,
                tiny_files_size: 0,
                tiny_files_count: 0,
                accessible: true,
            },
            FlatDir {
                name: n_a,
                size: 600,
                children_start: 2,
                children_end: 4,
                file_count: 2,
                dir_count: 0,
                tiny_files_size: 0,
                tiny_files_count: 0,
                accessible: true,
            },
            FlatDir {
                name: n_b,
                size: 400,
                children_start: 4,
                children_end: 5,
                file_count: 1,
                dir_count: 0,
                tiny_files_size: 0,
                tiny_files_count: 0,
                accessible: true,
            },
        ];
        let files = vec![
            FlatFile::new(n_x, 400),
            FlatFile::new(n_y, 200),
            FlatFile::new(n_z, 400),
        ];
        let children = vec![
            ChildRef::Subdir(1),
            ChildRef::Subdir(2),
            ChildRef::File(0),
            ChildRef::File(1),
            ChildRef::File(2),
        ];

        FsTree {
            names,
            dirs,
            files,
            children,
            display_root: "C:\\test".to_string(),
        }
    }

    #[test]
    fn resolve_root_returns_root_dir() {
        let t = make_tree();
        match NodePath::root().resolve(&t) {
            Some(ResolvedNode::Dir(id, _)) => assert_eq!(id, ROOT_DIR),
            other => panic!("expected root dir, got {:?}", other),
        }
    }

    #[test]
    fn resolve_first_subdir() {
        let t = make_tree();
        let p = NodePath::from_raw_steps(vec![0]);
        match p.resolve(&t) {
            Some(ResolvedNode::Dir(id, d)) => {
                assert_eq!(id, 1);
                assert_eq!(t.name(d.name), "dir_a");
            }
            other => panic!("expected dir_a, got {:?}", other),
        }
    }

    #[test]
    fn resolve_nested_file() {
        let t = make_tree();
        let p = NodePath::from_raw_steps(vec![0, 0]);
        match p.resolve(&t) {
            Some(ResolvedNode::File(_, f)) => assert_eq!(t.name(f.name), "file_x.txt"),
            other => panic!("expected file_x.txt, got {:?}", other),
        }
    }

    #[test]
    fn resolve_out_of_bounds_returns_none() {
        let t = make_tree();
        assert!(NodePath::from_raw_steps(vec![5]).resolve(&t).is_none());
    }

    #[test]
    fn resolve_cannot_descend_into_file() {
        let t = make_tree();
        // [0, 0] is file_x.txt, [0, 0, 0] would try to descend through it
        let p = NodePath::from_raw_steps(vec![0, 0, 0]);
        assert!(p.resolve(&t).is_none());
    }

    #[test]
    fn full_path_builds_os_style_path() {
        let t = make_tree();
        let p = NodePath::from_raw_steps(vec![0, 1]);
        let s = p.full_path(&t).display().to_string();
        assert!(s.ends_with("dir_a\\file_y.log") || s.ends_with("dir_a/file_y.log"));
    }

    #[test]
    fn remove_file_updates_ancestors() {
        let mut t = make_tree();
        let p = NodePath::from_raw_steps(vec![0, 0]); // dir_a / file_x.txt
        let freed = t.remove(&p).expect("remove should succeed");
        assert_eq!(freed, 400);
        assert_eq!(t.dirs[0].size, 600); // root: 1000 - 400
        assert_eq!(t.dirs[1].size, 200); // dir_a: 600 - 400
        assert_eq!(t.dirs[0].file_count, 2);
        assert_eq!(t.dirs[1].file_count, 1);
        // Path to removed file is no longer resolvable
        assert!(p.resolve(&t).is_none());
    }

    #[test]
    fn remove_dir_with_children_decrements_subtree_aggregates() {
        let mut t = make_tree();
        let p = NodePath::from_raw_steps(vec![0]); // dir_a (holds 2 files, 600 B)
        let freed = t.remove(&p).expect("remove should succeed");
        assert_eq!(freed, 600);
        assert_eq!(t.dirs[0].size, 400);
        // dir_a AND its 2 files are gone from root totals
        assert_eq!(t.dirs[0].dir_count, 1); // only dir_b remains
        assert_eq!(t.dirs[0].file_count, 1); // only file_z.bin remains
        // dir_a subtree is hollowed
        assert_eq!(t.dirs[1].size, 0);
        assert_eq!(t.dirs[1].file_count, 0);
    }

    #[test]
    fn remove_twice_is_noop_second_time() {
        let mut t = make_tree();
        let p = NodePath::from_raw_steps(vec![0, 0]);
        assert_eq!(t.remove(&p), Some(400));
        // Second remove of same path: slot is sentinel, should fail gracefully
        assert_eq!(t.remove(&p), None);
    }

    #[test]
    fn children_of_returns_correct_slice() {
        let t = make_tree();
        let root = t.root();
        let kids = t.children_of(root);
        assert_eq!(kids.len(), 2);
        assert!(matches!(kids[0], ChildRef::Subdir(1)));
        assert!(matches!(kids[1], ChildRef::Subdir(2)));
    }

    #[test]
    fn child_size_sentinel_returns_zero() {
        let t = make_tree();
        // u32::MAX is the sentinel for removed entries
        assert_eq!(t.child_size(&ChildRef::File(u32::MAX)), 0);
        assert_eq!(t.child_size(&ChildRef::Subdir(u32::MAX)), 0);
    }

    #[test]
    fn pop_removes_last_step() {
        let p = NodePath::from_raw_steps(vec![1, 2, 3]);
        let p2 = p.pop().unwrap();
        assert_eq!(p2.steps, vec![1, 2]);
    }

    #[test]
    fn pop_on_root_returns_none() {
        assert!(NodePath::root().pop().is_none());
    }
}
