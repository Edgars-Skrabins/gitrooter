use std::pin::Pin;
use std::rc::Rc;

use gitrooter_app::windows::WindowController;
use gitrooter_app::{Theme, ThemeColors, ThemeMode, ThemePalette, WorkspaceTab};
use gitrooter_store::{
    DiffStyle, MAX_CORNER_RADIUS, MAX_FONT_SIZE, PalettePreference, ThemePreference,
};
use slint::platform::{Key, WindowEvent};
use slint::{Color, ComponentHandle, LogicalSize, Model};

use crate::driver::{App, settle, until};
use crate::launcher::click;

type Finished = Pin<Box<dyn Future<Output = ()>>>;

const READABLE: f32 = 4.5;
const HIGHLY_READABLE: f32 = 7.0;
const VISIBLE: f32 = 3.0;
const PALETTES: [ThemePalette; 8] = [
    ThemePalette::Standard,
    ThemePalette::HighContrast,
    ThemePalette::Github,
    ThemePalette::Coffee,
    ThemePalette::Paper,
    ThemePalette::Nature,
    ThemePalette::Grey,
    ThemePalette::Amber,
];

pub fn readable(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let context = app.load();
        context.open_launcher().unwrap();
        let launcher = context.launcher().unwrap();
        let theme = launcher.component().global::<Theme>();
        let mut problems = Vec::new();
        for palette in PALETTES {
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                theme.invoke_choose(mode, palette);
                assert_eq!(theme.get_dark(), mode == ThemeMode::Dark);
                for problem in unreadable(&theme.get_colors(), palette) {
                    problems.push(format!("{palette:?} {mode:?}: {problem}"));
                }
            }
        }
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    })
}

fn unreadable(colors: &ThemeColors, palette: ThemePalette) -> Vec<String> {
    let least = if palette == ThemePalette::HighContrast {
        HIGHLY_READABLE
    } else {
        READABLE
    };
    let surfaces = [
        colors.background,
        colors.surface,
        colors.surface_sidebar,
        colors.surface_chrome,
        colors.surface_raised,
        colors.surface_overlay,
        colors.hover,
        colors.selection,
    ];
    let code = [
        colors.surface,
        colors.diff_added_bg,
        colors.diff_removed_bg,
        colors.conflict_ours,
        colors.conflict_theirs,
    ];
    let lanes: Vec<Color> = colors.graph_lanes.iter().collect();
    let groups: [(&str, &[Color], &[Color], f32); 13] = [
        (
            "text",
            &[
                colors.text,
                colors.text_strong,
                colors.text_secondary,
                colors.text_muted,
                colors.text_faint,
                colors.accent,
            ],
            &surfaces,
            least,
        ),
        (
            "code",
            &[
                colors.syntax_plain,
                colors.syntax_keyword,
                colors.syntax_string,
                colors.syntax_comment,
                colors.syntax_number,
                colors.syntax_constant,
                colors.syntax_type,
                colors.syntax_function,
                colors.syntax_variable,
                colors.syntax_operator,
                colors.syntax_punctuation,
                colors.syntax_tag,
                colors.syntax_attribute,
                colors.diff_context_text,
                colors.diff_gutter_text,
            ],
            &code,
            least,
        ),
        (
            "buttons",
            &[colors.accent_text],
            &[
                colors.accent_fill,
                colors.accent_fill_hover,
                colors.accent_fill_pressed,
            ],
            least.min(READABLE),
        ),
        (
            "danger buttons",
            &[colors.danger_text],
            &[
                colors.danger_fill,
                colors.danger_fill_hover,
                colors.danger_fill_pressed,
            ],
            least.min(READABLE),
        ),
        (
            "controls",
            &[colors.control_text],
            &[
                colors.control,
                colors.control_hover,
                colors.control_pressed,
                colors.field,
            ],
            least,
        ),
        (
            "success",
            &[colors.success],
            &[colors.surface, colors.success_bg],
            least,
        ),
        (
            "warning",
            &[colors.warning],
            &[colors.surface, colors.warning_bg],
            least,
        ),
        (
            "danger",
            &[colors.danger],
            &[colors.surface, colors.danger_bg],
            least,
        ),
        (
            "info",
            &[colors.info],
            &[colors.surface, colors.info_bg],
            least,
        ),
        ("pills", &[colors.pill_text], &[colors.pill_bg], least),
        (
            "tooltips",
            &[colors.tooltip_text],
            &[colors.tooltip_bg],
            least,
        ),
        ("graph lanes", &lanes, &[colors.surface], VISIBLE),
        (
            "outlines",
            &[colors.control_border_strong, colors.focus_ring],
            &[colors.surface],
            VISIBLE,
        ),
    ];
    let mut problems = Vec::new();
    for (name, texts, backgrounds, least) in groups {
        for text in texts {
            for background in backgrounds {
                let contrast = contrast(*text, over(*background, colors.surface));
                if contrast < least {
                    problems.push(format!(
                        "{name} {text:?} on {background:?} has {contrast:.2}"
                    ));
                }
            }
        }
    }
    problems
}

