// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Writing a file in place without leaving half of one behind.

use std::path::Path;

/// Write `bytes` to `path` through a temporary file beside it and a rename, creating its folder, so a failed write
/// never leaves a truncated file. A link is written through, and an existing file keeps its permissions.
pub fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(folder) = path.parent().filter(|folder| !folder.as_os_str().is_empty()) {
        std::fs::create_dir_all(folder).map_err(|error| format!("Can't create {}: {error}", folder.display()))?;
    }
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let name = target.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let temporary = target.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    let write = || {
        std::fs::write(&temporary, bytes)?;
        if let Ok(existing) = std::fs::metadata(&target) {
            std::fs::set_permissions(&temporary, existing.permissions())?;
        }
        std::fs::rename(&temporary, &target)
    };
    write().map_err(|error| {
        let _ = std::fs::remove_file(&temporary);
        format!("Can't write {}: {error}", path.display())
    })
}

#[cfg(test)]
#[path = "file.test.rs"]
mod tests;
