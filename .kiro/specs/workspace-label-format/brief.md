# Brief: workspace-label-format

## Problem
People who use Herdr Tower want workspace labels to show both the workspace's existing name and its stable workspace ID in a format that fits their own naming convention. A fixed ID prefix cannot move the ID after the name or add custom separators.

## Current State
The current configuration key is `workspace_label_prefix`, a text value prepended to workspace names by label reconciliation. When unset, the reconciler uses the existing `[<workspace_id>]<workspace_name>` format. The key has no placeholder expansion, so a literal `<workspace_id>` is displayed literally.

## Desired Outcome
Expose a `workspace_label` text setting with template placeholders `<workspace_name>` and `<workspace_id>`. With no value, preserve `[<workspace_id>]<workspace_name>`. For example, `<workspace_name> [<workspace_id>]` renders a workspace named `project` with ID `w2` as `project [w2]`. Reconciliation must not stack its own formatting or remove text from a workspace name.

## Approach
Rename the setting to `workspace_label` and render the template in one pass, substituting the actual workspace ID and the normalized workspace name. Require exactly one `<workspace_name>` so the existing name can be recovered; allow `<workspace_id>` zero or more times. Keep unknown template text literal. Recognize an existing generated label only when the full label matches the active template, avoiding prefix-only stripping of a real workspace name.

## Scope
- **In**: config key registration and set/get/unset behavior; default format; template expansion; reconciliation idempotence and workspace-name preservation; focused tests and user-facing setting documentation.
- **Out**: arbitrary expression syntax, conditional formatting, escaping rules for placeholder-looking literal text, and persisted history for changing templates while the supervisor is stopped.

## Boundary Candidates
- Config value registration, validation, and serialization.
- Workspace label template rendering and reconciliation.
- Config command and reconciliation tests.

## Out of Boundary
- Changing tab or pane label formatting.
- Adding a third-party template engine.

## Upstream / Downstream
- **Upstream**: Herdr workspace IDs and display labels; `tower_config::Config` and the `herdr-tower config` command.
- **Downstream**: supervisor reconciliation and workspace names shown by Herdr.

## Existing Spec Touchpoints
- **Extends**: none; the repository has no existing Kiro specs.
- **Adjacent**: pane and tab ID labeling remain unchanged.

## Constraints
- Keep the implementation within existing Rust config and reconciliation modules.
- The new default must render identically to current ID-prefix behavior.
- A template change made while the supervisor is stopped may leave labels in the previous custom format; handling that case requires persisted format history and is outside this scope.
- The former `workspace_label_prefix` key was recently introduced in this worktree. Preserve or convert a stored legacy value only if it can be done without ambiguous behavior; otherwise document that the key is renamed.
