use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gitrooter_git::{BRANCH_PREFIX, ConflictFile, Operation, REMOTE_PREFIX};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::diff_view::highlight_lines;
use crate::model_index::{count, index};
use crate::windows::repository::changes::conflict_draft::{Draft, Resolution};
use crate::windows::repository::changes::conflict_rows::{
    Colours, Look, Page, conflict_page, lines,
};
use crate::windows::repository::model_sync::sync_model;
use crate::windows::repository::title::head_label;
use crate::windows::repository::{ReloadKind, RepositoryController};
use crate::{ConflictRow, ConflictRowKind, ConflictViewState};

const SHOW_ORIGINAL: &str = "conflict-original";
const MAX_COLOURED_LINES: usize = 20_000;
const HEAD: &str = "HEAD";
const REBASE_NOTE: &str =
    "During a rebase “ours” is the branch you are moving onto, and “theirs” is your own commit.";

pub struct ConflictEditor {
    drafts: RefCell<HashMap<String, Draft>>,
    shown: RefCell<Option<String>>,
    colours: RefCell<Colours>,
    rows: Rc<VecModel<ConflictRow>>,
    look: Cell<Look>,
}

impl Default for ConflictEditor {
    fn default() -> ConflictEditor {
        ConflictEditor {
            drafts: RefCell::new(HashMap::new()),
            shown: RefCell::new(None),
            colours: RefCell::new(Colours::default()),
            rows: Rc::new(VecModel::default()),
            look: Cell::new(Look {
                stacked: false,
                original: false,
            }),
        }
    }
}

impl ConflictEditor {
    pub fn setup(&self, controller: &Rc<RepositoryController>) {
        let ui = state(controller);
        let original = controller
            .workspace
            .window_state()
            .view_choice(SHOW_ORIGINAL)
            .unwrap_or_default();
        self.look.set(Look {
            original,
            ..self.look.get()
        });
        ui.set_show_original(original);
        ui.set_rows(ModelRc::from(Rc::clone(&self.rows)));
        self.bind(controller);
    }

    pub fn show(&self, controller: &Rc<RepositoryController>, file: ConflictFile) {
        let path = file.path.clone();
        let same_file = self.shown.borrow().as_ref() == Some(&path);
        let same_contents = {
            let mut drafts = self.drafts.borrow_mut();
            let known = drafts
                .get(&path)
                .filter(|draft| *draft.file == file)
                .is_some();
            if !known {
                let file = Arc::new(file);
                let draft = match drafts.get(&path) {
                    Some(draft) => draft.carried_over(file),
                    None => {
                        let saved = controller.workspace.window_state().conflicts.remove(&path);
                        Draft::new(file).restored(&saved.unwrap_or_default())
                    }
                };
                drafts.insert(path.clone(), draft);
            }
            known
        };
        *self.shown.borrow_mut() = Some(path);
        self.show_names(controller);
        state(controller).set_shown(true);
        if same_file && same_contents {
            return;
        }
        *self.colours.borrow_mut() = Colours::default();
        if !same_file {
            self.rows.set_vec(Vec::new());
        }
        self.render(controller);
        if !same_file {
            self.reveal_current(controller);
        }
        self.load_colours(controller);
    }

    pub fn hide(&self, controller: &Rc<RepositoryController>) {
        *self.shown.borrow_mut() = None;
        state(controller).set_shown(false);
    }

    pub fn keep_only(
        &self,
        controller: &Rc<RepositoryController>,
        is_conflicted: impl Fn(&str) -> bool,
    ) {
        self.drafts
            .borrow_mut()
            .retain(|path, _| is_conflicted(path));
        let saved = controller.workspace.window_state().conflicts;
        if !saved.keys().all(|path| is_conflicted(path)) {
            controller.workspace.update_window_state(|state| {
                state.conflicts.retain(|path, _| is_conflicted(path));
            });
        }
    }

    pub fn save(&self, controller: &Rc<RepositoryController>, path: &str) -> bool {
        let ready = {
            let drafts = self.drafts.borrow();
            drafts
                .get(path)
                .and_then(|draft| Some((Arc::clone(&draft.file), draft.replacements()?)))
        };
        let Some((file, replacements)) = ready else {
            return false;
        };
        state(controller).set_saving(true);
        controller.run_git_action_then(
            "Resolve conflicts",
            move |git| git.repository().resolve_conflicts(&file, &replacements),
            |controller, result| {
                state(controller).set_saving(false);
                if result.is_err() {
                    controller.reload(ReloadKind::Status);
                }
            },
        );
        true
    }

