# 01 — Design system

Crate: `gitrooter-app` (`ui/` folder)

## Goal

Turn the chosen design direction into reusable Slint building blocks so every screen looks consistent and modern on all three platforms.

## Input

The design direction the owner picks from the published proposals. Its colours, type scale, spacing, radii and component shapes are the source for this spec's tokens.

## Tokens (`ui/theme.slint`)

An exported `global Theme` with:
- `dark: bool`, set from the `ThemePreference` setting and the OS preference.
- Colour roles: background, surface, surface-raised, surface-sunken, border, border-strong, text, text-muted, text-faint, accent, accent-text, focus-ring, success, warning, danger, info, diff-added-bg, diff-added-text, diff-removed-bg, diff-removed-text, diff-hunk-bg, and an 8-colour graph lane palette. Each has light and dark values.
- Type: UI font (Inter, bundled), mono font (JetBrains Mono, bundled), sizes xs 11, sm 12, md 13, lg 15, xl 18, xxl 24; weights regular, medium, semibold.
- Spacing scale 2, 4, 6, 8, 12, 16, 20, 24, 32; radii sm 4, md 6, lg 10; control height 28 and 32.
- Motion: durations fast 100 ms, normal 160 ms; one easing curve.

## Components (`ui/components/`)

Button (primary, secondary, ghost, danger; icon-only variant), IconButton, TextField, SearchField, Checkbox, Toggle, SegmentedControl, Tabs, Dropdown/Select, Menu and ContextMenu, Tooltip, Badge, Pill (branch and tag labels with lane colour), Avatar, ListRow (with leading icon, title, subtitle, trailing slot, selected and hover states), SplitView (draggable splitter), Toolbar, EmptyState, Spinner, ProgressBar, Toast, Dialog, ConfirmDialog, KeyboardShortcut hint.

## Icons

Lucide icon set as SVG files in `ui/icons/`, loaded with `@image-url`, recoloured with `colorize`.

## Accessibility and input

- Every interactive component is reachable by keyboard and shows a visible focus ring.
- Accessible roles and labels set on all components.
- Text contrast meets WCAG AA in both themes.
- Hover, pressed, disabled and focus states for every control.

## Gallery

A hidden `--gallery` launch flag opens a window showing every component in both themes, used to check the system visually.

## Acceptance criteria

- All components exist, used only through `Theme` tokens (no hard-coded colours or sizes outside `theme.slint`).
- Light and dark themes switch at runtime.
- Gallery renders without layout overflow at 1100×720 and at 200% scaling.
