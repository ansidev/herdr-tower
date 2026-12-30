// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ORASCOPE Co.,Ltd. (https://www.orascope.net)

//! Workspace names and only the first tab carry `[wX]` automatically.
//! The HERDR-TOWER dock workspace and its tab keep their plain names.
//! The resident supervisor checks each server every ten seconds and writes
//! only differences, so user renames and tab moves converge without idle
//! rename traffic. Pane IDs remain controlled by `id_labels`.
//! Herdr's typed reader keeps semantic names separate from raw display names,
//! so dock/usage keepers and creation requests do not fight these prefixes.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use herdrx::{Herdr, Pane, Tab, Workspace};

/// How often each server's names are reconciled. Names drift when a person
/// renames something or a pane moves, which is rare; a pass every two
/// seconds asking for every tab would be the cost of nothing.
pub const INTERVAL: Duration = Duration::from_secs(10);

/// One name to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rename {
    Workspace {
        workspace_id: String,
        label: String,
    },
    Tab {
        tab_id: String,
        label: String,
    },
    /// `None` takes the pane's name away: an exempt pane whose name was only
    /// an ID prefix.
    Pane {
        pane_id: String,
        label: Option<String>,
    },
}

/// Tabs whose panes keep plain names: dock, usage, and a dock tab being made.
/// Known by their semantic names under a legacy ID prefix, or by
/// the dock's `dock-active`
/// claim and the usage board's token on a pane in them — the same marks the
/// dock and the usage tab are found by everywhere else.
pub fn exempt_tabs<'a>(tabs: &'a [Tab], panes: &'a [Pane]) -> HashSet<&'a str> {
    let by_name = tabs
        .iter()
        .filter(|tab| {
            herdrx::strip_id_prefix(&tab.label) == crate::dockcmd::TAB_LABEL
                || crate::usagetab::is_usage_label(&tab.label)
                // A dock tab being made is found again by its semantic request
                // label after a lost reply. Its pane is exempt as well.
                || crate::dockcmd::tab_request_id(&tab.label).is_some()
        })
        .map(|tab| tab.tab_id.as_str());
    let by_mark = panes
        .iter()
        .filter(|pane| {
            pane.tokens.contains_key(crate::dockcmd::ACTIVE_TOKEN)
                || crate::usagetab::is_usage_pane(pane)
        })
        .map(|pane| pane.tab_id.as_str());
    by_name
        .chain(by_mark)
        .filter(|tab_id| !tab_id.is_empty())
        .collect()
}

/// Render a workspace label template for one workspace: every
/// `<workspace_id>` in the template text takes the workspace's ID, then the
/// single `<workspace_name>` takes the normalized existing name. IDs are
/// substituted before the name is inserted, so name text that resembles a
/// placeholder stays literal; all other template text is preserved verbatim.
pub fn render_workspace_label(template: &str, workspace_id: &str, name: &str) -> String {
    template
        .replace(tower_config::WORKSPACE_ID_PLACEHOLDER, workspace_id)
        .replacen(tower_config::WORKSPACE_NAME_PLACEHOLDER, name, 1)
}

/// The template a configured workspace label means: the text itself when it
/// already is a template, a legacy `workspace_label_prefix` value — which
/// carries no placeholder — as `<prefix><workspace_name>`, and
/// [`tower_config::DEFAULT_WORKSPACE_LABEL`] when nothing is set.
fn workspace_label_template(configured: Option<&str>) -> std::borrow::Cow<'_, str> {
    match configured {
        Some(label) if label.contains(tower_config::WORKSPACE_NAME_PLACEHOLDER) => {
            std::borrow::Cow::Borrowed(label)
        }
        Some(prefix) => std::borrow::Cow::Owned(format!(
            "{prefix}{}",
            tower_config::WORKSPACE_NAME_PLACEHOLDER
        )),
        None => std::borrow::Cow::Borrowed(tower_config::DEFAULT_WORKSPACE_LABEL),
    }
}

/// The name a display label carries when it is exactly what `template`
/// renders for `workspace_id`: the text between the template's two fixed
/// sides, with every `<workspace_id>` expanded for this workspace. `None`
/// when the label is not a full match — sharing only the leading or only
/// the trailing fixed text proves nothing, so a label that merely resembles
/// generated output is never stripped.
fn generated_workspace_name<'a>(
    template: &str,
    workspace_id: &str,
    display_label: &'a str,
) -> Option<&'a str> {
    let (before, after) = template.split_once(tower_config::WORKSPACE_NAME_PLACEHOLDER)?;
    let before = before.replace(tower_config::WORKSPACE_ID_PLACEHOLDER, workspace_id);
    let after = after.replace(tower_config::WORKSPACE_ID_PLACEHOLDER, workspace_id);
    display_label
        .strip_prefix(before.as_str())?
        .strip_suffix(after.as_str())
}

