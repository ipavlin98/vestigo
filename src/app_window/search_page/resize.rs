use super::SearchPage;
use super::table::Column;
use super::view::COLUMN_GAP;
use crate::app_window::settings_page::change;
use crate::settings::Settings;
use crate::theme::{pixels, rem};
use crate::ui::{Edge, divider};
use gpui::{
    App, AppContext, Context, DragMoveEvent, EmptyView, Hsla, MouseButton, MouseUpEvent, Pixels, Window, canvas, div,
    prelude::*, px,
};
use std::cell::Cell;
use std::rc::Rc;

const MIN_COLUMN: f32 = 48.;
const WEIGHT_SCALE: f32 = 10_000.;

#[derive(Default)]
pub(super) struct ColumnMeasures(Rc<Cell<[Pixels; 4]>>);

#[derive(Clone, Copy)]
struct Start {
    widths: [Pixels; 4],
    x: Pixels,
}

pub(super) struct ColumnResize {
    left: Column,
    right: Column,
    preview: bool,
    start: Rc<Cell<Option<Start>>>,
}

pub(super) struct ResizedColumns {
    preview: bool,
    weights: [u16; 4],
}

impl ColumnMeasures {
    pub(super) fn track(&self, column: Column) -> impl IntoElement {
        let measured = self.0.clone();
        canvas(
            move |bounds, _, _| {
                let mut widths = measured.get();
                if let Some(width) = widths.get_mut(column as usize) {
                    *width = bounds.size.width;
                }
                measured.set(widths);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    pub(super) fn handle(&self, left: Column, right: Column, preview: bool, accent: Hsla) -> impl IntoElement {
        let start = Rc::new(Cell::new(None));
        let resize = ColumnResize { left, right, preview, start: start.clone() };
        let measures = self.0.clone();
        div()
            .id(("column-divider", left as usize))
            .h_full()
            .w(rem(COLUMN_GAP))
            .flex_none()
            .flex()
            .justify_center()
            .items_center()
            .cursor_col_resize()
            .group("column-divider")
            .block_mouse_except_scroll()
            .child(
                div()
                    .relative()
                    .w_0()
                    .h(rem(crate::ui::DETAIL_LINE))
                    .opacity(0.35)
                    .group_hover("column-divider", |style| style.opacity(1.))
                    .child(divider(Edge::Left, accent)),
            )
            .on_mouse_down(MouseButton::Left, move |event, _, _| {
                start.set(Some(Start { widths: measures.get(), x: event.position.x }));
            })
            .on_drag(resize, |_, _, _, cx| cx.new(|_| EmptyView))
    }
}

impl SearchPage {
    pub(super) fn column_weights(&self, cx: &App) -> Option<[u16; 4]> {
        let preview = Self::shows_preview(cx);
        if let Some(resizing) = self.resizing.as_ref().filter(|resize| resize.preview == preview) {
            return Some(resizing.weights);
        }
        let widths = cx.global::<Settings>().column_widths;
        let weights = if preview { widths.preview } else { widths.regular };
        weights.filter(|weights| {
            Column::ALL
                .into_iter()
                .zip(weights)
                .all(|(column, &weight)| (preview && column == Column::Folder) || weight > 0)
        })
    }

    pub(super) fn resize_columns(
        &mut self,
        event: &DragMoveEvent<ColumnResize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let resize = event.drag(cx);
        let Some(start) = resize.start.get() else { return };
        if resize.preview != Self::shows_preview(cx) {
            return;
        }
        let delta = event.event.position.x - start.x;
        let minimum = pixels(MIN_COLUMN, window);
        if let Some(weights) = adjusted(start.widths, resize.left, resize.right, delta, minimum) {
            self.resizing = Some(ResizedColumns { preview: resize.preview, weights });
            cx.notify();
        }
    }

    pub(super) fn save_column_widths(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(resize) = self.resizing.take() else { return };
        change(cx, |settings| {
            let widths = &mut settings.column_widths;
            let slot = if resize.preview { &mut widths.preview } else { &mut widths.regular };
            *slot = Some(resize.weights);
        });
        cx.notify();
    }
}

fn adjusted(mut widths: [Pixels; 4], left: Column, right: Column, delta: Pixels, minimum: Pixels) -> Option<[u16; 4]> {
    let left_width = *widths.get(left as usize)?;
    let right_width = *widths.get(right as usize)?;
    let total = widths.into_iter().fold(px(0.), |sum, width| sum + width);
    if left_width <= px(0.) || right_width <= px(0.) {
        return None;
    }
    let delta = delta.clamp(minimum.min(left_width) - left_width, right_width - minimum.min(right_width));
    *widths.get_mut(left as usize)? += delta;
    *widths.get_mut(right as usize)? -= delta;
    Some(widths.map(|width| ((width / total) * WEIGHT_SCALE).round() as u16))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_a_divider_redistributes_only_the_adjacent_widths() {
        let widths = [100., 160., 80., 160.].map(px);
        let delta = 90.;
        let actual = adjusted(widths, Column::Name, Column::Folder, px(delta), px(MIN_COLUMN));
        assert_eq!(actual, Some([3800, 1400, 1600, 3200]));
    }

    #[test]
    fn preview_keeps_the_folder_hidden_and_limits_the_drag() {
        let widths = [160., 0., 80., 160.].map(px);
        let delta = 100.;
        let actual = adjusted(widths, Column::Name, Column::Size, px(delta), px(MIN_COLUMN));
        assert_eq!(actual, Some([4800, 0, 1200, 4000]));
    }
}
