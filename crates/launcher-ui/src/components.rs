use gpui::{
    Bounds, Canvas, DispatchPhase, Div, ElementId, Entity, FontWeight, Hitbox, HitboxBehavior,
    MouseButton, MouseDownEvent, MouseUpEvent, PathBuilder, Pixels, Point, SharedString, Stateful,
    Window, canvas, div, point, prelude::*, px,
};

use crate::theme::{self, color};

pub fn display(text: impl Into<SharedString>) -> Div {
    div()
        .font_weight(theme::DISPLAY_WEIGHT)
        .italic()
        .whitespace_nowrap()
        .child(text.into().to_uppercase())
}

pub fn section_label(text: impl Into<SharedString>) -> Div {
    div()
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .text_color(color(theme::TEXT_DIM))
        .child(text.into().to_uppercase())
}

pub fn panel() -> Div {
    div()
        .flex()
        .flex_col()
        .p_4()
        .gap_3()
        .rounded(theme::RADIUS_LG)
        .border_1()
        .border_color(color(theme::BORDER))
        .bg(color(theme::SURFACE))
}

#[derive(Clone, Copy)]
pub struct SlantColors {
    pub fill: u32,
    pub hover: u32,
    pub pressed: u32,
    pub border: Option<u32>,
}

fn parallelogram(bounds: Bounds<Pixels>, inset: Pixels) -> [Point<Pixels>; 4] {
    let skew = (bounds.size.height * theme::SLANT).min(theme::SLANT_MAX);
    let left = bounds.origin.x + inset;
    let right = bounds.origin.x + bounds.size.width - inset;
    let top = bounds.origin.y + inset;
    let bottom = bounds.origin.y + bounds.size.height - inset;
    [
        point(left + skew, top),
        point(right, top),
        point(right - skew, bottom),
        point(left, bottom),
    ]
}

fn toward(from: Point<Pixels>, to: Point<Pixels>, distance: f32) -> Point<Pixels> {
    let dx = f32::from(to.x - from.x);
    let dy = f32::from(to.y - from.y);
    let length = (dx * dx + dy * dy).sqrt().max(f32::EPSILON);
    let step = (distance / length).min(0.5);
    point(from.x + px(dx * step), from.y + px(dy * step))
}

fn rounded_parallelogram(
    builder: &mut PathBuilder,
    bounds: Bounds<Pixels>,
    inset: Pixels,
    radius: f32,
) {
    let corners = parallelogram(bounds, inset);
    let count = corners.len();
    for index in 0..=count {
        let corner = corners[index % count];
        let previous = corners[(index + count - 1) % count];
        let next = corners[(index + 1) % count];
        let entry = toward(corner, previous, radius);
        let exit = toward(corner, next, radius);
        if index == 0 {
            builder.move_to(exit);
        } else {
            builder.line_to(entry);
            builder.curve_to(exit, corner);
        }
    }
    builder.close();
}

fn paint_slant(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    inset: Pixels,
    fill: u32,
    border: Option<u32>,
) {
    let mut shape = PathBuilder::fill();
    rounded_parallelogram(&mut shape, bounds, inset, theme::SLANT_RADIUS);
    if let Ok(path) = shape.build() {
        window.paint_path(path, color(fill));
    }
    if let Some(border) = border {
        let mut outline = PathBuilder::stroke(px(1.0));
        rounded_parallelogram(&mut outline, bounds, inset + px(0.5), theme::SLANT_RADIUS);
        if let Ok(path) = outline.build() {
            window.paint_path(path, color(border));
        }
    }
}

