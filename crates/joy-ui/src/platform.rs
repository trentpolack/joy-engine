// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! What interfaces need to know of the platform they run on.

/// Whether the program runs on an Apple platform, in a browser or not, where ⌘ is the key that Ctrl is elsewhere.
pub fn is_apple_platform() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        let Some(navigator) = web_sys::window().map(|window| window.navigator()) else {
            return false;
        };
        let platform = navigator.platform().unwrap_or_default();
        let agent = navigator.user_agent().unwrap_or_default();
        ["Mac", "iPhone", "iPad", "iPod"].iter().any(|name| platform.contains(name) || agent.contains(name))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        cfg!(target_vendor = "apple")
    }
}
