# Implementation Plan

- [ ] 1. Establish the workspace label configuration contract.
- [x] 1.1 Store the template and resolve legacy prefix values.
  - Add `workspace_label` with the existing default output and define precedence over stored `workspace_label_prefix` values.
  - Convert legacy values without either supported placeholder to `<old-prefix><workspace_name>`; for ambiguous values, use the default unless the new key is present.
  - Add config model tests for default resolution, unambiguous conversion, ambiguous fallback, and explicit new-key precedence.
  - Observable completion: loading config resolves each legacy/default case to the specified effective template.
  - _Boundary: Workspace label config_
  - _Requirements: 1.2, 1.6, 3.1, 3.2_

- [x] 1.2 Register, validate, and document the setting.
  - Register `workspace_label` as a text setting and retire `workspace_label_prefix` for new writes while preserving unset support.
  - Reject templates without exactly one `<workspace_name>` and accept zero or more `<workspace_id>` placeholders; retain other template text literally.
  - Add config command tests for set/get/unset, malformed name-placeholder counts, and zero/repeated ID placeholders.
  - Update `docs/herdr.md` with the default, placeholder rules, rename and ambiguous-value behavior, and stopped-supervisor limitation.
  - Observable completion: config commands accept and return valid templates, reject invalid templates without writing, and the docs describe migration and rendering.
  - _Depends: 1.1_
  - _Boundary: Workspace label config, Setting documentation_
  - _Requirements: 1.1, 1.2, 1.3, 1.4, 1.5, 3.2, 3.3_

- [ ] 2. Implement safe template-based workspace reconciliation.
- [x] 2.1 Render the configured workspace label template.
  - Replace the single `<workspace_name>` with the normalized existing name and each `<workspace_id>` with the current workspace ID.
  - Preserve all other template text literally.
  - Add focused tests for default output, custom name/ID placement, and repeated ID placeholders.
  - Observable completion: a hand-specified template and workspace render to the expected literal label.
  - _Boundary: Workspace label planner_
  - _Requirements: 1.4, 1.5, 1.6, 2.1_

- [ ] 2.2 Match generated labels without stripping workspace-name content.
  - Recognize an existing generated label only when the fixed text on both sides of the name matches the active template for that workspace ID.
  - Preserve full label content when it is not a complete match; keep the reserved dock workspace plain and leave tab/pane behavior unchanged.
  - Add tests for repeat reconciliation, prefix-like and placeholder-like names, non-full matches, and the dock exception.
  - Observable completion: reconciling the same generated label emits no additional rename, while a prefix-only match never deletes name text.
  - _Depends: 2.1_
  - _Boundary: Workspace label planner_
  - _Requirements: 2.2, 2.3, 2.4, 2.5_

- [ ] 3. Connect the effective template to the supervisor.
- [ ] 3.1 Pass the effective config value into workspace reconciliation.
  - Replace the old prefix input with the resolved template at the existing supervisor call site.
  - Keep tab and pane inputs and behavior on their existing paths.
  - Observable completion: each supervisor reconciliation pass receives the configured template or the current default.
  - _Depends: 1.1, 1.2, 2.2_
  - _Boundary: Supervisor integration_
  - _Requirements: 1.1, 1.2, 2.1_

- [ ] 3.2 Verify the integrated config-to-label behavior.
  - Add or update a focused integration assertion showing that a configured template reaches workspace planning and yields the expected display label.
  - Confirm unchanged template input does not produce an extra workspace rename.
  - Observable completion: the integration assertion covers the configured output and idempotent second pass.
  - _Depends: 3.1_
  - _Boundary: Supervisor integration_
  - _Requirements: 2.1, 2.2_