pub fn slant_background(colors: SlantColors) -> Canvas<(Hitbox, Entity<bool>)> {
    canvas(
        |bounds, window, cx| {
            let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
            let pressed = window.use_keyed_state("slant-pressed", cx, |_, _| false);
            (hitbox, pressed)
        },
        move |bounds, (hitbox, pressed), window, cx| {
            let hovered = hitbox.is_hovered(window);
            let is_pressed = *pressed.read(cx) && hovered;
            let (fill, inset, border) = if is_pressed {
                (
                    colors.pressed,
                    px(1.5),
                    colors.border.map(|_| theme::ACCENT),
                )
            } else if hovered {
                (colors.hover, px(0.0), colors.border)
            } else {
                (colors.fill, px(0.0), colors.border)
            };
            paint_slant(window, bounds, inset, fill, border);
            window.on_mouse_event({
                let pressed = pressed.clone();
                let hitbox = hitbox.clone();
                move |event: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble
                        && event.button == MouseButton::Left
                        && hitbox.is_hovered(window)
                    {
                        pressed.update(cx, |state, cx| {
                            *state = true;
                            cx.notify();
                        });
                    }
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && *pressed.read(cx) {
                    pressed.update(cx, |state, cx| {
                        *state = false;
                        cx.notify();
                    });
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

pub fn slanted(id: impl Into<ElementId>, colors: SlantColors, text: u32) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .text_color(color(text))
        .cursor_pointer()
        .hover(move |style| style.text_color(color(text)))
        .active(|style| style.top(px(1.0)))
        .child(slant_background(colors))
}

fn button_base(
    id: impl Into<ElementId>,
    bg: u32,
    hover: u32,
    pressed: u32,
    border: Option<u32>,
    text: u32,
) -> Stateful<Div> {
    slanted(
        id,
        SlantColors {
            fill: bg,
            hover,
            pressed,
            border,
        },
        text,
    )
}

pub fn primary_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    button_base(
        id,
        theme::ACCENT,
        theme::ACCENT_HOVER,
        theme::ACCENT_PRESSED,
        None,
        theme::TEXT_ON_ACCENT,
    )
    .px_5()
    .py_2()
    .child(display(label).text_base())
}

pub fn secondary_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .px_6()
        .py_2()
        .rounded(theme::RADIUS)
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::SURFACE_RAISED))
        .text_color(color(theme::TEXT))
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .hover(|style| style.bg(color(theme::SURFACE_RAISED_HOVER)))
        .active(|style| {
            style
                .bg(color(theme::SURFACE))
                .border_color(color(theme::ACCENT))
        })
        .child(label.into())
}

pub fn option_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
) -> Stateful<Div> {
    let (bg, hover, border, text) = if active {
        (
            theme::ACCENT,
            theme::ACCENT_HOVER,
            theme::ACCENT,
            theme::TEXT_ON_ACCENT,
        )
    } else {
        (
            theme::SURFACE_RAISED,
            theme::SURFACE_RAISED_HOVER,
            theme::BORDER_STRONG,
            theme::TEXT,
        )
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .min_w(px(64.0))
        .px_4()
        .py(px(6.0))
        .rounded(theme::RADIUS)
        .border_1()
        .border_color(color(border))
        .bg(color(bg))
        .text_color(color(text))
        .text_sm()
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .hover(move |style| style.bg(color(hover)))
        .child(label.into())
}

pub fn toggle(id: impl Into<ElementId>, on: bool) -> Stateful<Div> {
    let (track, knob) = if on {
        (theme::ACCENT, theme::TEXT)
    } else {
        (theme::SURFACE_RAISED, theme::TEXT_MUTED)
    };
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .w(px(44.0))
        .h(px(24.0))
        .px(px(3.0))
        .rounded_full()
        .border_1()
        .border_color(color(if on {
            theme::ACCENT
        } else {
            theme::BORDER_STRONG
        }))
        .bg(color(track))
        .cursor_pointer()
        .when(on, |track| track.justify_end())
        .child(div().size(px(16.0)).rounded_full().bg(color(knob)))
}

pub fn setting_row(label: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_6()
        .min_h(px(44.0))
        .child(
            div()
                .flex_none()
                .font_weight(FontWeight::SEMIBOLD)
                .child(label.into()),
        )
}

pub fn play_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
) -> Stateful<Div> {
    let base = if enabled {
        button_base(
            id,
            theme::ACCENT,
            theme::ACCENT_HOVER,
            theme::ACCENT_PRESSED,
            None,
            theme::TEXT_ON_ACCENT,
        )
    } else {
        button_base(
            id,
            theme::SURFACE_RAISED,
            theme::SURFACE_RAISED,
            theme::SURFACE_RAISED,
            Some(theme::BORDER_STRONG),
            theme::TEXT_MUTED,
        )
        .cursor_default()
    };
    base.h(px(58.0))
        .px_12()
        .gap_3()
        .child(play_icon())
        .child(display(label).text_size(px(30.0)))
}

