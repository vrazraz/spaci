#[derive(Debug, Clone)]
pub struct Disk {
    pub letter: char,
    pub root: String, // e.g. "C:\\"
    pub total_bytes: u64,
    pub free_bytes: u64,
}

impl Disk {
    pub fn used_bytes(&self) -> u64 {
        self.total_bytes.saturating_sub(self.free_bytes)
    }
}

#[cfg(windows)]
pub fn list_fixed_disks() -> Vec<Disk> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives,
    };

    const DRIVE_FIXED_VALUE: u32 = 3;

    let mut disks = Vec::new();
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26u32 {
        if (mask >> i) & 1 == 0 {
            continue;
        }
        let letter = char::from(b'A' + i as u8);
        let root_str = format!("{}:\\", letter);
        let wide: Vec<u16> = root_str.encode_utf16().chain(std::iter::once(0)).collect();
        let drive_type = unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) };
        if drive_type != DRIVE_FIXED_VALUE {
            continue;
        }

        let mut free_to_caller: u64 = 0;
        let mut total: u64 = 0;
        let mut total_free: u64 = 0;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                PCWSTR(wide.as_ptr()),
                Some(&mut free_to_caller),
                Some(&mut total),
                Some(&mut total_free),
            )
        };
        if ok.is_ok() {
            disks.push(Disk {
                letter,
                root: root_str,
                total_bytes: total,
                free_bytes: total_free,
            });
        }
    }
    disks
}

#[cfg(not(windows))]
pub fn list_fixed_disks() -> Vec<Disk> {
    vec![Disk {
        letter: '/',
        root: "/".into(),
        total_bytes: 0,
        free_bytes: 0,
    }]
}