fn over(color: Color, below: Color) -> Color {
    let alpha = f32::from(color.alpha()) / 255.0;
    let blend = |top: u8, bottom: u8| {
        (f32::from(top) * alpha + f32::from(bottom) * (1.0 - alpha)).round() as u8
    };
    Color::from_rgb_u8(
        blend(color.red(), below.red()),
        blend(color.green(), below.green()),
        blend(color.blue(), below.blue()),
    )
}

fn contrast(first: Color, second: Color) -> f32 {
    let (first, second) = (luminance(first), luminance(second));
    (first.max(second) + 0.05) / (first.min(second) + 0.05)
}

fn luminance(color: Color) -> f32 {
    let linear = |channel: u8| {
        let value = f32::from(channel) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.red()) + 0.7152 * linear(color.green()) + 0.0722 * linear(color.blue())
}

pub fn preview(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let window = app.open().await;
        let context = app.context();
        context.open_launcher().unwrap();
        let launcher = context.launcher().unwrap();
        launcher.window().set_size(LogicalSize::new(1100.0, 720.0));
        let shown = || {
            let (first, second) = (
                window.component().global::<Theme>(),
                launcher.component().global::<Theme>(),
            );
            assert_eq!(first.get_palette(), second.get_palette());
            assert_eq!(first.get_mode(), second.get_mode());
            assert_eq!(first.get_text_size(), second.get_text_size());
            first.get_palette()
        };
        window.click("More").await;
        window.click("Settings").await;
        choose(&*window.controller, 3);
        assert_eq!(shown(), ThemePalette::Coffee);
        assert_eq!(context.settings().palette, PalettePreference::Standard);
        window.click("Appearance").await;
        window.click("18").await;
        assert_eq!(launcher.component().global::<Theme>().get_text_size(), 18.0);
        window.click("Cancel").await;
        assert_eq!(shown(), ThemePalette::Standard);
        assert_eq!(launcher.component().global::<Theme>().get_text_size(), 14.0);
        launcher.settings_state().invoke_show();
        settle().await;
        choose(&*launcher, 5);
        click(&launcher, "Appearance").await;
        click(&launcher, "Dark").await;
        click(&launcher, "Save").await;
        assert_eq!(shown(), ThemePalette::Nature);
        assert_eq!(
            window.component().global::<Theme>().get_mode(),
            ThemeMode::Dark
        );
        assert_eq!(context.settings().palette, PalettePreference::Nature);
    })
}

