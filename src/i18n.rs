use once_cell::sync::Lazy;
use std::sync::RwLock;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Lang {
    Ru,
    En,
}

impl Lang {
    pub fn auto_detect() -> Self {
        if let Some(tag) = sys_locale::get_locale() {
            if tag.to_lowercase().starts_with("ru") {
                return Lang::Ru;
            }
        }
        Lang::En
    }
}

static CURRENT: Lazy<RwLock<Lang>> = Lazy::new(|| RwLock::new(Lang::auto_detect()));

pub fn set_lang(l: Lang) {
    if let Ok(mut g) = CURRENT.write() {
        *g = l;
    }
}

pub fn current() -> Lang {
    *CURRENT.read().unwrap()
}

pub fn t(key: &str) -> &'static str {
    match current() {
        Lang::Ru => ru(key),
        Lang::En => en(key),
    }
}

fn ru(key: &str) -> &'static str {
    match key {
        "app.title" => "Spaci",
        "btn.refresh" => "Обновить",
        "btn.back" => "Назад",
        "btn.close" => "Закрыть",
        "btn.search" => "Поиск (Ctrl+F)",
        "btn.filters" => "Фильтры",
        "search.hint" => "Поиск по имени…",
        "search.results" => "Найдено",
        "filter.type" => "Тип:",
        "filter.min_size" => "От:",
        "filter.reset" => "Сбросить",
        "filter.cat.all" => "Все",
        "filter.cat.video" => "Видео",
        "filter.cat.audio" => "Аудио",
        "filter.cat.image" => "Изображения",
        "filter.cat.document" => "Документы",
        "filter.cat.code" => "Код",
        "filter.cat.archive" => "Архивы",
        "filter.cat.executable" => "Исполняемые",
        "filter.cat.other" => "Прочее",
        "btn.pick_folder" => "Выбрать папку…",
        "btn.cancel" => "Отмена",
        "btn.restart_admin" => "Перезапустить от имени администратора",
        "label.disks" => "Диски",
        "label.total" => "Всего",
        "label.files" => "Файлов",
        "label.dirs" => "Папок",
        "label.size" => "Размер",
        "label.path" => "Путь",
        "label.scanning" => "Сканирую",
        "label.no_scan" => "Выбери диск слева или папку, чтобы начать скан.",
        "label.other" => "Прочее",
        "label.inaccessible" => "Недоступно",
        "label.free_space" => "Свободное место",
        "menu.open_explorer" => "Открыть в Проводнике",
        "menu.copy_path" => "Копировать путь",
        "menu.delete_recycle" => "Удалить в корзину",
        "theme.light" => "Светлая",
        "theme.dark" => "Тёмная",
        "theme.system" => "Системная",
        "lang.ru" => "Русский",
        "lang.en" => "English",
        _ => "",
    }
}

fn en(key: &str) -> &'static str {
    match key {
        "app.title" => "Spaci",
        "btn.refresh" => "Refresh",
        "btn.back" => "Back",
        "btn.close" => "Close",
        "btn.search" => "Search (Ctrl+F)",
        "btn.filters" => "Filters",
        "search.hint" => "Search by name…",
        "search.results" => "Results",
        "filter.type" => "Type:",
        "filter.min_size" => "Min:",
        "filter.reset" => "Reset",
        "filter.cat.all" => "All",
        "filter.cat.video" => "Video",
        "filter.cat.audio" => "Audio",
        "filter.cat.image" => "Images",
        "filter.cat.document" => "Documents",
        "filter.cat.code" => "Code",
        "filter.cat.archive" => "Archives",
        "filter.cat.executable" => "Executables",
        "filter.cat.other" => "Other",
        "btn.pick_folder" => "Pick folder…",
        "btn.cancel" => "Cancel",
        "btn.restart_admin" => "Restart as administrator",
        "label.disks" => "Disks",
        "label.total" => "Total",
        "label.files" => "Files",
        "label.dirs" => "Folders",
        "label.size" => "Size",
        "label.path" => "Path",
        "label.scanning" => "Scanning",
        "label.no_scan" => "Pick a disk on the left or a folder to start scanning.",
        "label.other" => "Other",
        "label.inaccessible" => "Inaccessible",
        "label.free_space" => "Free space",
        "menu.open_explorer" => "Open in Explorer",
        "menu.copy_path" => "Copy path",
        "menu.delete_recycle" => "Move to Recycle Bin",
        "theme.light" => "Light",
        "theme.dark" => "Dark",
        "theme.system" => "System",
        "lang.ru" => "Русский",
        "lang.en" => "English",
        _ => "",
    }
}

pub fn format_size(bytes: u64) -> String {
    const UNITS_RU: &[&str] = &["Б", "КБ", "МБ", "ГБ", "ТБ", "ПБ"];
    const UNITS_EN: &[&str] = &["B", "KB", "MB", "GB", "TB", "PB"];
    let units = match current() {
        Lang::Ru => UNITS_RU,
        Lang::En => UNITS_EN,
    };
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{} {}", bytes, units[i])
    } else if v >= 100.0 {
        format!("{:.0} {}", v, units[i])
    } else if v >= 10.0 {
        format!("{:.1} {}", v, units[i])
    } else {
        format!("{:.2} {}", v, units[i])
    }
}

/// Format a used/total pair sharing the same unit (chosen by `total`).
/// Returns `(used_number_only, total_with_unit)` — e.g. `("372", "464 ГБ")`.
pub fn format_size_pair(used: u64, total: u64) -> (String, String) {
    const UNITS_RU: &[&str] = &["Б", "КБ", "МБ", "ГБ", "ТБ", "ПБ"];
    const UNITS_EN: &[&str] = &["B", "KB", "MB", "GB", "TB", "PB"];
    let units = match current() {
        Lang::Ru => UNITS_RU,
        Lang::En => UNITS_EN,
    };
    let mut total_v = total as f64;
    let mut i = 0;
    while total_v >= 1024.0 && i < units.len() - 1 {
        total_v /= 1024.0;
        i += 1;
    }
    let divisor = 1024f64.powi(i as i32);
    let used_v = used as f64 / divisor;
    let unit = units[i];

    let fmt = |v: f64| -> String {
        if v >= 100.0 {
            format!("{:.0}", v)
        } else if v >= 10.0 {
            format!("{:.1}", v)
        } else {
            format!("{:.2}", v)
        }
    };

    (fmt(used_v), format!("{} {}", fmt(total_v), unit))
}

pub fn format_count(n: u64) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, b) in bytes.iter().enumerate() {
        let rem = bytes.len() - i;
        if i > 0 && rem % 3 == 0 {
            out.push(' ');
        }
        out.push(*b as char);
    }
    out
}
