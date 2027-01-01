// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

use super::*;

#[test]
fn resources_come_back_when_the_last_handle_drops_and_trim_to_a_budget() {
    let pool: Pool<u32, String> = Pool::default();
    let first = pool.acquire(4, 64, || "first".into());
    let shared = first.clone();
    drop(first);
    assert_eq!(pool.idle_bytes(), 0, "still in use");
    drop(shared);
    assert_eq!(pool.idle_bytes(), 64);

    // The same key reuses it; another key doesn't.
    let other = pool.acquire(8, 128, || "other".into());
    let again = pool.acquire(4, 64, || unreachable!("one is idle"));
    assert_eq!((again.as_str(), other.as_str(), pool.idle_bytes()), ("first", "other", 0));

    drop((again, other));
    pool.trim(150);
    assert!(pool.idle_bytes() <= 150 && pool.idle_bytes() > 0);
    pool.trim(0);
    assert_eq!(pool.idle_bytes(), 0);
}
