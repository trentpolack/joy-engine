# Live Tuning
The engine's `development` module owns numeric configuration metadata, draft validation, history, panels, and persistence adapters. Games own defaults and decide when accepted values affect gameplay: immediately, on the next spawn, or after restart.

`ConfigField` describes labels, bounds, units, defaults, and application timing. `ConfigSession` owns accepted values and undo history; `ConfigPanel` presents them in the development dock. `LiveTuning` connects registered fields to game-owned state. Keep complete validation ahead of mutation so a rejected edit cannot partially change a session.

Session tuning does not imply a saved source change. Native persistence can target the declared project file; browser workflows export data or use explicit host support. Show save failures and preserve the draft. New sessions and replaced runtime owners must not retain references to previous tuning targets.

`DevEditors` shows a game's standard development editors (the post-processing editor for its level's global volume and, with a `TuningPanel`, the TUNE panel) from the first frame development tools are on. Call `DevEditors::show(frame.dev_tools, options)` every frame in the input phase, so an edit takes effect in the frame that hears it. `development_file` names the source-checkout files they save to in native development builds. `ConfigField::new` builds a field from one row of arguments.

Game defaults live in Rust configuration modules; external override documents are validated serialized data. See [JoyGames config tuning](https://github.com/trentpolack/JoyGames/blob/develop/docs/development/config-tuning.md) and the public API for current field and persistence contracts.
