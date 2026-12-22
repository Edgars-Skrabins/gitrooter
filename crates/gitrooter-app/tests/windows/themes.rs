use std::pin::Pin;
use std::rc::Rc;

use gitrooter_app::windows::WindowController;
use gitrooter_app::{LauncherWindow, Theme, ThemeColors, ThemeMode, ThemePalette};
use gitrooter_store::PalettePreference;
use slint::{Color, ComponentHandle, LogicalSize, Model};

use crate::driver::App;
use crate::launcher::click;

type Finished = Pin<Box<dyn Future<Output = ()>>>;

const READABLE: f32 = 4.5;
const HIGHLY_READABLE: f32 = 7.0;
const VISIBLE: f32 = 3.0;
const PALETTES: [ThemePalette; 7] = [
    ThemePalette::Standard,
    ThemePalette::HighContrast,
    ThemePalette::Github,
    ThemePalette::Coffee,
    ThemePalette::Paper,
    ThemePalette::Nature,
    ThemePalette::Grey,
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
        let context = app.load();
        context.open_launcher().unwrap();
        let launcher = context.launcher().unwrap();
        launcher.window().set_size(LogicalSize::new(1100.0, 720.0));
        let window = launcher.component();
        let shown = || window.global::<Theme>().get_palette();
        window.invoke_open_settings();
        choose(window, 3);
        assert_eq!(shown(), ThemePalette::Coffee);
        assert_eq!(context.settings().palette, PalettePreference::Standard);
        click(&launcher, "Cancel").await;
        assert_eq!(shown(), ThemePalette::Standard);
        window.invoke_open_settings();
        choose(window, 5);
        click(&launcher, "Dark").await;
        click(&launcher, "Save").await;
        assert_eq!(shown(), ThemePalette::Nature);
        assert_eq!(window.global::<Theme>().get_mode(), ThemeMode::Dark);
        assert_eq!(context.settings().palette, PalettePreference::Nature);
    })
}

fn choose(window: &LauncherWindow, palette_index: i32) {
    let mut settings = window.get_settings();
    settings.palette_index = palette_index;
    window.set_settings(settings.clone());
    window.invoke_preview_theme(settings);
}
