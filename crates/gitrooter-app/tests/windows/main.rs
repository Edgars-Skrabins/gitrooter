mod accounts;
mod branches;
mod changes;
mod conflicts;
mod diffs;
mod driver;
mod files;
mod fixture;
mod github;
mod history;
mod keyboard;
mod launcher;
mod layout;
mod operations;
mod preferences;
mod pull_requests;
mod references;
mod runner;
mod stashes;
mod sync;
mod tabs;
mod themes;

use runner::Scenario;

const SCENARIOS: &[Scenario] = &[
    (
        "conflicts_with_a_deleted_file_offer_both_ways",
        conflicts::deleted_on_one_side,
    ),
    (
        "conflicts_are_resolved_one_by_one",
        conflicts::resolve_a_merge,
    ),
    (
        "conflict_choices_stay_between_files",
        conflicts::choices_stay,
    ),
    (
        "pull_requests_show_their_stack",
        pull_requests::read_a_stack,
    ),
    (
        "pull_requests_can_be_narrowed_down",
        pull_requests::filter_and_scopes,
    ),
    (
        "pull_requests_fit_in_the_smallest_window",
        pull_requests::narrow_window,
    ),
    ("pull_requests_need_a_token", pull_requests::without_a_token),
    ("buttons_fit_in_the_smallest_window", layout::narrow_window),
    (
        "failed_refreshes_are_reported_until_they_work",
        layout::broken_repository,
    ),
    ("accounts_are_added_with_a_token", accounts::add_a_token),
    ("refused_tokens_keep_their_account", accounts::refused_token),
    (
        "accounts_can_be_made_default_and_removed",
        accounts::default_and_removal,
    ),
    ("github_clones_can_use_ssh", launcher::clone_protocol),
    ("newer_versions_are_offered", launcher::newer_version),
    ("themes_are_readable", themes::readable),
    ("themes_are_previewed_until_saved", themes::preview),
    ("appearance_is_chosen_and_reset", themes::appearance),
    ("settings_open_in_one_window_at_a_time", themes::one_dialog),
    ("settings_fit_in_the_smallest_window", themes::small_window),
    (
        "folders_without_a_repository_are_reported",
        launcher::plain_folder,
    ),
    (
        "blame_keeps_its_place_between_versions",
        files::blame_keeps_its_place,
    ),
    (
        "file_history_and_blame_lead_to_each_other",
        files::history_and_blame,
    ),
    (
        "blame_goes_back_before_a_commit",
        files::blame_before_a_commit,
    ),
    (
        "blame_follows_the_working_copy",
        files::blame_follows_the_working_copy,
    ),
    ("shortcuts_work_after_changing_tabs", keyboard::after_tabs),
    ("shortcuts_work_after_dialogs", keyboard::after_dialogs),
    (
        "confirmations_focus_the_safe_button",
        keyboard::confirmation_focus,
    ),
    ("the_filter_says_when_nothing_matches", keyboard::filter),
    (
        "branch_folders_work_with_the_keyboard",
        keyboard::branch_tree,
    ),
    ("branch_menus_open_with_the_keyboard", keyboard::branch_menu),
    (
        "branches_are_switched_from_the_toolbar",
        keyboard::switch_branch,
    ),
    (
        "folders_start_with_their_first_branch",
        keyboard::new_folder,
    ),
    ("the_shortcut_bar_can_be_clicked", keyboard::shortcuts),
    (
        "a_repository_has_settings_of_its_own",
        preferences::repository_settings,
    ),
    (
        "repository_settings_fit_in_the_smallest_window",
        preferences::small_window,
    ),
    ("repositories_open_as_tabs", tabs::adding_and_closing),
    ("hidden_tabs_leave_the_keyboard_alone", tabs::hidden_tabs),
    (
        "open_repositories_are_shown_in_their_tab",
        tabs::opening_twice,
    ),
    ("tabs_are_saved_as_a_group", tabs::saving_a_group),
    ("groups_open_as_tabs_in_their_order", tabs::opening_a_group),
    ("branches_show_what_they_add", diffs::branch_contents),
    ("arrow_keys_select_worktrees", keyboard::worktrees),
    (
        "the_commit_menu_opens_with_the_keyboard",
        keyboard::commit_menu,
    ),
    (
        "the_file_menu_opens_with_the_keyboard",
        keyboard::change_menu,
    ),
    (
        "the_base_branch_is_chosen_with_the_keyboard",
        keyboard::base_branch_picker,
    ),
    ("fields_are_named_once", keyboard::field_names),
    ("dialogs_keep_the_focus", keyboard::dialog_keeps_focus),
    (
        "buttons_stay_inside_the_default_window",
        layout::buttons_fit,
    ),
    ("diff_options_are_in_a_menu", layout::diff_options),
    (
        "repositories_that_run_programs_are_asked_about",
        launcher::untrusted_programs,
    ),
    (
        "a_folder_that_came_back_can_be_opened",
        launcher::restored_folder,
    ),
    ("eight_worktrees_fit_on_the_screen", layout::many_worktrees),
    (
        "conflicts_leave_room_for_the_commit_box",
        layout::conflicts_in_a_small_window,
    ),
    ("hunks_can_be_staged_from_the_diff", changes::stage_hunk),
    ("files_can_be_committed", changes::commit),
    (
        "a_missing_name_and_email_are_asked_for",
        changes::commit_without_identity,
    ),
    (
        "each_screen_keeps_its_own_diff",
        diffs::separate_between_screens,
    ),
    ("diff_choices_survive_a_restart", diffs::remembered_choices),
    (
        "changed_line_endings_are_named",
        diffs::changed_line_endings,
    ),
    ("diff_lines_can_be_selected", diffs::line_selection),
    ("diffs_keep_their_scroll_position", diffs::scroll_position),
    ("files_can_be_collapsed", diffs::collapsed_files),
    ("copied_paths_reach_the_clipboard", diffs::copied_path),
    ("history_pages_continue_while_scrolling", history::pages),
    ("history_searches_replace_each_other", history::search),
    ("commits_further_down_are_found", history::unloaded_commit),
    (
        "reverting_a_merge_names_the_first_parent",
        operations::revert_a_merge,
    ),
    (
        "empty_cherry_picks_can_be_skipped",
        operations::skip_an_empty_cherry_pick,
    ),
    (
        "stashes_are_saved_applied_and_dropped",
        stashes::save_apply_and_drop,
    ),
    ("stashes_that_conflict_are_kept", stashes::conflicting_pop),
    (
        "commits_are_fetched_pulled_and_pushed",
        sync::fetch_pull_and_push,
    ),
    ("pushes_behind_the_remote_are_refused", sync::rejected_push),
    ("missing_remotes_are_reported", sync::unreachable_remote),
    (
        "branches_are_created_and_switched",
        branches::create_and_switch,
    ),
    (
        "changes_in_the_way_are_stashed",
        branches::switch_with_changes,
    ),
    ("branches_are_merged", branches::merge),
    (
        "conflicting_merges_can_be_aborted",
        branches::abort_a_conflicting_merge,
    ),
    ("branches_are_rebased", branches::rebase),
    (
        "unmerged_branches_need_a_second_choice",
        branches::delete_an_unmerged_branch,
    ),
    (
        "damaged_branches_do_not_hide_others",
        branches::damaged_branch,
    ),
    (
        "tags_are_created_and_deleted",
        references::create_and_delete_a_tag,
    ),
    (
        "remotes_are_added_and_removed",
        references::add_and_remove_a_remote,
    ),
    ("the_last_commit_can_be_amended", changes::amend),
    (
        "unsaved_messages_survive_a_restart",
        changes::unsaved_message,
    ),
    (
        "conflict_choices_survive_a_restart",
        conflicts::choices_survive_a_restart,
    ),
    ("discarding_a_file_asks_first", changes::discard),
    (
        "thousands_of_new_files_are_listed",
        changes::many_untracked_files,
    ),
    (
        "folders_in_changes_work_with_the_keyboard",
        keyboard::folders_in_changes,
    ),
    (
        "long_conflicts_scroll_with_the_keyboard",
        keyboard::long_conflict,
    ),
    (
        "menus_open_for_rows_out_of_view",
        keyboard::menu_out_of_view,
    ),
    ("stashes_work_with_the_keyboard", keyboard::stash_list),
    (
        "text_typed_during_a_commit_is_kept",
        changes::typing_during_a_commit,
    ),
    (
        "nested_repositories_are_not_discarded",
        changes::discard_a_nested_repository,
    ),
    (
        "local_changes_that_conflict_after_a_merge_are_reported",
        branches::merge_with_conflicting_local_changes,
    ),
    (
        "broken_worktrees_do_not_hide_others",
        layout::broken_worktree,
    ),
    ("long_questions_keep_their_buttons", layout::long_question),
    ("rows_grow_with_the_text", layout::text_size),
    (
        "diff_lines_are_selected_with_the_keyboard",
        keyboard::diff_lines,
    ),
    (
        "unfinished_patches_are_shown",
        operations::unfinished_patches,
    ),
];

fn main() -> std::process::ExitCode {
    runner::run(SCENARIOS)
}
