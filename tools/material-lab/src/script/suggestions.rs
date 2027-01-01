// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! "Did you mean" hints for misspelt names.

use joy_engine::node_graph::js;

/// Edit distance counting insertions, deletions, substitutions and swaps of neighboring letters (optimal string
/// alignment), so `fmb` is one edit from `fbm`.
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<u16> = a.encode_utf16().collect();
    let b: Vec<u16> = b.encode_utf16().collect();
    let rows = a.len() + 1;
    let columns = b.len() + 1;
    let mut table = vec![0usize; rows * columns];
    for i in 0..rows {
        table[i * columns] = i;
    }
    for (j, cell) in table.iter_mut().enumerate().take(columns) {
        *cell = j;
    }
    for i in 1..rows {
        for j in 1..columns {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (table[(i - 1) * columns + j] + 1)
                .min(table[i * columns + j - 1] + 1)
                .min(table[(i - 1) * columns + j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(table[(i - 2) * columns + j - 2] + 1);
            }
            table[i * columns + j] = best;
        }
    }
    table[rows * columns - 1]
}

/// The closest candidate to a misspelt name, or `None` when nothing is close enough to be a plausible typo. A case-only
/// difference always wins.
pub fn closest_name<'a>(name: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let lower = name.to_lowercase();
    let allowed = (js::utf16_len(name) / 3).max(1);
    let mut best = None;
    let mut best_distance = usize::MAX;
    for candidate in candidates {
        if candidate == name {
            continue;
        }
        let candidate_lower = candidate.to_lowercase();
        if candidate_lower == lower {
            return Some(candidate);
        }
        let distance = edit_distance(&lower, &candidate_lower);
        if distance <= allowed && distance < best_distance {
            best = Some(candidate);
            best_distance = distance;
        }
    }
    best
}

/// ` Did you mean 'x'?` for the closest candidate, or an empty string.
pub fn did_you_mean<'a>(name: &str, candidates: impl IntoIterator<Item = &'a str>) -> String {
    match closest_name(name, candidates) {
        Some(suggestion) => format!(" Did you mean '{suggestion}'?"),
        None => String::new(),
    }
}
