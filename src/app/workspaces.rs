use chrono::Utc;

use crate::ipc::WorkspaceInfo;
use crate::util::{DEFAULT_WORKSPACE_COLOR, DEFAULT_WORKSPACE_ID};

use super::BrowserApp;

impl BrowserApp {
    pub(super) fn workspace_profile_name(&self, ws_id: &str) -> Option<String> {
        self.workspaces
            .iter()
            .find(|w| w.id == ws_id && w.isolated)
            .map(|w| {
                let clean: String = w
                    .id
                    .chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect();
                format!("ws_{}", clean)
            })
    }

    pub(super) fn effective_profile_name(
        &self,
        private: bool,
        pinned: bool,
        ws_id: &str,
    ) -> Option<String> {
        if private || pinned {
            None
        } else {
            self.workspace_profile_name(ws_id)
        }
    }

    pub(super) fn active_workspace_color(&self) -> &str {
        self.workspaces
            .iter()
            .find(|w| w.id == self.active_workspace_id)
            .map(|w| w.color.as_str())
            .unwrap_or(DEFAULT_WORKSPACE_COLOR)
    }

    pub(super) fn switch_workspace(&mut self, id: &str) {
        if !self.workspaces.iter().any(|w| w.id == id) {
            return;
        }
        if self.active_tab_id != 0 {
            self.workspace_last_tab
                .insert(self.active_workspace_id.clone(), self.active_tab_id);
        }
        self.active_workspace_id = id.to_string();
        self.settings.active_workspace_id = self.active_workspace_id.clone();
        let _ = self.storage.save_settings(&self.settings);
        self.session_dirty = true;

        let preferred = self
            .workspace_last_tab
            .get(id)
            .copied()
            .filter(|&tid| {
                self.tabs
                    .iter()
                    .any(|t| t.id == tid && (t.workspace_id == id || t.is_pinned))
            });
        let target = preferred.or_else(|| {
            self.tabs
                .iter()
                .find(|t| !t.is_pinned && t.workspace_id == id)
                .map(|t| t.id)
        });

        if let Some(tid) = target {
            self.switch_tab(tid);
        } else {
            let home = self.settings.home_url.clone();
            self.create_tab_in_workspace(&home, self.start_private, true, false, id);
        }
    }

    pub(super) fn cycle_workspace(&mut self, delta: isize) {
        if self.workspaces.len() <= 1 {
            return;
        }
        let Some(idx) = self
            .workspaces
            .iter()
            .position(|w| w.id == self.active_workspace_id)
        else {
            return;
        };
        let len = self.workspaces.len() as isize;
        let next = ((idx as isize + delta).rem_euclid(len)) as usize;
        let next_id = self.workspaces[next].id.clone();
        self.switch_workspace(&next_id);
    }

    pub(super) fn create_workspace(&mut self, name: &str, icon: &str, color: &str, isolated: bool) {
        let clean_name = name.trim();
        if clean_name.is_empty() {
            return;
        }
        let id = format!("ws_{}", Utc::now().timestamp_millis());
        let ws = WorkspaceInfo {
            id: id.clone(),
            name: clean_name.to_string(),
            icon: if icon.trim().is_empty() {
                "layers".to_string()
            } else {
                icon.trim().to_string()
            },
            color: if color.trim().is_empty() {
                DEFAULT_WORKSPACE_COLOR.to_string()
            } else {
                color.trim().to_string()
            },
            isolated,
        };
        let pos = self.workspaces.len() as i64;
        let _ = self.storage.upsert_workspace(&ws, pos);
        self.workspaces.push(ws);
        self.switch_workspace(&id);
    }

    pub(super) fn delete_workspace(&mut self, id: &str) {
        if self.workspaces.len() <= 1 {
            self.send_toast(
                self.tr(
                    "Cần giữ ít nhất 1 không gian làm việc",
                    "At least 1 workspace must be kept",
                ),
                "info",
            );
            return;
        }
        let Some(pos) = self.workspaces.iter().position(|w| w.id == id) else {
            return;
        };
        let prev_profile = self.workspace_profile_name(id);
        self.workspaces.remove(pos);
        let fallback_id = self
            .workspaces
            .iter()
            .find(|w| w.id == DEFAULT_WORKSPACE_ID)
            .or_else(|| self.workspaces.first())
            .map(|w| w.id.clone())
            .unwrap_or_else(|| DEFAULT_WORKSPACE_ID.to_string());
        let next_profile = self.workspace_profile_name(&fallback_id);

        let mut profile_reset_ids = Vec::new();
        for t in &mut self.tabs {
            if t.workspace_id == id {
                t.workspace_id = fallback_id.clone();
                if !t.is_private && !t.is_pinned && prev_profile != next_profile {
                    profile_reset_ids.push(t.id);
                }
            }
        }
        for tid in profile_reset_ids {
            self.reset_tab_for_profile_change(tid);
        }
        let _ = self.storage.delete_workspace(id);
        self.session_dirty = true;
        if self.active_workspace_id == id {
            self.switch_workspace(&fallback_id);
        } else {
            self.mark_shell_dirty();
        }
    }

