// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The 3D preview: a baked material on a shape under a studio or sky light, drawn by the engine's renderer. A bake comes
//! from the evaluation's device as pixels (`material`), because the preview draws on the window's.

pub mod environments;
pub mod material;
pub mod scene;
pub mod shapes;