    fn change(&self, controller: &Rc<RepositoryController>, change: impl FnOnce(&mut Draft)) {
        if let Some(path) = self.shown.borrow().as_ref()
            && let Some(draft) = self.drafts.borrow_mut().get_mut(path)
        {
            change(draft);
            save_draft(controller, path, draft);
        }
        self.render(controller);
    }

    fn render(&self, controller: &Rc<RepositoryController>) {
        let shown = self.shown.borrow();
        let drafts = self.drafts.borrow();
        let Some(draft) = shown.as_ref().and_then(|path| drafts.get(path)) else {
            return;
        };
        let Page { rows, columns } = conflict_page(draft, &self.colours.borrow(), self.look.get());
        let (total, left) = (draft.resolutions.len(), draft.left());
        sync_model(&self.rows, rows);
        let ui = state(controller);
        ui.set_columns(count(columns));
        ui.set_total(count(total));
        ui.set_left(count(left));
    }

    fn show_names(&self, controller: &Rc<RepositoryController>) {
        let shown = self.shown.borrow();
        let drafts = self.drafts.borrow();
        let Some(draft) = shown.as_ref().and_then(|path| drafts.get(path)) else {
            return;
        };
        let snapshot = controller.workspace.snapshot();
        let info = snapshot.info.as_ref();
        let rebasing = info.is_some_and(|info| info.operation == Operation::Rebase);
        let current = info
            .filter(|_| !rebasing)
            .map(|info| head_label(&info.head))
            .unwrap_or_default();
        let ui = state(controller);
        ui.set_ours_name(side_name(&draft.file.ours_name, &current).into());
        ui.set_theirs_name(side_name(&draft.file.theirs_name, &current).into());
        ui.set_note(if rebasing { REBASE_NOTE } else { "" }.into());
    }

    fn load_colours(&self, controller: &Rc<RepositoryController>) {
        let sides = {
            let shown = self.shown.borrow();
            let drafts = self.drafts.borrow();
            shown
                .as_ref()
                .and_then(|path| drafts.get(path))
                .map(|draft| (Arc::clone(&draft.file), draft.side(false), draft.side(true)))
        };
        let Some((file, ours, theirs)) = sides else {
            return;
        };
        let weak = Rc::downgrade(controller);
        controller.workspace.spawn(
            move || {
                let colour = |side: &[u8]| {
                    let lines = lines(side);
                    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
                    if lines.len() > MAX_COLOURED_LINES {
                        Vec::new()
                    } else {
                        highlight_lines(&file.path, &lines)
                    }
                };
                let colours = Colours {
                    ours: colour(&ours),
                    theirs: colour(&theirs),
                };
                (file, colours)
            },
            move |(file, colours)| {
                if let Some(controller) = weak.upgrade() {
                    controller
                        .changes
                        .conflicts
                        .colours_arrived(&controller, &file, colours);
                }
            },
        );
    }

    fn colours_arrived(
        &self,
        controller: &Rc<RepositoryController>,
        file: &Arc<ConflictFile>,
        colours: Colours,
    ) {
        let current = self.shown.borrow().as_ref().is_some_and(|path| {
            self.drafts
                .borrow()
                .get(path)
                .is_some_and(|draft| Arc::ptr_eq(&draft.file, file))
        });
        if current {
            *self.colours.borrow_mut() = colours;
            self.render(controller);
        }
    }

    fn step(&self, controller: &Rc<RepositoryController>, forward: bool) {
        self.change(controller, |draft| {
            let last = draft.resolutions.len().saturating_sub(1);
            draft.current = if forward {
                (draft.current + 1).min(last)
            } else {
                draft.current.saturating_sub(1)
            };
        });
        self.reveal_current(controller);
    }

    fn after_choice(&self, controller: &Rc<RepositoryController>) {
        let mut next = None;
        self.change(controller, |draft| {
            let total = draft.resolutions.len();
            next = (1..total)
                .map(|step| (draft.current + step) % total)
                .find(|index| draft.is_open(*index));
            if let Some(next) = next {
                draft.current = next;
            }
        });
        if next.is_some() {
            self.reveal_current(controller);
        }
    }

    fn reveal_current(&self, controller: &Rc<RepositoryController>) {
        let shown = self.shown.borrow();
        let drafts = self.drafts.borrow();
        let Some(draft) = shown.as_ref().and_then(|path| drafts.get(path)) else {
            return;
        };
        let page = conflict_page(draft, &Colours::default(), self.look.get());
        let position = |kind: ConflictRowKind| {
            page.rows
                .iter()
                .position(|row| row.kind == kind && index(row.conflict) == draft.current)
        };
        let (Some(first), Some(last)) = (
            position(ConflictRowKind::Header),
            position(ConflictRowKind::End),
        ) else {
            return;
        };
        let ui = state(controller);
        ui.set_reveal_first(count(first));
        ui.set_reveal_last(count(last));
        ui.set_reveal_serial(ui.get_reveal_serial().wrapping_add(1));
    }

