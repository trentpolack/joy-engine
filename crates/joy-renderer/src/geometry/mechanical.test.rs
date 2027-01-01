// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

use super::*;

#[test]
fn revolved_surfaces_reject_invalid_input_without_partial_geometry() {
    let mut vertices = Vec::new();
    let profile = [Vec2::new(1.0, 0.0), Vec2::new(2.0, 3.0), Vec2::new(1.8, 3.0)];
    assert!(append_revolved_surface(&mut vertices, &profile, 24, Vec3::X, Quat::IDENTITY, LinearColor::WHITE));
    let count = vertices.len();
    assert!(vertices.iter().all(|v| Vec3::from(v.normal).is_normalized()));
    assert!(!append_revolved_surface(
        &mut vertices,
        &[Vec2::ZERO, Vec2::splat(f32::NAN)],
        24,
        Vec3::ZERO,
        Quat::IDENTITY,
        LinearColor::WHITE
    ));
    assert!(!append_revolved_surface(
        &mut vertices,
        &profile,
        usize::MAX,
        Vec3::ZERO,
        Quat::IDENTITY,
        LinearColor::WHITE
    ));
    assert_eq!(vertices.len(), count);
}

#[test]
fn offset_loft_has_outward_normals_and_rejects_folded_sections_atomically() {
    let mut output = Vec::new();
    let rotation = Quat::from_rotation_y(0.76);
    let mut sections = [0.0, 1.0, 2.0].map(|z| LoftSection {
        center: Vec3::new(z * 0.4, -z * 0.25, z),
        radii: Vec2::new(1.0 + z * 0.4, 1.0),
    });
    assert!(append_lofted_surface(&mut output, &sections, 24, Vec3::Y, rotation, LinearColor::WHITE));
    assert!(!output.is_empty());
    for face in output.as_chunks::<3>().0 {
        let point = |i: usize| Vec3::from(face[i].position);
        let geometric = (point(1) - point(0)).cross(point(2) - point(0));
        for v in face {
            let normal = Vec3::from(v.normal);
            assert!(normal.is_normalized() && geometric.dot(normal) > 0.0);
            assert!(Vec2::from(v.uv).is_finite());
        }
    }
    let count = output.len();
    sections[2].center.z = 0.9;
    assert!(!append_lofted_surface(&mut output, &sections, 24, Vec3::Y, rotation, LinearColor::WHITE));
    assert_eq!(count, output.len());
}
