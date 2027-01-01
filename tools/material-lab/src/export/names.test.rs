// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

use super::*;

#[test]
fn slugs() {
    assert_eq!(slug("Painted Metal (old)"), "painted-metal-old");
    assert_eq!(slug("★"), "material");
    // NFKD splits the accent off, and the accent separates words.
    assert_eq!(slug("Résumé"), "re-sume");
    assert_eq!(slug("ＦＵＬＬ ｗｉｄｔｈ"), "full-width");
}