/// Desired display names, computed without I/O. Herdr's tab.list is in visual
/// order; number is a stable identity, so the first listed tab gets the prefix.
pub fn plan(workspaces: &[Workspace], tabs: &[Tab], panes: &[Pane], pane_ids: bool) -> Vec<Rename> {
    plan_with_label(workspaces, tabs, panes, None, None, pane_ids)
}

/// `workspace_label` is the configured workspace label — a template, or a
/// legacy prefix value — and `previous_label` the one the last pass used, so
/// a label generated before a template change is still recognised by both
/// fixed sides instead of being stripped or doubled.
fn plan_with_label(
    workspaces: &[Workspace],
    tabs: &[Tab],
    panes: &[Pane],
    previous_label: Option<&str>,
    workspace_label: Option<&str>,
    pane_ids: bool,
) -> Vec<Rename> {
    let mut out = Vec::new();
    out.extend(workspaces.iter().filter_map(|ws| {
        if !herdrx::is_workspace_id(&ws.workspace_id) {
            return None;
        }
        let want = if herdrx::plain_display_label(&ws.display_label) == crate::dockcmd::LABEL {
            crate::dockcmd::LABEL.to_string()
        } else {
            let template = workspace_label_template(workspace_label);
            let name = generated_workspace_name(&template, &ws.workspace_id, &ws.display_label)
                .or_else(|| {
                    previous_label.and_then(|previous| {
                        generated_workspace_name(
                            &workspace_label_template(Some(previous)),
                            &ws.workspace_id,
                            &ws.display_label,
                        )
                    })
                })
                .map(str::to_string)
                .unwrap_or_else(|| ws.display_label.trim_start_matches(' ').to_string());
            render_workspace_label(&template, &ws.workspace_id, &name)
        };
        (want != ws.display_label).then(|| Rename::Workspace {
            workspace_id: ws.workspace_id.clone(),
            label: want,
        })
    }));
    let mut first: HashMap<&str, usize> = HashMap::new();
    for (i, tab) in tabs.iter().enumerate() {
        if !herdrx::is_herdr_id(&tab.tab_id) || !herdrx::is_workspace_id(&tab.workspace_id) {
            continue;
        }
        first.entry(&tab.workspace_id).or_insert(i);
    }
    out.extend(tabs.iter().enumerate().filter_map(|(i, tab)| {
        let first_index = first.get(tab.workspace_id.as_str())?;
        if !herdrx::is_herdr_id(&tab.tab_id) {
            return None;
        }
        let plain = herdrx::plain_display_label(&tab.display_label);
        let want = if plain == crate::dockcmd::TAB_LABEL || i != *first_index {
            plain.to_string()
        } else {
            herdrx::workspace_id_label(&tab.workspace_id, &tab.display_label)
        };
        (want != tab.display_label).then(|| Rename::Tab {
            tab_id: tab.tab_id.clone(),
            label: want,
        })
    }));
    if !pane_ids {
        return out;
    }
    let exempt = exempt_tabs(tabs, panes);
    let (own, prefixed): (Vec<&Pane>, Vec<&Pane>) = panes
        .iter()
        .partition(|pane| exempt.contains(pane.tab_id.as_str()));
    out.extend(own.into_iter().filter_map(|pane| {
        let current = pane.label.as_deref().unwrap_or_default();
        let plain = herdrx::strip_id_prefix(current);
        (plain != current).then(|| Rename::Pane {
            pane_id: pane.pane_id.clone(),
            label: (!plain.is_empty()).then(|| plain.to_string()),
        })
    }));
    out.extend(
        herdrx::id_label_renames(prefixed.into_iter().map(|pane| {
            (
                pane.pane_id.as_str(),
                pane.label.as_deref().unwrap_or_default(),
            )
        }))
        .into_iter()
        .map(|(pane_id, label)| Rename::Pane {
            pane_id,
            label: Some(label),
        }),
    );
    out
}

/// The supervisor's side: when each server was last reconciled, which kinds
/// of failure have been logged already, and the workspace label template
/// each server last reconciled under — a template change must not make one
/// backend's tick hide the old template another backend's labels still need.
#[derive(Default)]
pub struct Reconciler {
    last: HashMap<String, Instant>,
    logged: HashSet<String>,
    workspace_labels: HashMap<String, Option<String>>,
}

impl Reconciler {
    /// Reconciles one server's names if [`INTERVAL`] has passed since the
    /// last time, from the pane list the pass already read. Returns the lines
    /// worth logging: a failure of a kind not logged before, once per
    /// supervisor — a rename that keeps failing is retried every interval,
    /// and saying so every interval would bury the log.
    /// Seeds a backend's last successfully applied workspace template after a
    /// supervisor restart. A value already held by this reconciler wins.
    pub fn seed_workspace_label(&mut self, backend: &str, template: Option<String>) {
        self.workspace_labels
            .entry(backend.to_string())
            .or_insert(template);
    }

