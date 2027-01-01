// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

use super::*;

#[test]
fn a_failed_write_leaves_the_file_and_no_temporary() {
    let folder = std::env::temp_dir().join(format!("joy-write-file-{}", std::process::id()));
    let path = folder.join("nested/document.txt");
    write_file(&path, b"first").unwrap();
    write_file(&path, b"second").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"second");

    // A folder can't be replaced by a file.
    let taken = folder.join("taken");
    std::fs::create_dir_all(taken.join("inside")).unwrap();
    assert!(write_file(&taken, b"x").unwrap_err().starts_with("Can't write "));
    let mut left: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|entry| entry.unwrap().file_name()).collect();
    left.sort();
    assert_eq!(left, ["nested", "taken"]);
    std::fs::remove_dir_all(&folder).unwrap();
}
