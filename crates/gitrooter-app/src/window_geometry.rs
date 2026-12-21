use std::rc::Rc;
use std::time::Duration;

use gitrooter_store::{WindowPosition, WindowSize, WindowState};
use slint::winit_030::winit::event::WindowEvent;
use slint::winit_030::{EventResult, WinitWindowAccessor};
use slint::{ComponentHandle, LogicalSize, PhysicalPosition, PhysicalSize, Timer};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowGeometry {
    pub position: WindowPosition,
    pub size: WindowSize,
    pub maximized: bool,
    pub minimized: bool,
}

pub fn record_geometry(state: &mut WindowState, geometry: WindowGeometry) {
    if geometry.minimized {
        return;
    }
    state.maximized = geometry.maximized;
    if geometry.maximized || geometry.size.width == 0 || geometry.size.height == 0 {
        return;
    }
    state.position = Some(geometry.position);
    state.size = Some(geometry.size);
}

pub fn capture_geometry(window: &slint::Window) -> WindowGeometry {
    let position = window.position();
    let size = window.size().to_logical(window.scale_factor());
    WindowGeometry {
        position: WindowPosition {
            x: position.x,
            y: position.y,
        },
        size: WindowSize {
            width: size.width.round().max(0.0) as u32,
            height: size.height.round().max(0.0) as u32,
        },
        maximized: window.is_maximized(),
        minimized: window.is_minimized(),
    }
}

pub fn restore_geometry(window: &slint::Window, state: &WindowState) {
    if let Some(size) = state.size {
        window.set_size(LogicalSize::new(size.width as f32, size.height as f32));
    }
    if let Some(position) = state.position {
        window.set_position(PhysicalPosition::new(position.x, position.y));
    }
}

