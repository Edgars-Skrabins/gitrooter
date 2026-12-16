use std::rc::Rc;
use std::time::Duration;

use gitrooter_store::{WindowPosition, WindowSize, WindowState};
use slint::winit_030::winit::event::WindowEvent;
use slint::winit_030::{EventResult, WinitWindowAccessor};
use slint::{ComponentHandle, LogicalSize, PhysicalPosition, Timer};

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

pub fn track_geometry<C>(component: &C, on_change: impl Fn(WindowGeometry) + 'static)
where
    C: ComponentHandle + 'static,
{
    let weak = component.as_weak();
    let on_change = Rc::new(on_change);
    component.window().on_winit_window_event(move |_, event| {
        if matches!(event, WindowEvent::Moved(_) | WindowEvent::Resized(_)) {
            let weak = weak.clone();
            let on_change = Rc::clone(&on_change);
            Timer::single_shot(Duration::ZERO, move || {
                if let Some(component) = weak.upgrade() {
                    on_change(capture_geometry(component.window()));
                }
            });
        }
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

    #[test]
    fn other_state_is_preserved() {
        let mut state = WindowState::default();
        state.sidebar_width = Some(280.0);
        record_geometry(&mut state, geometry(10, 1000));
        assert_eq!(state.sidebar_width, Some(280.0));
    }
}
