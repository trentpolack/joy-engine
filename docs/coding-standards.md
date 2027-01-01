# Coding Standards
Use a small procedural composition root, stateful owners with documented lifetimes, and plain records for data. A reader should follow startup, one frame, failure, and teardown without reconstructing hidden state. Keep one primary responsibility per module and prefer named intermediate data over dense expressions.

Rust is the runtime language. Games may move gameplay rules and behavior into sandboxed Lua [game scripts](rust-game-script.md) for hot reload; engine systems, simulation loops, and anything performance-critical stay in Rust, and scripts keep the same determinism rules. Follow [Rust Coding Standards](rust-coding-standards.md) for modules, ownership, public contracts, determinism, shaders, and formatting. `rustfmt` is authoritative for Rust layout. JoyCore remains the reference for readable organization, intent comments, and separation of configuration from transient state; adapt those principles to Rust ownership rather than copying another engine's architecture.

## Public Contracts and Ownership
Document units, coordinate spaces, mutation, ownership, and failure at public boundaries. Validate authored data once and return typed errors. Keep resource acquisition and release together; independent sessions must not share mutable global gameplay state. Use IDs and explicit collaborators where cross-owner references would obscure lifetimes.

Keep the main execution path near the top of a module and narrow helpers below. Comments explain constraints, decisions, and non-obvious tradeoffs. Do not narrate syntax, compress source, or leave commented-out code as a substitute for cleanup.

## Configuration and Behavior
Games own tuning and palettes in Rust configuration modules. External documents require an explicit validated serialization boundary. Use enums or scoped constants for meaningful state and vocabulary, preserving serialized spellings. Engine defaults belong beside the mechanism they configure.

Preserve time units, update order, random-number consumption, collision behavior, and rendering order during structural refactors. Keep intentional behavior changes separate. Gameplay randomness stays independent from cosmetic randomness; deterministic scenarios use seeded streams and portable numerical helpers.

## Lua Game State
Use the [generated LuaLS definitions](rust-game-script.md#lua-editor-definitions) for engine and game bindings registered in Rust. Describe shared Lua-owned records once in the game's checked-in `types.d.lua` at the project root. Mark it `---@meta`, prefix type names with the game name, and keep it out of runtime assets, script lists, and generated directories. Model the live state, including nested collections, optional fields, and variants. A Rust presentation snapshot can omit fields used by the simulation.

Annotate hook and helper parameters and return values with `---@param` and `---@return`. Let LuaLS infer loop variables and intermediate expressions. If a type is lost, fix the owning field or function signature first. Use `---@cast` only where a guard or a documented invariant identifies a specific variant. Update the declarations with the code that constructs and consumes the records, and check both editor diagnostics and runtime behavior.

## FORM Authoring
Use `const` for immutable values, lookup tables, fixed calculations, and finished geometry. Keep `let` for reassignment, `ref` arguments, and geometry or instance builders that will be edited. A constant holds a frozen snapshot of geometry or instances read from a variable, leaving that variable editable; use `copy()` when a separate editable value of a constant is needed.

Use `for index in start..end` for ascending, exclusive integer ranges, and `foreach item in collection` when only list values are needed. Use `wrangle` for geometry and instance attribute domains. Author enums on multiple lines with PascalCase entries, preserving member order and keeping FORM spellings separate from persistent game IDs when they differ:

```text
enum Kind {
  Tower,
  Block,
  Hall,
  Stack,
  Relay
}
```

## Node and Extension Tooling
JavaScript remains appropriate for build orchestration, captures, deployment, patch delivery, and browser infrastructure. The VS Code extension may use TypeScript for its host API. These tools must not become a second game or engine implementation.

Use readable native modules, descriptive names, explicit state, small functions, and documented JSDoc contracts where useful. Keep two-space formatting and the existing tooling conventions: braces around every branch (never a single-line `if`), `if(`/`for(`/`while(` spacing, no unnecessary trailing commas, compound assignment without a space before the operator (`x+= 1`), no spaces around `*`, `/`, or exponents while `+` and `-` keep them, readable grouped arithmetic, and JSDoc function descriptions starting on the line after the opening `/**`. Classes suit resource-owning state; ordinary data should remain plain records. Declare cleanup and callback ownership explicitly, including subprocesses, servers, file handles, and listeners.

Keep configuration and mutable state distinct. Validate filesystem/network boundaries, preserve existing paths and serialized values, and avoid dense callback chains with hidden side effects. Maintain the npm workspace metadata and root lockfile when dependencies change.

## Review Checklist
- Can a reader identify owners, collaborators, data, and the main control path?
- Are units, coordinates, mutation, and failure documented?
- Are authored inputs validated before mutating accepted state?
- Do native and browser builds share simulation and content code?
- Did checks and the affected builds run, with captures for visual changes?