    /// The last template whose workspace renames all succeeded for this backend.
    pub fn workspace_label_template(&self, backend: &str) -> Option<&str> {
        self.workspace_labels
            .get(backend)
            .and_then(Option::as_deref)
    }

    pub fn tick(
        &mut self,
        h: &Herdr,
        backend: &str,
        panes: &[Pane],
        enabled: bool,
        workspace_label: Option<&str>,
        now: Instant,
    ) -> Vec<String> {
        if self
            .last
            .get(backend)
            .is_some_and(|at| now.duration_since(*at) < INTERVAL)
        {
            return Vec::new();
        }
        self.last.insert(backend.to_string(), now);
        let tabs = match h.tabs() {
            Ok(tabs) => tabs,
            Err(e) => return self.once("tab.list", &e).into_iter().collect(),
        };
        let workspaces = match h.workspaces() {
            Ok(workspaces) => workspaces,
            Err(e) => return self.once("workspace.list", &e).into_iter().collect(),
        };
        let mut lines = Vec::new();
        let mut workspace_rename_failed = false;
        for rename in plan_with_label(
            &workspaces,
            &tabs,
            panes,
            self.workspace_labels
                .get(backend)
                .and_then(Option::as_deref),
            workspace_label,
            enabled,
        ) {
            let (what, result) = match &rename {
                Rename::Workspace {
                    workspace_id,
                    label,
                } => ("workspace.rename", h.rename_workspace(workspace_id, label)),
                Rename::Tab { tab_id, label } => ("tab.rename", h.rename_tab(tab_id, label)),
                Rename::Pane {
                    pane_id,
                    label: Some(label),
                } => ("pane.rename", h.rename_pane(pane_id, label)),
                Rename::Pane {
                    pane_id,
                    label: None,
                } => ("pane.rename", h.clear_pane_name(pane_id)),
            };
            if let Err(e) = result {
                workspace_rename_failed |= matches!(&rename, Rename::Workspace { .. });
                lines.extend(self.once(what, &e));
            }
        }
        if !workspace_rename_failed && self
            .workspace_labels
            .get(backend)
            .and_then(Option::as_deref)
            != workspace_label
        {
            self.workspace_labels
                .insert(backend.to_string(), workspace_label.map(str::to_owned));
        }
        lines
    }

