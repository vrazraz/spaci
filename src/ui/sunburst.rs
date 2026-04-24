use crate::scan::{ChildRef, DirId, FsTree, NodePath};
use crate::theme::Palette;
use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Color32, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2};
use std::f32::consts::TAU;

const MAX_RINGS: usize = 10;
const MIN_VISIBLE_FRACTION: f32 = 0.01; // 1% rule
const MIN_DRAW_SWEEP: f32 = 0.0015;
const ARC_STEP_RAD: f32 = 0.045; // ~2.58°
const RING_THICKNESS_RATIO: f32 = 0.95; // each deeper ring 5% thinner
const FREE_SPACE_COLOR: Color32 = Color32::from_rgb(90, 96, 104);
const DIMMED_ALPHA: u8 = 55;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FilterCategory {
    All,
    Video,
    Audio,
    Image,
    Document,
    Code,
    Archive,
    Executable,
    Other,
}

impl FilterCategory {
    pub fn from_ext(ext: &str) -> Self {
        match ext {
            "mp4" | "mkv" | "avi" | "mov" | "webm" | "wmv" | "flv" | "m4v" | "mpg" | "mpeg" => Self::Video,
            "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "wma" | "opus" => Self::Audio,
            "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "svg" | "tiff" | "tif" | "heic"
            | "heif" | "ico" | "raw" | "cr2" | "nef" => Self::Image,
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "rtf" | "odt"
            | "ods" | "odp" | "epub" | "md" => Self::Document,
            "rs" | "go" | "py" | "js" | "ts" | "jsx" | "tsx" | "c" | "cpp" | "cc" | "h" | "hpp"
            | "java" | "cs" | "rb" | "swift" | "kt" | "php" | "html" | "htm" | "css" | "scss"
            | "json" | "xml" | "yml" | "yaml" | "toml" | "sh" | "ps1" => Self::Code,
            "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "zst" | "lz4" => Self::Archive,
            "exe" | "dll" | "msi" | "bat" | "cmd" | "appimage" | "dmg" | "pkg" | "deb" | "rpm" => Self::Executable,
            _ => Self::Other,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FilterState {
    pub category: FilterCategory,
    pub min_size_bytes: u64,
}

impl Default for FilterState {
    fn default() -> Self {
        Self {
            category: FilterCategory::All,
            min_size_bytes: 0,
        }
    }
}

impl FilterState {
    pub fn is_active(&self) -> bool {
        self.category != FilterCategory::All || self.min_size_bytes > 0
    }

    pub fn matches_file(&self, name: &str, size: u64) -> bool {
        if size < self.min_size_bytes {
            return false;
        }
        if self.category == FilterCategory::All {
            return true;
        }
        let ext = name
            .rsplit_once('.')
            .map(|(_, e)| e)
            .unwrap_or("")
            .to_ascii_lowercase();
        FilterCategory::from_ext(&ext) == self.category
    }
}

fn dim(c: Color32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), DIMMED_ALPHA)
}

#[derive(Clone, Debug)]
pub enum SegmentKind {
    Regular,
    Aggregate { count: usize, size: u64 },
    FreeSpace { size: u64 },
}

#[derive(Clone, Debug)]
pub struct SegmentMeta {
    pub path: NodePath,
    pub level: usize,
    pub start: f32,
    pub end: f32,
    pub color: Color32,
    pub kind: SegmentKind,
}

#[derive(Clone, Debug)]
pub struct SunburstData {
    pub segments: Vec<SegmentMeta>,
    pub root_name: String,
    pub root_size: u64,
}

#[derive(Clone, Debug)]
pub struct HoverInfo {
    pub path: NodePath,
    pub level: usize,
    pub kind: SegmentKind,
}

pub struct SunburstResponse {
    pub response: Response,
    pub hovered: Option<HoverInfo>,
    pub clicked: Option<HoverInfo>,
    pub right_clicked: Option<HoverInfo>,
}

pub fn build_sunburst(
    tree: &FsTree,
    view_dir: DirId,
    free_bytes: Option<u64>,
    filter: &FilterState,
) -> SunburstData {
    let mut segs = Vec::new();
    let dir = &tree.dirs[view_dir as usize];
    let root_name = tree.name(dir.name).to_string();
    let root_size = dir.size;

    if root_size > 0 {
        let (children_end, free_used): (f32, Option<u64>) = match free_bytes {
            Some(free) if free > 0 => {
                let total = (root_size as f64) + (free as f64);
                if total > 0.0 {
                    let frac = (root_size as f64 / total) as f32;
                    (TAU * frac.clamp(0.0, 1.0), Some(free))
                } else {
                    (TAU, None)
                }
            }
            _ => (TAU, None),
        };
        build_segments(
            tree,
            view_dir,
            NodePath::root(),
            1,
            0.0,
            children_end,
            filter,
            &mut segs,
        );
        if let Some(free) = free_used {
            if children_end < TAU - MIN_DRAW_SWEEP {
                segs.push(SegmentMeta {
                    path: NodePath::root(),
                    level: 1,
                    start: children_end,
                    end: TAU,
                    color: FREE_SPACE_COLOR,
                    kind: SegmentKind::FreeSpace { size: free },
                });
            }
        }
    }
    SunburstData {
        segments: segs,
        root_name,
        root_size,
    }
}

#[derive(Clone)]
pub struct BakedSunburst {
    pub mesh: Mesh,
    pub rect_size: Vec2,
    pub center: Pos2,
    pub max_radius: f32,
    pub inner_r: f32,
    /// For each level (1..=MAX_RINGS), (r0, r1_fill, r_next) where r_next is r0 of the next level.
    pub levels: Vec<LevelRadii>,
}

#[derive(Clone)]
pub struct LevelRadii {
    pub r0: f32,
    pub r1: f32,       // r0 + fill width (minus gap)
    pub r_next: f32,   // start of next level; used for hit-testing
}

fn compute_layout(rect: Rect) -> (Pos2, f32, f32, Vec<LevelRadii>) {
    let center = rect.center();
    let short = rect.size().min_elem();
    let max_radius = ((short * 0.5) - 4.0).max(40.0);
    let inner_r = (max_radius * 0.16).clamp(44.0, max_radius * 0.40);

    // Sum of r^i for i in 0..n = (1 - r^n) / (1 - r)
    let n = MAX_RINGS as i32;
    let factor_sum = (1.0 - RING_THICKNESS_RATIO.powi(n)) / (1.0 - RING_THICKNESS_RATIO);
    let base_w = ((max_radius - inner_r) / factor_sum).max(6.0);

    let mut levels = Vec::with_capacity(MAX_RINGS);
    let mut r = inner_r;
    for i in 0..MAX_RINGS {
        let w = base_w * RING_THICKNESS_RATIO.powi(i as i32);
        let gap = (w * 0.08).clamp(0.75, 2.5);
        let fill = (w - gap).max(2.0);
        let next = r + w;
        levels.push(LevelRadii {
            r0: r,
            r1: r + fill,
            r_next: next,
        });
        r = next;
    }
    (center, max_radius, inner_r, levels)
}

pub fn bake(data: &SunburstData, rect: Rect) -> BakedSunburst {
    let (center, max_radius, inner_r, levels) = compute_layout(rect);
    let mut mesh = Mesh::default();
    for seg in &data.segments {
        if seg.level == 0 || seg.level > MAX_RINGS {
            continue;
        }
        let sweep = seg.end - seg.start;
        if sweep < MIN_DRAW_SWEEP {
            continue;
        }
        let lr = &levels[seg.level - 1];
        let r0 = lr.r0;
        let r1 = lr.r1.min(max_radius);
        if r1 <= r0 {
            continue;
        }
        append_annular_strip(&mut mesh, center, r0, r1, seg.start, seg.end, seg.color);
    }
    BakedSunburst {
        mesh,
        rect_size: rect.size(),
        center,
        max_radius,
        inner_r,
        levels,
    }
}

pub fn show(
    ui: &mut Ui,
    data: &SunburstData,
    baked: &mut Option<BakedSunburst>,
    palette: &Palette,
    scan_total: Option<u64>,
    transition_progress: Option<f32>,
) -> SunburstResponse {
    let available = ui.available_size();
    let (rect, response) = ui.allocate_exact_size(available, Sense::click());
    let painter = ui.painter_at(rect);

    let needs_bake = match baked.as_ref() {
        Some(b) => (b.rect_size - rect.size()).length_sq() > 0.25,
        None => true,
    };
    if needs_bake {
        *baked = Some(bake(data, rect));
    }
    let b = baked.as_ref().expect("baked is Some after bake()");
    let center = b.center;
    let inner_r = b.inner_r;
    let max_radius = b.max_radius;
    let levels = &b.levels;

    painter.circle_filled(center, max_radius + 2.0, palette.surface);

    // Hit-test using the level radii table (accounts for per-level width).
    let hover_pos = response.hover_pos();
    let mut hovered_idx: Option<usize> = None;
    if let Some(pos) = hover_pos {
        let v = pos - center;
        let r = v.length();
        if r >= inner_r {
            // Find matching level: first level whose r_next > r
            let level = levels.iter().position(|lr| r < lr.r_next).map(|i| i + 1);
            if let Some(level) = level {
                let theta = normalize(v.y.atan2(v.x));
                hovered_idx = data.segments.iter().position(|s| {
                    s.level == level && angle_between(theta, s.start, s.end)
                });
            }
        }
    }

    // One draw call for the cached mesh.
    painter.add(Shape::Mesh(b.mesh.clone()));

    // Transition overlay — bg-colored disc fading out during nav.
    if let Some(p) = transition_progress {
        if p < 1.0 {
            let alpha = ((1.0 - p.clamp(0.0, 1.0)) * 255.0) as u8;
            let overlay = Color32::from_rgba_unmultiplied(
                palette.bg.r(),
                palette.bg.g(),
                palette.bg.b(),
                alpha,
            );
            painter.circle_filled(center, max_radius + 2.0, overlay);
        }
    }

    // Inner disc
    painter.circle_filled(center, inner_r - 2.0, palette.surface);
    painter.circle_stroke(center, inner_r - 2.0, Stroke::new(1.0, palette.divider));

    // Center label
    painter.text(
        center + egui::vec2(0.0, -14.0),
        egui::Align2::CENTER_CENTER,
        &data.root_name,
        egui::FontId::proportional(12.0),
        palette.text_muted,
    );
    let big_size = 22.0;
    let small_size = big_size * 2.0 / 3.0;
    if let Some(total) = scan_total {
        let (used_str, total_str) = crate::i18n::format_size_pair(data.root_size, total);
        let mut job = LayoutJob::default();
        job.append(
            &used_str,
            0.0,
            TextFormat {
                font_id: egui::FontId::proportional(big_size),
                color: palette.text,
                valign: Align::Center,
                ..Default::default()
            },
        );
        job.append(
            &format!(" / {}", total_str),
            0.0,
            TextFormat {
                font_id: egui::FontId::proportional(small_size),
                color: palette.text_muted,
                valign: Align::Center,
                ..Default::default()
            },
        );
        let galley = ui.ctx().fonts(|f| f.layout_job(job));
        let size = galley.size();
        painter.galley(
            Pos2::new(center.x - size.x / 2.0, center.y + 10.0 - size.y / 2.0),
            galley,
            palette.text,
        );
    } else {
        let size_str = crate::i18n::format_size(data.root_size);
        painter.text(
            center + egui::vec2(0.0, 12.0),
            egui::Align2::CENTER_CENTER,
            size_str,
            egui::FontId::proportional(big_size),
            palette.text,
        );
    }

    let hovered_info = hovered_idx.map(|i| {
        let s = &data.segments[i];
        HoverInfo {
            path: s.path.clone(),
            level: s.level,
            kind: s.kind.clone(),
        }
    });

    if hovered_info.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let clicked = if response.clicked() {
        hovered_info.clone()
    } else {
        None
    };
    let right_clicked = if response.secondary_clicked() {
        hovered_info.clone()
    } else {
        None
    };

    SunburstResponse {
        response,
        hovered: hovered_info,
        clicked,
        right_clicked,
    }
}

fn build_segments(
    tree: &FsTree,
    dir_id: DirId,
    path: NodePath,
    level: usize,
    start: f32,
    end: f32,
    filter: &FilterState,
    out: &mut Vec<SegmentMeta>,
) {
    if level > MAX_RINGS {
        return;
    }
    let dir = &tree.dirs[dir_id as usize];
    if dir.size == 0 {
        return;
    }
    let children = tree.children_of(dir);
    let children_total: u64 = children.iter().map(|c| tree.child_size(c)).sum();
    // Include any sub-threshold files that were aggregated during scan.
    let total: u64 = children_total.saturating_add(dir.tiny_files_size);
    if total == 0 {
        return;
    }
    let arc = end - start;
    if arc <= 0.0 {
        return;
    }

    let min_arc = TAU * MIN_VISIBLE_FRACTION;
    let mut big_prefix: u64 = 0;
    // Seed the aggregate with tiny files merged at scan time.
    let mut small_total: u64 = dir.tiny_files_size;
    let mut small_count: usize = dir.tiny_files_count as usize;

    for (i, child) in children.iter().enumerate() {
        let child_size = tree.child_size(child);
        let share = child_size as f64 / total as f64;
        let child_sweep = arc * share as f32;
        if child_sweep < min_arc {
            small_total = small_total.saturating_add(child_size);
            small_count += 1;
            continue;
        }

        let share_before = big_prefix as f64 / total as f64;
        big_prefix = big_prefix.saturating_add(child_size);
        let share_after = big_prefix as f64 / total as f64;

        let seg_start = start + arc * share_before as f32;
        let seg_end = start + arc * share_after as f32;

        let child_path = path.push(i as u32);
        let mut color = color_for(&child_path);
        // Apply filter: dim files that don't match. Directories stay bright.
        if filter.is_active() {
            if let ChildRef::File(f) = *child {
                if let Some(file) = tree.files.get(f as usize) {
                    let name = tree.name(file.name);
                    if !filter.matches_file(name, file.size()) {
                        color = dim(color);
                    }
                }
            }
        }
        out.push(SegmentMeta {
            path: child_path.clone(),
            level,
            start: seg_start,
            end: seg_end,
            color,
            kind: SegmentKind::Regular,
        });

        if let ChildRef::Subdir(sub_id) = *child {
            build_segments(
                tree, sub_id, child_path, level + 1, seg_start, seg_end, filter, out,
            );
        }
    }

    if small_count > 0 && small_total > 0 {
        let share = small_total as f64 / total as f64;
        let sweep = arc * share as f32;
        if sweep >= MIN_DRAW_SWEEP {
            let big_share = big_prefix as f64 / total as f64;
            let seg_start = start + arc * big_share as f32;
            let seg_end = end;
            out.push(SegmentMeta {
                path: path.clone(),
                level,
                start: seg_start,
                end: seg_end,
                color: Color32::from_gray(150),
                kind: SegmentKind::Aggregate {
                    count: small_count,
                    size: small_total,
                },
            });
        }
    }
}

fn append_annular_strip(
    mesh: &mut Mesh,
    center: Pos2,
    r0: f32,
    r1: f32,
    start: f32,
    end: f32,
    color: Color32,
) {
    let sweep = end - start;
    if sweep < MIN_DRAW_SWEEP {
        return;
    }
    let steps = ((sweep / ARC_STEP_RAD).ceil() as usize).clamp(4, 256);
    let base = mesh.vertices.len() as u32;

    for i in 0..=steps {
        let t = start + sweep * (i as f32 / steps as f32);
        let (sin, cos) = t.sin_cos();
        mesh.vertices.push(Vertex {
            pos: Pos2::new(center.x + r0 * cos, center.y + r0 * sin),
            uv: WHITE_UV,
            color,
        });
        mesh.vertices.push(Vertex {
            pos: Pos2::new(center.x + r1 * cos, center.y + r1 * sin),
            uv: WHITE_UV,
            color,
        });
    }

    for i in 0..steps as u32 {
        let a = base + i * 2;
        let b = base + i * 2 + 1;
        let c = base + (i + 1) * 2;
        let d = base + (i + 1) * 2 + 1;
        mesh.indices.push(a);
        mesh.indices.push(b);
        mesh.indices.push(d);
        mesh.indices.push(a);
        mesh.indices.push(d);
        mesh.indices.push(c);
    }
}

fn color_for(path: &NodePath) -> Color32 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &i in &path.steps {
        h ^= (i as u64).wrapping_mul(0x100000001b3);
        h = h.wrapping_mul(0x100000001b3);
    }
    let hue = ((h % 360) as f32) / 360.0;
    hsl_to_color32(hue, 0.55, 0.62)
}

