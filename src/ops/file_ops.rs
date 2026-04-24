use std::path::Path;
use std::process::Command;

/// Open a path in Windows Explorer.
/// - For directories: opens the folder.
/// - For files: opens the containing folder with the file selected.
pub fn open_in_explorer(path: &Path, is_dir: bool) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        if is_dir {
            Command::new("explorer.exe").arg(path).spawn()?;
        } else {
            // `/select,<path>` as one argument — explorer.exe parses the comma itself.
            let arg = format!("/select,{}", path.display());
            Command::new("explorer.exe").arg(arg).spawn()?;
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (path, is_dir);
        Ok(())
    }
}

/// Move a path to the OS trash/recycle bin.
pub fn move_to_trash(path: &Path) -> Result<(), String> {
    trash::delete(path).map_err(|e| e.to_string())
}
