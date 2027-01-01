// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

use super::*;

#[test]
fn sources_assemble_in_order_and_entry_points_share_a_module() {
    const FIRST: KernelSpec = KernelSpec::on_buffers("test", "source", "first", 1, 1)
        .prelude(&["prelude"])
        .libraries(&["library"])
        .generate(|source| format!("after {source}"));
    let second = KernelSpec {
        entry: "second",
        ..FIRST
    };
    assert_eq!(FIRST.assembled_source(), "prelude\nlibrary\nsource\nafter source");
    assert_eq!(FIRST.module_key(), second.module_key());
    assert_ne!(FIRST.key(), second.key());
    assert_ne!(
        FIRST.key(),
        KernelSpec {
            source: "other".into(),
            ..FIRST
        }
        .key()
    );
}
