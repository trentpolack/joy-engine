// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

use super::*;

#[test]
fn unix_time_becomes_the_calendar_date_zip_stores() {
    let stamp = |year, month, day, hour, minute, second| ZipTimestamp {
        year,
        month,
        day,
        hour,
        minute,
        second,
    };
    for (seconds, expected) in [
        (0, stamp(1970, 1, 1, 0, 0, 0)),
        (951_782_399, stamp(2000, 2, 28, 23, 59, 59)),
        (951_782_400, stamp(2000, 2, 29, 0, 0, 0)),
        (1_709_251_199, stamp(2024, 2, 29, 23, 59, 59)),
        (1_798_761_599, stamp(2026, 12, 31, 23, 59, 59)),
        (4_107_542_400, stamp(2100, 3, 1, 0, 0, 0)),
    ] {
        assert_eq!(ZipTimestamp::from_unix_seconds(seconds), expected, "{seconds}");
    }
}