fn play_icon() -> Div {
    div().text_size(px(26.0)).child("▶")
}

pub fn nav_tab(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
) -> Stateful<Div> {
    let (bg, hover, text) = if active {
        (theme::ACCENT, theme::ACCENT_HOVER, theme::TEXT_ON_ACCENT)
    } else {
        (theme::BAR, theme::SURFACE_HOVER, theme::TEXT_MUTED)
    };
    let pressed = if active {
        theme::ACCENT_PRESSED
    } else {
        theme::SURFACE_RAISED
    };
    button_base(id, bg, hover, pressed, None, text)
        .h(px(42.0))
        .px_6()
        .child(display(label).text_size(px(22.0)))
}

pub fn sub_tab(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
) -> Stateful<Div> {
    let (text, line) = if active {
        (theme::TEXT, theme::ACCENT)
    } else {
        (theme::TEXT_MUTED, theme::BAR)
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .h_full()
        .border_b_2()
        .border_color(color(line))
        .text_color(color(text))
        .font_weight(if active {
            FontWeight::BOLD
        } else {
            FontWeight::MEDIUM
        })
        .cursor_pointer()
        .hover(|style| style.text_color(color(theme::TEXT)))
        .child(label.into())
}

pub fn selectable_card(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    selected: bool,
) -> Stateful<Div> {
    let (bg, hover, border, title_color, detail_color) = if selected {
        (
            theme::ACCENT,
            theme::ACCENT_HOVER,
            theme::ACCENT_HOVER,
            theme::TEXT_ON_ACCENT,
            theme::ACCENT_SOFT,
        )
    } else {
        (
            theme::SURFACE,
            theme::SURFACE_HOVER,
            theme::BORDER,
            theme::TEXT,
            theme::TEXT_MUTED,
        )
    };
    let pressed = if selected {
        theme::ACCENT_PRESSED
    } else {
        theme::SURFACE_RAISED
    };
    div()
        .id(id)
        .flex()
        .rounded(theme::RADIUS_LG)
        .border_1()
        .border_color(color(border))
        .bg(color(bg))
        .cursor_pointer()
        .hover(move |style| style.bg(color(hover)))
        .active(move |style| style.bg(color(pressed)).border_color(color(theme::ACCENT)))
        .flex_col()
        .items_stretch()
        .justify_between()
        .w(theme::CARD_WIDTH)
        .min_h(theme::CARD_HEIGHT)
        .gap_3()
        .px_5()
        .py_4()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    display(title)
                        .whitespace_normal()
                        .text_size(px(20.0))
                        .line_height(px(22.0))
                        .text_color(color(title_color)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(color(detail_color))
                        .truncate()
                        .child(detail.into()),
                ),
        )
}

pub fn top_bar() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_8()
        .h(theme::TOP_BAR_HEIGHT)
        .px_6()
        .bg(color(theme::BAR))
}

pub fn sub_tab_bar() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_6()
        .h(px(44.0))
        .px_6()
        .bg(color(theme::BAR))
        .border_b_1()
        .border_color(color(theme::BORDER))
}

pub fn bottom_bar() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_6()
        .h(theme::BOTTOM_BAR_HEIGHT)
        .pl_6()
        .pr_4()
        .bg(color(theme::BAR))
        .border_t_1()
        .border_color(color(theme::BORDER))
}

pub fn brand(name: impl Into<SharedString>) -> Div {
    let name = name.into();
    div().flex().items_center().gap_3().child(
        display(name)
            .text_size(px(28.0))
            .text_color(color(theme::TEXT)),
    )
}