pub fn appearance(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let window = app.open().await;
        let context = app.context();
        context.update_settings(window.controller.toasts(), |settings| {
            settings.theme = ThemePreference::Dark;
        });
        let theme = || window.component().global::<Theme>();
        let own_color = theme().get_diff_added_text();
        window.resize(1100.0, 800.0).await;
        window.controller.settings_state().invoke_show();
        settle().await;
        window.click("Appearance").await;
        window.wait_for("Corners").await.set_accessible_value("0");
        settle().await;
        assert_eq!(theme().get_radius_xl(), 0.0);
        window.click("Text only").await;
        assert!(theme().get_diff_text_only());
        window.click("Blue for added lines").await;
        let blue = Color::from_rgb_u8(0x7a, 0xb8, 0xff);
        assert_eq!(theme().get_diff_added_text(), blue);
        window
            .wait_for("Colour code for removed lines")
            .await
            .set_accessible_value("#202020");
        window
            .wait_for("The colour for removed lines is hard to read in this theme.")
            .await;
        window.click("Reset removed lines").await;
        window
            .wait_until_gone("The colour for removed lines is hard to read in this theme.")
            .await;
        window
            .wait_for("Colour code for removed lines")
            .await
            .set_accessible_value("reddish");
        window.click("Save").await;
        window
            .wait_for("reddish is not a colour code. Write it like #1f8a4c.")
            .await;
        window.click("Reset removed lines").await;
        window.click("Save").await;
        window.wait_until_gone("Save").await;
        let saved = context.settings();
        assert_eq!(saved.corner_radius, 0);
        assert_eq!(saved.diff_style, DiffStyle::Text);
        assert_eq!(saved.dark_diff_colors.added, "#7ab8ff".parse().ok());
        assert_eq!(saved.dark_diff_colors.removed, None);
        assert_eq!(saved.light_diff_colors.added, None);
        window.controller.settings_state().invoke_show();
        settle().await;
        window.click("Appearance").await;
        window.click("Reset appearance").await;
        assert!(!theme().get_diff_text_only());
        assert_eq!(theme().get_radius_md(), 6.0);
        window.click("Cancel").await;
        assert_eq!(theme().get_diff_added_text(), blue);
        assert_eq!(theme().get_radius_md(), 0.0);
        window.controller.settings_state().invoke_show();
        settle().await;
        window.click("Appearance").await;
        window.click("Reset appearance").await;
        window.wait_for("Corners").await.set_accessible_value("99");
        window.click("Save").await;
        window.wait_until_gone("Save").await;
        assert_eq!(context.settings().corner_radius, MAX_CORNER_RADIUS);
        assert_eq!(context.settings().diff_style, DiffStyle::Background);
        context.update_settings(window.controller.toasts(), |settings| {
            settings.theme = ThemePreference::Dark;
        });
        assert_eq!(theme().get_diff_added_text(), own_color);
    })
}

pub fn one_dialog(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let window = app.open().await;
        let context = app.context();
        context.open_launcher().unwrap();
        let launcher = context.launcher().unwrap();
        launcher.settings_state().invoke_show();
        choose(&*launcher, 3);
        window.controller.settings_state().invoke_show();
        settle().await;
        assert!(!window.controller.settings_state().get_open());
        launcher
            .window()
            .dispatch_event(WindowEvent::CloseRequested);
        until("the launcher is closed", || context.launcher().is_none()).await;
        assert_eq!(
            window.component().global::<Theme>().get_palette(),
            ThemePalette::Standard
        );
        window.controller.settings_state().invoke_show();
        window.wait_for("Clone into").await;
    })
}

pub fn small_window(app: Rc<App>) -> Finished {
    Box::pin(async move {
        let window = app.open().await;
        app.context()
            .update_settings(window.controller.toasts(), |settings| {
                settings.font_size = MAX_FONT_SIZE;
            });
        window.resize(900.0, 480.0).await;
        window.controller.settings_state().invoke_show();
        for section in ["General", "Appearance", "Auth", "About"] {
            window.click(section).await;
            for button in ["Cancel", "Save"] {
                let button = window.wait_for(button).await;
                let bottom = button.absolute_position().y + button.size().height;
                assert!(bottom <= window.height(), "{section} ends at {bottom}");
            }
        }
        window.click("General").await;
        let mut form = window.controller.settings_state().get_form();
        form.fetch_interval = "often".into();
        window.controller.settings_state().set_form(form);
        window.click("Save").await;
        window
            .wait_for("Fetch interval must be a whole number from 0 to 1440.")
            .await;
        window.press(Key::Escape).await;
        window.wait_until_gone("Save").await;
        window.control("2").await;
        assert_eq!(window.tab(), WorkspaceTab::Changes);
    })
}

fn choose(controller: &impl WindowController, palette_index: i32) {
    let state = controller.settings_state();
    let mut form = state.get_form();
    form.palette_index = palette_index;
    state.set_form(form.clone());
    state.invoke_preview(form);
}