pub fn restore_maximized(window: &slint::Window, state: &WindowState) {
    if state.maximized {
        window.set_maximized(true);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl ScreenRect {
    fn overlap(&self, other: &ScreenRect) -> u64 {
        let left = self.x.max(other.x);
        let top = self.y.max(other.y);
        let right = (i64::from(self.x) + i64::from(self.width))
            .min(i64::from(other.x) + i64::from(other.width));
        let bottom = (i64::from(self.y) + i64::from(self.height))
            .min(i64::from(other.y) + i64::from(other.height));
        let width = (right - i64::from(left)).max(0);
        let height = (bottom - i64::from(top)).max(0);
        u64::try_from(width * height).unwrap_or(0)
    }

    fn area(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Keep,
    Recenter { width: u32, height: u32 },
}

pub fn placement(window: ScreenRect, monitors: &[ScreenRect]) -> Placement {
    if monitors.is_empty() {
        return Placement::Keep;
    }
    let visible: u64 = monitors.iter().map(|monitor| window.overlap(monitor)).sum();
    if visible * 2 >= window.area() && window.area() > 0 {
        return Placement::Keep;
    }
    let primary = monitors[0];
    Placement::Recenter {
        width: window.width.min(primary.width),
        height: window.height.min(primary.height),
    }
}

pub fn keep_on_screen(window: &slint::Window) {
    let position = window.position();
    let size = window.size();
    let rect = ScreenRect {
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
    };
    let monitors: Vec<ScreenRect> = window
        .with_winit_window(|winit| {
            let primary = winit.primary_monitor();
            let mut monitors: Vec<_> = winit.available_monitors().collect();
            if let Some(primary) = primary
                && let Some(index) = monitors.iter().position(|monitor| *monitor == primary)
            {
                monitors.swap(0, index);
            }
            monitors
                .iter()
                .map(|monitor| ScreenRect {
                    x: monitor.position().x,
                    y: monitor.position().y,
                    width: monitor.size().width,
                    height: monitor.size().height,
                })
                .collect()
        })
        .unwrap_or_default();
    if let Placement::Recenter { width, height } = placement(rect, &monitors) {
        let primary = monitors[0];
        window.set_size(PhysicalSize::new(width, height));
        let x = primary.x + i32::try_from((primary.width - width) / 2).unwrap_or(0);
        let y = primary.y + i32::try_from((primary.height - height) / 2).unwrap_or(0);
        window.set_position(PhysicalPosition::new(x, y));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowChange {
    Geometry(WindowGeometry),
    Focus(bool),
}

pub fn track_window<C>(component: &C, on_change: impl Fn(WindowChange) + 'static)
where
    C: ComponentHandle + 'static,
{
    let weak = component.as_weak();
    let on_change = Rc::new(on_change);
    component.window().on_winit_window_event(move |_, event| {
        let focus = match event {
            WindowEvent::Moved(_) | WindowEvent::Resized(_) => None,
            WindowEvent::Focused(focused) => Some(*focused),
            _ => return EventResult::Propagate,
        };
        let weak = weak.clone();
        let on_change = Rc::clone(&on_change);
        Timer::single_shot(Duration::ZERO, move || {
            if let Some(component) = weak.upgrade() {
                on_change(match focus {
                    Some(focused) => WindowChange::Focus(focused),
                    None => WindowChange::Geometry(capture_geometry(component.window())),
                });
            }
        });
        EventResult::Propagate
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geometry(x: i32, width: u32) -> WindowGeometry {
        WindowGeometry {
            position: WindowPosition { x, y: 40 },
            size: WindowSize { width, height: 700 },
            maximized: false,
            minimized: false,
        }
    }

    #[test]
    fn normal_geometry_is_recorded() {
        let mut state = WindowState::default();
        record_geometry(&mut state, geometry(10, 1000));
        assert_eq!(state.position, Some(WindowPosition { x: 10, y: 40 }));
        assert_eq!(
            state.size,
            Some(WindowSize {
                width: 1000,
                height: 700
            })
        );
        assert!(!state.maximized);
    }

    #[test]
    fn maximizing_keeps_the_restored_geometry() {
        let mut state = WindowState::default();
        record_geometry(&mut state, geometry(10, 1000));
        record_geometry(
            &mut state,
            WindowGeometry {
                maximized: true,
                ..geometry(-8, 2560)
            },
        );
        assert!(state.maximized);
        assert_eq!(state.position, Some(WindowPosition { x: 10, y: 40 }));
        assert_eq!(state.size.unwrap().width, 1000);
    }

    #[test]
    fn minimized_windows_change_nothing() {
        let mut state = WindowState::default();
        record_geometry(&mut state, geometry(10, 1000));
        record_geometry(
            &mut state,
            WindowGeometry {
                minimized: true,
                maximized: true,
                ..geometry(-32000, 160)
            },
        );
        assert!(!state.maximized);
        assert_eq!(state.position, Some(WindowPosition { x: 10, y: 40 }));
    }

    #[test]
    fn empty_sizes_are_ignored() {
        let mut state = WindowState::default();
        record_geometry(&mut state, geometry(10, 0));
        assert_eq!(state.position, None);
        assert_eq!(state.size, None);
    }

    fn rect(x: i32, y: i32, width: u32, height: u32) -> ScreenRect {
        ScreenRect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn windows_mostly_on_a_monitor_stay_put() {
        let monitors = [rect(0, 0, 1920, 1080), rect(1920, 0, 2560, 1440)];
        assert_eq!(
            placement(rect(100, 100, 1000, 700), &monitors),
            Placement::Keep
        );
        assert_eq!(
            placement(rect(1500, 100, 1000, 700), &monitors),
            Placement::Keep
        );
        assert_eq!(placement(rect(9000, 100, 1000, 700), &[]), Placement::Keep);
    }

    #[test]
    fn off_screen_windows_are_recentred_and_shrunk_to_the_primary_monitor() {
        let monitors = [rect(0, 0, 1920, 1080)];
        assert_eq!(
            placement(rect(9000, 100, 1000, 700), &monitors),
            Placement::Recenter {
                width: 1000,
                height: 700
            }
        );
        assert_eq!(
            placement(rect(1500, 600, 3000, 2000), &monitors),
            Placement::Recenter {
                width: 1920,
                height: 1080
            }
        );
    }

    #[test]
    fn other_state_is_preserved() {
        let mut state = WindowState::default();
        state.sidebar_width = Some(280.0);
        record_geometry(&mut state, geometry(10, 1000));
        assert_eq!(state.sidebar_width, Some(280.0));
    }
}