    /// A line for this failure, unless one of its kind — the call and the
    /// server's error code — was logged already.
    fn once(&mut self, what: &str, error: &herdrx::Error) -> Option<String> {
        let kind = match error {
            herdrx::Error::Api(api) => format!("{what}: {}", api.code),
            _ => format!("{what}: unreachable"),
        };
        self.logged
            .insert(kind)
            .then(|| format!("id labels: {what} failed: {error} (retried; said once)"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn workspace(id: &str, label: &str) -> Workspace {
        serde_json::from_value(json!({ "workspace_id": id, "label": label })).unwrap()
    }
    fn tab(id: &str, number: u32, label: &str) -> Tab {
        serde_json::from_value(json!({ "tab_id": id,
            "workspace_id": id.split(':').next().unwrap(), "number": number, "label": label
        }))
        .unwrap()
    }
    fn pane(id: &str, tab_id: &str, label: Option<&str>) -> Pane {
        serde_json::from_value(json!({ "pane_id": id, "tab_id": tab_id,
            "workspace_id": id.split(':').next().unwrap(), "label": label
        }))
        .unwrap()
    }
    fn applied(
        ws: &[Workspace],
        tabs: &[Tab],
        panes: &[Pane],
        renames: &[Rename],
    ) -> (Vec<Workspace>, Vec<Tab>, Vec<Pane>) {
        let (mut ws, mut tabs, mut panes) = (ws.to_vec(), tabs.to_vec(), panes.to_vec());
        for rename in renames {
            match rename {
                Rename::Workspace {
                    workspace_id,
                    label,
                } => {
                    let w = ws
                        .iter_mut()
                        .find(|w| &w.workspace_id == workspace_id)
                        .unwrap();
                    *w = workspace(workspace_id, label);
                }
                Rename::Tab { tab_id, label } => {
                    let t = tabs.iter_mut().find(|t| &t.tab_id == tab_id).unwrap();
                    *t = tab(tab_id, t.number, label);
                }
                Rename::Pane { pane_id, label } => {
                    panes
                        .iter_mut()
                        .find(|p| &p.pane_id == pane_id)
                        .unwrap()
                        .label = label.clone();
                }
            }
        }
        (ws, tabs, panes)
    }

    #[test]
    fn workspace_and_first_tab_ids_are_always_on_and_idempotent() {
        for pane_ids in [false, true] {
            let ws = [workspace("w2", "project"), workspace("w3B", "")];
            // API list order is visual order; stable numbers may differ.
            let tabs = [
                tab("w2:t9", 9, "first"),
                tab("w2:t1", 1, "[w2:t1] third"),
                tab("w2:t2", 2, "[w2] second"),
                tab("w3B:t1", 1, ""),
            ];
            let renames = plan(&ws, &tabs, &[], pane_ids);
            let (ws, tabs, panes) = applied(&ws, &tabs, &[], &renames);
            assert_eq!(ws[0].display_label, "[w2]project");
            assert_eq!(ws[1].display_label, "[w3B]");
            assert_eq!(
                tabs.iter()
                    .map(|t| t.display_label.as_str())
                    .collect::<Vec<_>>(),
                ["[w2]first", "third", "second", "[w3B]"]
            );
            assert!(
                plan(&ws, &tabs, &panes, pane_ids).is_empty(),
                "no idle writes"
            );
        }
    }

    #[test]
    fn workspace_label_change_after_restart_uses_persisted_template() {
        let ws = [workspace("w2", "[w2] project")];
        let got = plan_with_label(
            &ws,
            &[],
            &[],
            Some("[<workspace_id>] <workspace_name>"),
            Some("<workspace_name> [<workspace_id>]"),
            false,
        );
        assert_eq!(
            got,
            [Rename::Workspace {
                workspace_id: "w2".into(),
                label: "project [w2]".into(),
            }]
        );
    }

    #[test]
    fn configured_workspace_label_replaces_the_id_format_and_preserves_name() {
        // A legacy prefix value means `<prefix><workspace_name>`; once applied,
        // both fixed sides of the active template recognise the generated
        // label, so the same pass writes nothing.
        let ws = [workspace("w2", "[w2]project")];
        let got = plan_with_label(
            &ws,
            &[],
            &[],
            Some(tower_config::DEFAULT_WORKSPACE_LABEL),
            Some("[team]"),
            false,
        );
        assert_eq!(
            got,
            [Rename::Workspace {
                workspace_id: "w2".into(),
                label: "[team]project".into(),
            }]
        );
        let (ws, _, _) = applied(&ws, &[], &[], &got);
        assert!(plan_with_label(&ws, &[], &[], Some("[team]"), Some("[team]"), false).is_empty());
        // Back on the default template the previous template still recognises
        // its own generated label by both fixed sides, so only the template
        // changes — the name is not doubled.
        assert_eq!(
            plan_with_label(&ws, &[], &[], Some("[team]"), None, false),
            [Rename::Workspace {
                workspace_id: "w2".into(),
                label: "[w2]project".into(),
            }]
        );
    }

    #[test]
    fn generated_workspace_label_is_recognized_by_both_template_sides() {
        // `<workspace_name> [<workspace_id>]` applied once: the fixed text on
        // both sides of the name proves the label was generated, so repeated
        // reconciliation writes nothing.
        let template = "<workspace_name> [<workspace_id>]";
        let ws = [workspace("w7", "api [w7]")];
        assert!(
            plan_with_label(&ws, &[], &[], None, Some(template), false).is_empty(),
            "already generated: no second rename"
        );
        // A workspace the template has not reached yet is rendered once.
        let ws = [workspace("w8", "plain")];
        let got = plan_with_label(&ws, &[], &[], None, Some(template), false);
        assert_eq!(
            got,
            [Rename::Workspace {
                workspace_id: "w8".into(),
                label: "plain [w8]".into(),
            }]
        );
        let (ws, _, _) = applied(&ws, &[], &[], &got);
        assert!(plan_with_label(&ws, &[], &[], None, Some(template), false).is_empty());
    }

    #[test]
    fn partial_id_prefix_is_kept_when_the_template_does_not_fully_match() {
        let template = "[<workspace_id>] <workspace_name> done";
        let ws = [workspace("w2", "[w2] report")];
        let got = plan_with_label(&ws, &[], &[], None, Some(template), false);
        assert_eq!(
            got,
            [Rename::Workspace {
                workspace_id: "w2".into(),
                label: "[w2] [w2] report done".into(),
            }]
        );
    }

    #[test]
    fn workspace_label_matching_only_the_prefix_keeps_the_whole_label() {
        // `[team] <workspace_name> done`: `[team] report` shares the leading
        // fixed text but not the trailing one, so no full match exists and
        // the entire display label becomes name content — nothing is
        // stripped for sharing a prefix.
        let template = "[team] <workspace_name> done";
        let ws = [workspace("w2", "[team] report")];
        let got = plan_with_label(&ws, &[], &[], None, Some(template), false);
        assert_eq!(
            got,
            [Rename::Workspace {
                workspace_id: "w2".into(),
                label: "[team] [team] report done".into(),
            }]
        );
    }

    #[test]
    fn workspace_names_resembling_placeholders_or_prefixes_are_preserved() {
        // Names that look like template syntax stay literal: IDs are
        // substituted before the name is inserted, and a generated label is
        // recognised by both fixed sides, so neither pass re-reads the name.
        for name in [
            "<workspace_id> literal",
            "<workspace_name> nested",
            "[team] report",
        ] {
            let ws = [workspace("w2", name)];
            let got = plan_with_label(&ws, &[], &[], None, None, false);
            let (ws, _, _) = applied(&ws, &[], &[], &got);
            assert!(
                plan_with_label(&ws, &[], &[], None, None, false).is_empty(),
                "{name}: no idle writes"
            );
            assert!(
                ws[0].display_label.ends_with(name),
                "{name}: {}",
                ws[0].display_label
            );
        }
    }

    #[test]
    fn dock_workspace_stays_plain_under_a_custom_template() {
        let template = "<workspace_name> [<workspace_id>]";
        let docked = format!("[w9] {}", crate::dockcmd::LABEL);
        let ws = [workspace("w9", &docked)];
        let got = plan_with_label(&ws, &[], &[], None, Some(template), false);
        assert_eq!(
            got,
            [Rename::Workspace {
                workspace_id: "w9".into(),
                label: crate::dockcmd::LABEL.into(),
            }]
        );
        let (ws, _, _) = applied(&ws, &[], &[], &got);
        assert!(plan_with_label(&ws, &[], &[], None, Some(template), false).is_empty());
    }

    #[test]
    fn workspace_template_default_output_matches_id_prefix_format() {
        assert_eq!(
            render_workspace_label(
                tower_config::DEFAULT_WORKSPACE_LABEL,
                "w2",
                "project",
            ),
            "[w2]project"
        );
    }

    #[test]
    fn workspace_template_places_name_and_id_where_the_template_puts_them() {
        assert_eq!(
            render_workspace_label("<workspace_name> · <workspace_id>", "w7", "api"),
            "api · w7"
        );
        // Zero `<workspace_id>` placeholders: the ID simply does not appear.
        assert_eq!(
            render_workspace_label("repo: <workspace_name>!", "w7", "api"),
            "repo: api!"
        );
        // Literal text around the placeholders is preserved verbatim.
        assert_eq!(
            render_workspace_label(
                "[<workspace_id>] <workspace_name> (was <workspace_id>)",
                "w7",
                "api",
            ),
            "[w7] api (was w7)"
        );
    }

    #[test]
    fn workspace_template_repeats_every_id_placeholder() {
        assert_eq!(
            render_workspace_label(
                "<workspace_id>/<workspace_name>/<workspace_id>",
                "w3B",
                "tower",
            ),
            "w3B/tower/w3B"
        );
    }

    #[test]
    fn workspace_template_name_text_resembling_a_placeholder_stays_literal() {
        // IDs are substituted in the template before the name is inserted, so
        // a name holding placeholder-like text is never re-scanned.
        assert_eq!(
            render_workspace_label(
                "[<workspace_id>]<workspace_name>",
                "w2",
                "<workspace_id> literal",
            ),
            "[w2]<workspace_id> literal"
        );
        assert_eq!(
            render_workspace_label(
                "<workspace_name>",
                "w2",
                "<workspace_name> nested",
            ),
            "<workspace_name> nested"
        );
    }

    #[test]
    fn dock_sidebar_and_tab_keep_plain_names_without_idle_writes() {
        let dock = crate::dockcmd::LABEL;
        for pane_ids in [false, true] {
            for raw in [
                dock.to_string(),
                format!("[w9] {dock}"),
                format!("[w9]{dock}"),
                format!("[w2] [w9:t1] {dock}"),
                format!("[w9:t1] {dock}"),
            ] {
                for dock_first in [false, true] {
                    let ws = [workspace("w9", &raw), workspace("w2", "herdr-tower")];
                    let dock_tab = tab("w9:t1", 1, &raw);
                    let other_tab = tab("w9:t2", 2, "other");
                    let tabs = if dock_first {
                        [dock_tab, other_tab]
                    } else {
                        [other_tab, dock_tab]
                    };
                    let got = plan(&ws, &tabs, &[], pane_ids);
                    let (ws, tabs, _) = applied(&ws, &tabs, &[], &got);
                    assert_eq!(ws[0].display_label, dock);
                    assert_eq!(
                        ws[1].display_label, "[w2]herdr-tower",
                        "ordinary repository workspace"
                    );
                    let dock_index = if dock_first { 0 } else { 1 };
                    assert_eq!(tabs[dock_index].display_label, dock);
                    assert_eq!(
                        tabs[1 - dock_index].display_label,
                        if dock_first { "other" } else { "[w9]other" }
                    );
                    assert_eq!(
                        ws[0].label, dock,
                        "wire round trip preserves keeper identity"
                    );
                    assert_eq!(tabs[dock_index].label, dock);
                    assert!(
                        plan(&ws, &tabs, &[], pane_ids).is_empty(),
                        "idempotent: no idle writes"
                    );
                }
            }
        }
    }

    #[test]
    fn moving_a_newer_tab_left_keeps_stable_numbers_and_moves_the_prefix() {
        // tab.list is in visual order; moving a tab does not change its number.
        let tabs = [tab("w2:t9", 9, "newer"), tab("w2:t1", 1, "[w2] older")];
        let got = plan(&[], &tabs, &[], false);
        assert_eq!(
            got,
            [
                Rename::Tab {
                    tab_id: "w2:t9".into(),
                    label: "[w2]newer".into()
                },
                Rename::Tab {
                    tab_id: "w2:t1".into(),
                    label: "older".into()
                },
            ]
        );
        let (_, tabs, _) = applied(&[], &tabs, &[], &got);
        assert_eq!(tabs[0].number, 9);
        assert_eq!(tabs[1].number, 1);
        assert!(plan(&[], &tabs, &[], false).is_empty());
    }

    #[test]
    fn manual_rename_reorder_and_first_tab_close_converge() {
        let ws = [workspace("w2", "changed by user")];
        let tabs = [
            tab("w2:t2", 2, "new first"),
            tab("w2:t1", 1, "[w2] old first"),
        ];
        let got = plan(&ws, &tabs, &[], false);
        let (ws, tabs, _) = applied(&ws, &tabs, &[], &got);
        assert_eq!(ws[0].display_label, "[w2]changed by user");
        assert_eq!(tabs[0].display_label, "[w2]new first");
        assert_eq!(tabs[1].display_label, "old first");
        let got = plan(&ws, &tabs[1..], &[], false);
        assert_eq!(
            got,
            [Rename::Tab {
                tab_id: "w2:t1".into(),
                label: "[w2]old first".into()
            }]
        );
    }

    #[test]
    fn dock_and_creation_request_names_still_match_after_wire_round_trip() {
        let request = crate::dockcmd::tab_request_label("100000000000-a");
        for name in [
            crate::dockcmd::TAB_LABEL,
            crate::usagetab::LABEL,
            request.as_str(),
        ] {
            let ws = [workspace("w9", name)];
            let tabs = [tab("w9:t2", 1, name)];
            let panes = [pane("w9:p2", "w9:t2", Some("[w9:p2]"))];
            let (ws, tabs, panes) = applied(&ws, &tabs, &panes, &plan(&ws, &tabs, &panes, true));
            assert_eq!(ws[0].label, name);
            assert_eq!(tabs[0].label, name);
            assert_eq!(panes[0].label, None, "own panes stay plain");
            assert!(exempt_tabs(&tabs, &panes).contains("w9:t2"));
            assert!(plan(&ws, &tabs, &panes, true).is_empty());
        }
    }

    #[test]
    fn own_panes_are_exempt_by_tokens_even_after_a_manual_tab_rename() {
        let tabs = [
            tab("w2:t1", 1, "renamed dock"),
            tab("w2:t2", 2, "renamed usage"),
        ];
        let mut panes = [
            pane("w2:p1", "w2:t1", Some("[w2:p1] dock")),
            pane("w2:p2", "w2:t2", Some("[w2:p2]")),
        ];
        panes[0]
            .tokens
            .insert(crate::dockcmd::ACTIVE_TOKEN.into(), "x".into());
        panes[1]
            .tokens
            .insert(crate::usagetab::TOKEN.into(), "x".into());
        let (_, tabs, panes) = applied(&[], &tabs, &panes, &plan(&[], &tabs, &panes, true));
        assert_eq!(panes[0].label.as_deref(), Some("dock"));
        assert_eq!(panes[1].label, None);
        assert!(plan(&[], &tabs, &panes, true).is_empty());
    }

    #[test]
    fn pane_switch_only_controls_panes_and_invalid_ids_stay_untouched() {
        let ws = [workspace("remote/w2", "name")];
        let tabs = [tab("remote/w2:t1", 1, "[w2:t1] x")];
        let panes = [pane("remote/w2:p1", "remote/w2:t1", Some("[w2:p1] x"))];
        assert!(plan(&ws, &tabs, &panes, true).is_empty());
        let panes = [pane("w2:p1", "w2:t1", Some("agent"))];
        assert!(plan(&[], &[], &panes, false).is_empty());
        assert_eq!(
            plan(&[], &[], &panes, true),
            [Rename::Pane {
                pane_id: "w2:p1".into(),
                label: Some("[w2:p1] agent".into())
            }]
        );
    }

    #[test]
    fn tab_list_order_oracle_for_every_permutation_and_missing_numbers() {
        // The server lists left to right; the literal first entry is the independent oracle.
        for order in [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ] {
            let all = [
                tab("wF:t9", 9, "nine"),
                tab("wF:t8", 8, "eight"),
                tab("wF:t7", 7, "seven"),
            ];
            let tabs: Vec<_> = order.iter().map(|i| all[*i].clone()).collect();
            let (_, tabs, _) = applied(&[], &tabs, &[], &plan(&[], &tabs, &[], false));
            for t in &tabs {
                assert_eq!(
                    t.display_label.starts_with("[wF]"),
                    t.tab_id == all[order[0]].tab_id
                );
            }
            assert!(plan(&[], &tabs, &[], false).is_empty());
        }
        let tabs = [tab("wF:t8", 0, "a"), tab("wF:t7", 0, "b")];
        assert_eq!(
            plan(&[], &tabs, &[], false),
            [Rename::Tab {
                tab_id: "wF:t8".into(),
                label: "[wF]a".into()
            }]
        );
    }

    #[test]
    fn nothing_is_asked_before_the_next_interval_even_with_pane_ids_off() {
        let h = Herdr::at(std::path::Path::new("/nonexistent/herdr.sock"));
        let mut r = Reconciler::default();
        let t0 = Instant::now();
        assert_eq!(r.tick(&h, "b", &[], false, None, t0).len(), 1);
        assert!(r
            .tick(&h, "b", &[], true, None, t0 + INTERVAL / 2)
            .is_empty());
        assert!(
            r.tick(&h, "b", &[], true, None, t0 + INTERVAL).is_empty(),
            "failure logged once"
        );
    }
    #[cfg(unix)]
    #[test]
    fn socket_reconcile_reads_only_twice_and_idle_pass_writes_nothing() {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::net::UnixListener;
        let dir = std::env::temp_dir().join(format!("idl{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let socket = dir.join("h.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let server = std::thread::spawn(move || {
            let mut calls = Vec::new();
            let (mut ws_label, mut tab_label) = ("project".to_string(), "work".to_string());
            // First pass: two reads + two writes. Second pass: two reads only.
            for conn in listener.incoming() {
                let mut conn = conn.unwrap();
                conn.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut line = String::new();
                BufReader::new(conn.try_clone().unwrap())
                    .read_line(&mut line)
                    .unwrap();
                let req: serde_json::Value = serde_json::from_str(&line).unwrap();
                let method = req["method"].as_str().unwrap();
                if method == "test.stop" {
                    break;
                }
                let body = match method {
                    "tab.list" => json!({"tabs": [{"tab_id":"wF:t9", "workspace_id":"wF",
                        "number":1, "label": tab_label}]}),
                    "workspace.list" => {
                        json!({"workspaces":[{"workspace_id":"wF", "label":ws_label}]})
                    }
                    "workspace.rename" => {
                        assert_eq!(req["params"]["workspace_id"], "wF");
                        ws_label = req["params"]["label"].as_str().unwrap().to_string();
                        json!({})
                    }
                    "tab.rename" => {
                        assert_eq!(req["params"]["tab_id"], "wF:t9");
                        tab_label = req["params"]["label"].as_str().unwrap().to_string();
                        json!({})
                    }
                    _ => panic!("unexpected call {method}"),
                };
                calls.push(method.to_string());
                writeln!(conn, "{}", json!({"id":req["id"],"result":body})).unwrap();
            }
            assert_eq!(ws_label, "[wF]project");
            assert_eq!(tab_label, "[wF]work");
            calls
        });
        let h = Herdr::at(&socket);
        let mut r = Reconciler::default();
        let t0 = Instant::now();
        assert!(r.tick(&h, "b", &[], false, None, t0).is_empty());
        assert!(r
            .tick(&h, "b", &[], false, None, t0 + INTERVAL / 2)
            .is_empty());
        assert!(r.tick(&h, "b", &[], false, None, t0 + INTERVAL).is_empty());
        let mut stop = std::os::unix::net::UnixStream::connect(&socket).unwrap();
        writeln!(stop, "{}", json!({"method": "test.stop"})).unwrap();
        assert_eq!(
            server.join().unwrap(),
            [
                "tab.list",
                "workspace.list",
                "workspace.rename",
                "tab.rename",
                "tab.list",
                "workspace.list"
            ]
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn failed_workspace_rename_keeps_previous_template_for_retry() {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::net::UnixListener;

        let dir = std::env::temp_dir().join(format!("idl-retry-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let socket = dir.join("h.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let server = std::thread::spawn(move || {
            let mut label = "project".to_string();
            let mut failed_once = false;
            let mut calls = Vec::new();
            for conn in listener.incoming() {
                let mut conn = conn.unwrap();
                conn.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut line = String::new();
                BufReader::new(conn.try_clone().unwrap())
                    .read_line(&mut line)
                    .unwrap();
                let req: serde_json::Value = serde_json::from_str(&line).unwrap();
                let method = req["method"].as_str().unwrap();
                if method == "test.stop" {
                    break;
                }
                let body = match method {
                    "tab.list" => json!({"tabs": []}),
                    "workspace.list" => json!({"workspaces":[{"workspace_id":"wF", "label":label}]}),
                    "workspace.rename" if !failed_once && req["params"]["label"] == "project@wF" => {
                        failed_once = true;
                        calls.push(method.to_string());
                        writeln!(conn, "{}", json!({"id":req["id"],"error":{
                            "code":"temporary_failure", "message":"try again"}})).unwrap();
                        continue;
                    }
                    "workspace.rename" => {
                        label = req["params"]["label"].as_str().unwrap().to_string();
                        json!({})
                    }
                    _ => panic!("unexpected call {method}"),
                };
                calls.push(method.to_string());
                writeln!(conn, "{}", json!({"id":req["id"],"result":body})).unwrap();
            }
            (label, calls)
        });

        let h = Herdr::at(&socket);
        let mut r = Reconciler::default();
        let t0 = Instant::now();
        let old = "<workspace_id>|<workspace_name>";
        let new = "<workspace_name>@<workspace_id>";
        let first = r.tick(&h, "retry", &[], false, Some(old), t0);
        assert!(first.is_empty(), "{first:?}");
        assert!(r.tick(&h, "retry", &[], false, Some(new), t0 + INTERVAL).len() > 0);
        assert!(r
            .tick(&h, "retry", &[], false, Some(new), t0 + INTERVAL * 2)
            .is_empty());

        let mut stop = std::os::unix::net::UnixStream::connect(&socket).unwrap();
        writeln!(stop, "{}", json!({"method": "test.stop"})).unwrap();
        let (label, calls) = server.join().unwrap();
        assert_eq!(label, "project@wF");
        assert_eq!(calls.iter().filter(|call| *call == "workspace.rename").count(), 3);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn previous_workspace_label_is_remembered_per_backend() {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::net::UnixListener;
        use std::sync::{Arc, Mutex};

        let dir = std::env::temp_dir().join(format!("idl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        // One fake Herdr per backend: workspace.list reports the label the
        // last rename wrote, workspace.rename stores it, tab.list is empty.
        let serve = |name: &str, ws_id: &str| {
            let socket = dir.join(name);
            let listener = UnixListener::bind(&socket).unwrap();
            let held = Arc::new(Mutex::new("project".to_string()));
            let shared = held.clone();
            let ws = ws_id.to_string();
            let handle = std::thread::spawn(move || {
                for conn in listener.incoming() {
                    let mut conn = conn.unwrap();
                    conn.set_read_timeout(Some(Duration::from_secs(3)))
                        .unwrap();
                    let mut line = String::new();
                    BufReader::new(conn.try_clone().unwrap())
                        .read_line(&mut line)
                        .unwrap();
                    let req: serde_json::Value = serde_json::from_str(&line).unwrap();
                    let method = req["method"].as_str().unwrap();
                    if method == "test.stop" {
                        break;
                    }
                    let body = match method {
                        "tab.list" => json!({"tabs": []}),
                        "workspace.list" => json!({"workspaces":[{"workspace_id": ws,
                            "label": *shared.lock().unwrap()}]}),
                        "workspace.rename" => {
                            *shared.lock().unwrap() =
                                req["params"]["label"].as_str().unwrap().to_string();
                            json!({})
                        }
                        _ => panic!("unexpected call {method}"),
                    };
                    writeln!(conn, "{}", json!({"id":req["id"],"result":body})).unwrap();
                }
                shared.lock().unwrap().clone()
            });
            (Herdr::at(&socket), handle, held)
        };
        let (ha, ja, la) = serve("a.sock", "wA");
        let (hb, jb, lb) = serve("b.sock", "wB");

        let mut r = Reconciler::default();
        let t0 = Instant::now();
        let old = "<workspace_id>|<workspace_name>";
        let new = "<workspace_name>@<workspace_id>";
        // Both backends reconcile while the old template is configured.
        assert!(r.tick(&ha, "a", &[], false, Some(old), t0).is_empty());
        assert!(r.tick(&hb, "b", &[], false, Some(old), t0).is_empty());
        assert_eq!(*la.lock().unwrap(), "wA|project");
        assert_eq!(*lb.lock().unwrap(), "wB|project");
        // The template changes live. Backend a ticks first; backend b still
        // shows labels the old template generated and must recognise them by
        // its own previous template, not the one backend a just recorded.
        assert!(r
            .tick(&ha, "a", &[], false, Some(new), t0 + INTERVAL)
            .is_empty());
        assert!(r
            .tick(&hb, "b", &[], false, Some(new), t0 + INTERVAL)
            .is_empty());
        assert_eq!(*la.lock().unwrap(), "project@wA");
        assert_eq!(*lb.lock().unwrap(), "project@wB");

        // Keep the stop sockets open until the servers are done: a peer that
        // already closed makes the accepted socket's set_read_timeout fail.
        let mut stops = Vec::new();
        for socket in [dir.join("a.sock"), dir.join("b.sock")] {
            let mut stop = std::os::unix::net::UnixStream::connect(&socket).unwrap();
            writeln!(stop, "{}", json!({"method": "test.stop"})).unwrap();
            stops.push(stop);
        }
        assert_eq!(ja.join().unwrap(), "project@wA");
        assert_eq!(jb.join().unwrap(), "project@wB");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
