# Research & Design Decisions: Workspace Label Format

## Summary
- **Feature**: `workspace-label-format`
- **Discovery Scope**: Extension
- **Key Findings**:
  - Config keys are declared in `rust/config/src/keys.rs`; values are represented in `tower_config::Config` and set/unset through the existing config command.
  - Workspace reconciliation is planned in `rust/cli/src/idlabels.rs` and receives configuration from the resident supervisor in `rust/cli/src/loopcmd.rs`.
  - Herdr workspace records expose a semantic label and an exact display label, enabling reconciliation to distinguish ordinary name content from the rendered label.

## Research Log

### Existing workspace label configuration and reconciliation
- **Context**: Determine the smallest extension path for a workspace label template.
- **Sources Consulted**: `rust/config/src/keys.rs`; `rust/config/src/lib.rs`; `rust/cli/src/configcmd.rs`; `rust/cli/src/idlabels.rs`; `rust/cli/src/loopcmd.rs`; `rust/herdrx/src/herdr.rs`.
- **Findings**: `workspace_label_prefix` is currently a text key and optional config field. `idlabels::Reconciler` receives that prefix and plans workspace, tab, and pane renames. The supervisor passes the config value into each reconciliation call. `Workspace` exposes both a semantic label and exact display label.
- **Implications**: Keep configuration and rendering in existing paths. Limit the template change to workspace planning and preserve the existing tab and pane branches.

### Dependencies and validation
- **Context**: Decide whether this feature needs a template library or external API research.
- **Sources Consulted**: Existing Rust config key parser and reconciliation modules listed above.
- **Findings**: The syntax has exactly two placeholders and fixed literal text; the project already uses a pure planner for desired labels. No external API or new dependency is required.
- **Implications**: Implement a small validator and renderer using existing Rust types and tests.

## Architecture Pattern Evaluation

| Option | Description | Strengths | Risks / Limitations | Notes |
|--------|-------------|-----------|---------------------|-------|
| Extend config and current planner | Store the template and resolve desired labels in existing reconciliation | Smallest change; follows current config and pure-planning patterns | Matching a previously generated template must use both fixed sides around the name | Selected |
| Add a separate template service/library | Introduce a reusable parsing layer | Could support future syntax | Adds a dependency and abstraction for two placeholders | Rejected as outside current scope |

## Design Decisions

### Decision: Keep template processing in existing config and reconciliation paths
- **Context**: The feature changes one config value and workspace label computation.
- **Alternatives Considered**:
  1. Add a general template engine.
  2. Extend the existing config validation and pure workspace label planner.
- **Selected Approach**: Validate the two supported placeholders in config handling and render/match them in the existing planner.
- **Rationale**: The contract is small, the planner already owns desired label computation, and no new dependency is needed.
- **Trade-offs**: Placeholder matching stays feature-specific and does not provide escaping or conditionals.
- **Follow-up**: Ensure planner behavior is idempotent for labels with text resembling template output.

### Decision: Treat ambiguous legacy prefix values as requiring the documented rename
- **Context**: `workspace_label_prefix` accepted arbitrary literal text, while the new setting interprets placeholder strings.
- **Alternatives Considered**:
  1. Convert every old value and risk changing literal placeholder-like content.
  2. Convert values with no supported placeholders and leave ambiguous values for explicit user migration.
- **Selected Approach**: Convert old values only when they contain neither supported placeholder; an explicit `workspace_label` takes precedence. Retire the old key for new writes and document the rename for ambiguous values.
- **Rationale**: Preserves unambiguous existing prefix behavior without silently changing text meaning.
- **Trade-offs**: Users with ambiguous old values must set the new key themselves.
- **Follow-up**: Test the precedence and legacy conversion cases.

## Risks & Mitigations
- A label from a prior custom template may not be recoverable after the supervisor is stopped during a template change — document this limitation and do not guess by stripping only a prefix.
- A legacy prefix containing placeholder-like text has ambiguous meaning under the new syntax — do not convert it automatically; document the setting rename.
- Template validation and planner matching could diverge — use the same placeholder contract and cover each accepted/rejected shape in focused tests.

## References
- `rust/config/src/keys.rs` — user-facing setting registry.
- `rust/config/src/lib.rs` — persisted config shape.
- `rust/cli/src/configcmd.rs` — config command validation and persistence.
- `rust/cli/src/idlabels.rs` — workspace label planner and reconciler.
- `rust/cli/src/loopcmd.rs` — supervisor integration.
- `rust/herdrx/src/herdr.rs` — semantic and exact workspace label fields.
- `docs/herdr.md` — existing user-facing ID label documentation.