    fn act(&self, controller: &Rc<RepositoryController>, conflict: usize, action: &str) {
        let resolution = match action {
            "ours" => Resolution::Ours,
            "theirs" => Resolution::Theirs,
            "both" => Resolution::Both,
            "edit" => {
                self.change(controller, |draft| draft.edit(conflict));
                return;
            }
            "reopen" => {
                self.change(controller, |draft| draft.choose(conflict, None));
                return;
            }
            "cancel" => {
                self.change(controller, |draft| {
                    draft.editing.remove(&conflict);
                });
                return;
            }
            "done" => {
                self.change(controller, |draft| {
                    draft.current = conflict;
                    draft.finish_edit(conflict);
                });
                self.after_choice(controller);
                return;
            }
            _ => return,
        };
        self.change(controller, |draft| draft.choose(conflict, Some(resolution)));
        self.after_choice(controller);
    }

    fn set_look(&self, controller: &Rc<RepositoryController>, look: Look) {
        if self.look.replace(look) != look {
            self.render(controller);
        }
    }

    fn bind(&self, controller: &Rc<RepositoryController>) {
        let ui = state(controller);
        let weak = Rc::downgrade(controller);
        let with = move |action: &dyn Fn(&ConflictEditor, &Rc<RepositoryController>)| {
            if let Some(controller) = weak.upgrade() {
                action(&controller.changes.conflicts, &controller);
            }
        };
        let on = with.clone();
        ui.on_action(move |conflict, id| {
            on(&|editor, controller| editor.act(controller, index(conflict), &id));
        });
        let on = with.clone();
        ui.on_edited(move |conflict, text| {
            on(&|editor, controller| {
                if let Some(path) = editor.shown.borrow().as_ref()
                    && let Some(draft) = editor.drafts.borrow_mut().get_mut(path)
                {
                    draft.editing.insert(index(conflict), text.to_string());
                    save_draft(controller, path, draft);
                }
            });
        });
        let on = with.clone();
        ui.on_unfolded(move |part| {
            on(&|editor, controller| {
                editor.change(controller, |draft| {
                    draft.unfolded.insert(index(part));
                });
            });
        });
        let on = with.clone();
        ui.on_rest_chosen(move |theirs| {
            let resolution = if theirs {
                Resolution::Theirs
            } else {
                Resolution::Ours
            };
            on(&|editor, controller| {
                editor.change(controller, |draft| draft.choose_rest(&resolution));
            });
        });
        let on = with.clone();
        ui.on_stepped(move |forward| on(&|editor, controller| editor.step(controller, forward)));
        let on = with.clone();
        ui.on_original_toggled(move |original| {
            on(&|editor, controller| {
                controller
                    .workspace
                    .save_view_choice(SHOW_ORIGINAL, original);
                let look = Look {
                    original,
                    ..editor.look.get()
                };
                editor.set_look(controller, look);
            });
        });
        let on = with.clone();
        ui.on_stacked_changed(move |stacked| {
            on(&|editor, controller| {
                let look = Look {
                    stacked,
                    ..editor.look.get()
                };
                editor.set_look(controller, look);
            });
        });
        ui.on_save(move || {
            with(&|editor, controller| {
                let path = editor.shown.borrow().clone();
                if let Some(path) = path {
                    editor.save(controller, &path);
                }
            });
        });
    }
}

fn state(controller: &RepositoryController) -> ConflictViewState<'_> {
    controller.workspace.window.global::<ConflictViewState>()
}

fn save_draft(controller: &RepositoryController, path: &str, draft: &Draft) {
    let saved = draft.saved();
    controller.workspace.update_window_state(|state| {
        if saved.is_empty() {
            state.conflicts.remove(path);
        } else {
            state.conflicts.insert(path.to_owned(), saved);
        }
    });
}

fn side_name(marker: &str, current: &str) -> String {
    if marker == HEAD {
        return current.to_owned();
    }
    [BRANCH_PREFIX, REMOTE_PREFIX]
        .into_iter()
        .find_map(|prefix| marker.strip_prefix(prefix))
        .unwrap_or(marker)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::side_name;

    #[test]
    fn sides_are_named_after_their_branches() {
        assert_eq!(side_name("HEAD", "main"), "main");
        assert_eq!(side_name("refs/heads/feat/x", "main"), "feat/x");
        assert_eq!(side_name("refs/remotes/origin/x", "main"), "origin/x");
        assert_eq!(side_name("1a2b3c4 (added log)", ""), "1a2b3c4 (added log)");
        assert_eq!(side_name("", "main"), "");
    }
}