fn hsl_to_color32(h: f32, s: f32, l: f32) -> Color32 {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let h6 = h * 6.0;
    let x = c * (1.0 - (h6 % 2.0 - 1.0).abs());
    let (r, g, b) = if h6 < 1.0 {
        (c, x, 0.0)
    } else if h6 < 2.0 {
        (x, c, 0.0)
    } else if h6 < 3.0 {
        (0.0, c, x)
    } else if h6 < 4.0 {
        (0.0, x, c)
    } else if h6 < 5.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    let m = l - c * 0.5;
    let to = |v: f32| ((v + m).clamp(0.0, 1.0) * 255.0) as u8;
    Color32::from_rgb(to(r), to(g), to(b))
}

fn normalize(a: f32) -> f32 {
    let mut v = a;
    while v < 0.0 {
        v += TAU;
    }
    while v >= TAU {
        v -= TAU;
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_from_common_extensions() {
        assert_eq!(FilterCategory::from_ext("mp4"), FilterCategory::Video);
        assert_eq!(FilterCategory::from_ext("mp3"), FilterCategory::Audio);
        assert_eq!(FilterCategory::from_ext("jpg"), FilterCategory::Image);
        assert_eq!(FilterCategory::from_ext("pdf"), FilterCategory::Document);
        assert_eq!(FilterCategory::from_ext("rs"), FilterCategory::Code);
        assert_eq!(FilterCategory::from_ext("zip"), FilterCategory::Archive);
        assert_eq!(FilterCategory::from_ext("exe"), FilterCategory::Executable);
        assert_eq!(FilterCategory::from_ext("xyz"), FilterCategory::Other);
        assert_eq!(FilterCategory::from_ext(""), FilterCategory::Other);
    }

    #[test]
    fn filter_state_default_matches_everything() {
        let f = FilterState::default();
        assert!(f.matches_file("file.xyz", 1));
        assert!(f.matches_file("movie.mp4", 1_000_000_000));
    }

    #[test]
    fn filter_state_category_excludes_mismatching() {
        let f = FilterState {
            category: FilterCategory::Video,
            min_size_bytes: 0,
        };
        assert!(f.matches_file("movie.mp4", 100));
        assert!(!f.matches_file("song.mp3", 100));
        assert!(!f.matches_file("readme.md", 100));
    }

    #[test]
    fn filter_state_size_excludes_small_files() {
        let f = FilterState {
            category: FilterCategory::All,
            min_size_bytes: 1000,
        };
        assert!(!f.matches_file("tiny.bin", 500));
        assert!(f.matches_file("big.bin", 1500));
        assert!(f.matches_file("exact.bin", 1000));
    }

    #[test]
    fn filter_state_category_case_insensitive() {
        let f = FilterState {
            category: FilterCategory::Video,
            min_size_bytes: 0,
        };
        // from_ext is fed lowercased ext by matches_file
        assert!(f.matches_file("CLIP.MP4", 100));
        assert!(f.matches_file("Show.Mkv", 100));
    }

    #[test]
    fn filter_state_active_flag() {
        assert!(!FilterState::default().is_active());
        assert!(FilterState {
            category: FilterCategory::Code,
            min_size_bytes: 0
        }
        .is_active());
        assert!(FilterState {
            category: FilterCategory::All,
            min_size_bytes: 1
        }
        .is_active());
    }

    #[test]
    fn dim_lowers_alpha_to_configured_level() {
        // Color32::from_rgba_unmultiplied stores premultiplied bytes, so we
        // can't assert that rgb bytes are preserved — we only assert the
        // alpha drops and the color isn't fully transparent.
        let c = Color32::from_rgb(100, 150, 200);
        let d = dim(c);
        assert_eq!(d.a(), DIMMED_ALPHA);
        assert!(d.a() < c.a());
        assert!(d.a() > 0);
    }

    #[test]
    fn color_for_is_deterministic() {
        let p = NodePath {
            steps: vec![1, 2, 3],
        };
        assert_eq!(color_for(&p), color_for(&p));
    }

    #[test]
    fn color_for_differs_by_path() {
        let p1 = NodePath { steps: vec![1] };
        let p2 = NodePath { steps: vec![2] };
        assert_ne!(color_for(&p1), color_for(&p2));
    }
}

fn angle_between(theta: f32, start: f32, end: f32) -> bool {
    if (end - start) >= TAU - 1e-4 {
        return true;
    }
    let start_n = normalize(start);
    let end_n = normalize(end);
    if start_n <= end_n {
        theta >= start_n && theta <= end_n
    } else {
        theta >= start_n || theta <= end_n
    }
}