    pub(super) fn move_tab_to_workspace(&mut self, tab_id: u64, workspace_id: &str) {
        if !self.workspaces.iter().any(|w| w.id == workspace_id) {
            return;
        }
        if self
            .split_pair
            .is_some_and(|(l, r)| l == tab_id || r == tab_id)
        {
            self.split_pair = None;
        }
        let mut changed = false;
        let mut prev_ws = String::new();
        let mut is_priv = false;
        let mut was_pinned = false;
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            if t.workspace_id != workspace_id {
                prev_ws = t.workspace_id.clone();
                is_priv = t.is_private;
                was_pinned = t.is_pinned;
                t.workspace_id = workspace_id.to_string();
                t.is_pinned = false;
                changed = true;
            }
        }
        if !changed {
            return;
        }
        self.tabs.sort_by_key(|t| !t.is_pinned);
        let prev_profile = self.effective_profile_name(is_priv, was_pinned, &prev_ws);
        let next_profile = self.effective_profile_name(is_priv, false, workspace_id);
        if prev_profile != next_profile {
            self.reset_tab_for_profile_change(tab_id);
        }
        self.session_dirty = true;
        if self.active_tab_id == tab_id && workspace_id != self.active_workspace_id {
            if let Some(stay_id) = self
                .tabs
                .iter()
                .find(|t| t.id != tab_id && (t.is_pinned || t.workspace_id == self.active_workspace_id))
                .map(|t| t.id)
            {
                self.switch_tab(stay_id);
            } else {
                self.switch_workspace(workspace_id);
            }
        } else {
            self.update_layout();
            self.mark_shell_dirty();
        }
    }

    pub(super) fn is_tab_in_active_split(&self, tab_id: u64) -> bool {
        self.active_split_pair()
            .is_some_and(|(l, r)| tab_id == l || tab_id == r)
    }

    pub(super) fn toggle_split_view(&mut self) {
        if self.active_split_pair().is_some() {
            self.close_split_view();
            return;
        }
        let left_id = self.active_tab_id;
        let sibling_id = self
            .tabs
            .iter()
            .find(|t| {
                t.id != left_id && !t.is_pinned && t.workspace_id == self.active_workspace_id
            })
            .map(|t| t.id);

        let right_id = match sibling_id {
            Some(id) => id,
            None => {
                let home = self.settings.home_url.clone();
                let new_id = self.create_tab(&home, self.start_private, false, false);
                if new_id == 0 {
                    return;
                }
                new_id
            }
        };
        self.split_pair = Some((left_id, right_id));
        self.switch_tab(left_id);
    }

    pub(super) fn split_with_tab(&mut self, tab_id: u64) {
        if tab_id == self.active_tab_id {
            self.toggle_split_view();
            return;
        }
        if !self.tabs.iter().any(|t| t.id == tab_id) {
            return;
        }
        let active_ws = self.active_workspace_id.clone();
        let move_info = self
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .filter(|t| !t.is_pinned && t.workspace_id != active_ws)
            .map(|t| (t.is_private, t.workspace_id.clone()));
        let mut profile_changed = false;
        if let Some((is_private, old_ws)) = move_info {
            let prev_p = self.effective_profile_name(is_private, false, &old_ws);
            let next_p = self.effective_profile_name(is_private, false, &active_ws);
            if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                t.workspace_id = active_ws;
            }
            profile_changed = prev_p != next_p;
        }
        if profile_changed {
            self.reset_tab_for_profile_change(tab_id);
        }
        self.split_pair = Some((self.active_tab_id, tab_id));
        self.switch_tab(self.active_tab_id);
    }

    pub(super) fn swap_split_panes(&mut self) {
        if let Some((l, r)) = self.active_split_pair() {
            self.split_pair = Some((r, l));
            self.update_layout();
            self.mark_shell_dirty();
        }
    }

    pub(super) fn close_split_view(&mut self) {
        if self.split_pair.is_some() {
            self.split_pair = None;
            self.switch_tab(self.active_tab_id);
        }
    }
}
