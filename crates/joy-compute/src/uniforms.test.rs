// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

use super::*;

#[test]
fn packs_in_order_and_pads_to_sixteen_bytes() {
    let bytes = UniformWriter::new().f32(1.5).u32(7).i32(-2).bytes();
    assert_eq!(bytes.len(), 16);
    assert_eq!(f32::from_le_bytes(bytes[0..4].try_into().unwrap()), 1.5);
    assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 7);
    assert_eq!(i32::from_le_bytes(bytes[8..12].try_into().unwrap()), -2);
    assert_eq!(UniformWriter::new().bytes().len(), 16);
    assert_eq!(UniformWriter::new().color([0.0; 3]).u32(1).bytes().len(), 32);
}
