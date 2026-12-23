mod sample_diff;

use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::code_fonts::register_code_fonts;
use crate::diff_view::{DiffLayout, DiffViewController};
use crate::model_index::{count, index};
use crate::{DiffViewSide, GalleryWindow, Theme, ThemeMode, ThemePalette};
use gitrooter_git::Diff;
use slint::{ComponentHandle, Model};

const MULTI_FILE: i32 = 0;
const SINGLE_FILE: i32 = 1;
const LARGE: i32 = 2;
const EMPTY: i32 = 3;
const LARGE_FILES: usize = 100;
const LARGE_LINES_PER_FILE: usize = 200;

pub fn run() -> anyhow::Result<()> {
    let windows = [open(ThemeMode::Dark)?, open(ThemeMode::Light)?];
    slint::run_event_loop()?;
    drop(windows);
    Ok(())
}

fn open(mode: ThemeMode) -> anyhow::Result<GalleryWindow> {
    let window = GalleryWindow::new()?;
    register_code_fonts(window.window());
    window
        .global::<Theme>()
        .invoke_choose(mode, ThemePalette::Standard);
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|arg| arg == "--diff") {
        window.set_page(1);
    }
    window.set_diff_side_by_side(args.iter().any(|arg| arg == "--split"));
    window.set_diff_wrap(args.iter().any(|arg| arg == "--wrap"));
    let controller = bind_diff(&window);
    window.show()?;
    apply_demo_args(&window, &controller, &args);
    Ok(window)
}

fn bind_diff(window: &GalleryWindow) -> Rc<DiffViewController> {
    let controller = DiffViewController::new();
    if window.get_diff_side_by_side() {
        controller.set_layout(DiffLayout::SideBySide);
    }
    window.set_diff_rows(controller.rows());
    window.set_diff_files(controller.files());
    load_sample(window, &controller, MULTI_FILE);

    let weak = window.as_weak();
    let shared = Rc::clone(&controller);
    window.on_diff_sample_selected(move |sample| {
        if let Some(window) = weak.upgrade() {
            load_sample(&window, &shared, sample);
        }
    });

    let shared = Rc::clone(&controller);
    window.on_diff_layout_toggled(move |side_by_side| {
        shared.set_layout(if side_by_side {
            DiffLayout::SideBySide
        } else {
            DiffLayout::Unified
        });
    });

    let shared = Rc::clone(&controller);
    window.on_diff_file_toggled(move |file| {
        shared.toggle_file(index(file));
    });

    let shared = Rc::clone(&controller);
    window.on_diff_all_files_toggled(move |collapsed| {
        shared.set_all_collapsed(collapsed);
    });

    let weak = window.as_weak();
    let shared = Rc::clone(&controller);
    window.on_diff_gutter_pressed(move |row, side, extend| {
        shared.press(index(row), side, extend);
        if let Some(window) = weak.upgrade() {
            window.set_diff_selected_lines(count(shared.selected_line_count()));
        }
    });

    let weak = window.as_weak();
    let shared = Rc::clone(&controller);
    window.on_diff_gutter_dragged(move |row, side| {
        shared.drag(index(row), side);
        if let Some(window) = weak.upgrade() {
            window.set_diff_selected_lines(count(shared.selected_line_count()));
        }
    });

    let weak = window.as_weak();
    let shared = Rc::clone(&controller);
    window.on_diff_selection_cleared(move || {
        shared.clear_selection();
        if let Some(window) = weak.upgrade() {
            window.set_diff_selected_lines(0);
        }
    });

    let shared = Rc::clone(&controller);
    window.on_diff_copy_selection(move || shared.selected_text().into());

    let shared = Rc::clone(&controller);
    window.on_diff_rows_shown(move |first, visible| {
        let first = index(first);
        shared.show_rows(first..first + index(visible));
    });
    controller
}

fn apply_demo_args(window: &GalleryWindow, controller: &DiffViewController, args: &[String]) {
    let value = |name: &str| {
        args.iter()
            .find_map(|arg| arg.strip_prefix(name)?.strip_prefix('='))
            .and_then(|value| value.parse::<i32>().ok())
    };
    if let Some(sample) = value("--sample") {
        window.set_diff_sample(sample);
        load_sample(window, controller, sample);
    }
    if let Some(file) = value("--collapse") {
        controller.toggle_file(index(file));
    }
    if let (Some(anchor), Some(end)) = (value("--select-from"), value("--select-to")) {
        let side = if window.get_diff_side_by_side() {
            DiffViewSide::Right
        } else {
            DiffViewSide::Both
        };
        controller.press(index(anchor), side, false);
        controller.press(index(end), side, true);
        window.set_diff_selected_lines(count(controller.selected_line_count()));
    }
    let weak = window.as_weak();
    let scroll_x = value("--scroll-x");
    let scroll_y = value("--scroll-y");
    slint::Timer::single_shot(Duration::from_millis(500), move || {
        if let Some(window) = weak.upgrade() {
            if let Some(x) = scroll_x {
                window.set_diff_scroll_x(-(x as f32));
            }
            if let Some(y) = scroll_y {
                window.set_diff_scroll_y(-(y as f32));
            }
        }
    });
}

fn load_sample(window: &GalleryWindow, controller: &DiffViewController, sample: i32) {
    window.set_diff_loading(false);
    window.set_diff_selected_lines(0);
    let diff = match sample {
        MULTI_FILE => sample_diff::multi_file(),
        SINGLE_FILE => sample_diff::single_file(),
        LARGE => sample_diff::large(LARGE_FILES, LARGE_LINES_PER_FILE),
        EMPTY => Diff::default(),
        _ => {
            controller.clear();
            window.set_diff_loading(true);
            window.set_diff_status("Loading…".into());
            return;
        }
    };
    let started = Instant::now();
    controller.set_diff(diff);
    let elapsed = started.elapsed();
    let summary = controller.summary();
    window.set_diff_additions(count(summary.additions));
    window.set_diff_deletions(count(summary.deletions));
    window.set_diff_max_columns(count(summary.max_columns));
    window.set_diff_gutter_digits(count(summary.gutter_digits));
    window.set_diff_status(
        format!(
            "{} rows ready in {:.1} ms",
            controller.rows().row_count(),
            elapsed.as_secs_f64() * 1000.0
        )
        .into(),
    );
}
