use super::SearchPage;
use super::table::Column;
use super::view::{COLUMN_GAP, SORT_GAP, SORT_GLYPH};
use crate::app_window::settings_page::change;
use crate::i18n::Language;
use crate::settings::Settings;
use crate::theme::{Theme, pixels, rem};
use crate::ui::{DETAIL_LINE, DETAIL_SIZE, Edge, divider, slot_width};
use gpui::{
    App, AppContext, Context, DragMoveEvent, EmptyView, Hsla, MouseButton, MouseDownEvent, Pixels, Window, canvas, div,
    prelude::*, px,
};
use std::cell::Cell;
use std::rc::Rc;

const MIN_COLUMN: f32 = 48.;
const DIVIDER_OPACITY: f32 = 0.35;

#[derive(Default)]
pub(super) struct ColumnMeasures(Rc<Cell<[Pixels; 4]>>);

pub(super) struct ColumnDivider;

pub(super) struct ColumnResize {
    left: Column,
    right: Column,
    preview: bool,
    original: [Pixels; 4],
    origin: Pixels,
    widths: Option<[f32; 4]>,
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

    pub(super) fn handle(
        &self,
        left: Column,
        right: Column,
        preview: bool,
        dragged: bool,
        accent: Hsla,
        cx: &Context<SearchPage>,
    ) -> impl IntoElement + Styled {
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
                    .h(rem(DETAIL_LINE))
                    .opacity(if dragged { 1. } else { DIVIDER_OPACITY })
                    .group_hover("column-divider", |style| style.opacity(1.))
                    .child(divider(Edge::Left, accent)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |page, event: &MouseDownEvent, _, cx| {
                    if event.click_count == 2 {
                        page.resizing = None;
                        store(preview, None, cx);
                        return;
                    }
                    page.resizing = Some(ColumnResize {
                        left,
                        right,
                        preview,
                        original: measures.get(),
                        origin: event.position.x,
                        widths: None,
                    });
                    page.show_dividers(true, cx);
                    cx.notify();
                }),
            )
            .on_drag(ColumnDivider, |_, _, _, cx| cx.new(|_| EmptyView))
    }
}

#[derive(Clone, Copy)]
pub(super) struct ColumnWidths {
    pub(super) chosen: Option<[f32; 4]>,
    pub(super) least: [Pixels; 4],
}

impl SearchPage {
    pub(super) fn drags_divider(&self, left: Column) -> bool {
        self.resizing.as_ref().is_some_and(|resize| resize.left == left)
    }

    pub(super) fn column_widths(&self, window: &Window, cx: &App) -> ColumnWidths {
        ColumnWidths { chosen: self.chosen_widths(cx), least: self.least_widths(window, cx) }
    }

    fn least_widths(&self, window: &Window, cx: &App) -> [Pixels; 4] {
        let (theme, strings) = (cx.global::<Theme>(), cx.global::<Language>().strings());
        Column::ALL.map(|column| {
            let label = slot_width(column.label(strings).into(), DETAIL_SIZE, theme, window);
            let sorted = self.sort.is_some_and(|sort| sort.key == column.key());
            let label = if sorted { label + pixels(SORT_GAP + SORT_GLYPH, window) } else { label };
            label.max(pixels(MIN_COLUMN, window))
        })
    }

    fn chosen_widths(&self, cx: &App) -> Option<[f32; 4]> {
        let preview = Self::shows_preview(cx);
        if let Some(widths) =
            self.resizing.as_ref().filter(|resize| resize.preview == preview).and_then(|resize| resize.widths)
        {
            return Some(widths);
        }
        let saved = cx.global::<Settings>().columns;
        let widths = if preview { saved.preview } else { saved.regular };
        widths.filter(|widths| {
            Column::ALL
                .into_iter()
                .zip(widths)
                .all(|(column, &width)| (preview && column == Column::Folder) || width > 0.)
        })
    }

    pub(super) fn resize_columns(
        &mut self,
        event: &DragMoveEvent<ColumnDivider>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let least = self.least_widths(window, cx);
        let Some(resize) = self.resizing.as_mut().filter(|resize| resize.preview == Self::shows_preview(cx)) else {
            return;
        };
        let delta = event.event.position.x - resize.origin;
        let widths = adjusted(
            resize.original,
            least,
            [resize.left, resize.right],
            delta,
            pixels(COLUMN_GAP, window) / COLUMN_GAP,
        );
        if widths != resize.widths {
            resize.widths = widths;
            cx.notify();
        }
    }

    pub(super) fn dividers_zone(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        div()
            .id("column-dividers")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .on_hover(cx.listener(|this, &hovered: &bool, _, cx| {
                if this.resizing.is_none() {
                    this.show_dividers(hovered, cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.finish_resize(true, cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.finish_resize(false, cx)))
    }

    fn show_dividers(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.dividers_shown != shown {
            self.dividers_shown = shown;
            cx.notify();
        }
    }

    fn finish_resize(&mut self, hovered: bool, cx: &mut Context<Self>) {
        let Some(resize) = self.resizing.take() else { return };
        self.show_dividers(hovered, cx);
        cx.notify();
        let Some(widths) = resize.widths else { return };
        store(resize.preview, Some(widths), cx);
    }
}

fn store(preview: bool, widths: Option<[f32; 4]>, cx: &mut Context<SearchPage>) {
    change(cx, |settings| {
        let columns = &mut settings.columns;
        *if preview { &mut columns.preview } else { &mut columns.regular } = widths;
    });
    cx.notify();
}

fn adjusted(
    mut widths: [Pixels; 4],
    least: [Pixels; 4],
    [left, right]: [Column; 2],
    delta: Pixels,
    unit: Pixels,
) -> Option<[f32; 4]> {
    let visible = |column: Column| widths.get(column as usize).is_some_and(|&width| width > px(0.));
    if !visible(left) || !visible(right) {
        return None;
    }
    let (before, after) = widths.split_at_mut_checked(right as usize)?;
    let (least_before, least_after) = least.split_at_checked(right as usize)?;
    if delta > px(0.) {
        *before.get_mut(left as usize)? += taken(after.iter_mut().zip(least_after), delta);
    } else {
        *after.first_mut()? += taken(before.iter_mut().zip(least_before).rev(), -delta);
    }
    Some(widths.map(|width| width / unit))
}

fn taken<'a>(givers: impl Iterator<Item = (&'a mut Pixels, &'a Pixels)>, wanted: Pixels) -> Pixels {
    let mut left = wanted;
    for (width, &least) in givers {
        let given = (*width - least).max(px(0.)).min(left);
        *width -= given;
        left -= given;
    }
    wanted - left
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEAST: [f32; 4] = [96., 96., 96., 80.];

    #[test]
    fn dragging_a_divider_redistributes_only_the_adjacent_widths() {
        let widths = [200., 320., 160., 320.].map(px);
        let [delta, unit] = [180., 2.].map(px);
        assert_eq!(
            adjusted(widths, LEAST.map(px), [Column::Name, Column::Folder], delta, unit),
            Some([190., 70., 80., 160.])
        );
    }

    #[test]
    fn the_hidden_folder_neither_gives_nor_takes_width() {
        let widths = [320., 0., 160., 320.].map(px);
        let [delta, unit] = [200., 2.].map(px);
        assert_eq!(
            adjusted(widths, LEAST.map(px), [Column::Name, Column::Size], delta, unit),
            Some([260., 0., 48., 92.])
        );
    }

    #[test]
    fn a_column_at_its_least_width_passes_the_push_on_to_the_next() {
        let widths = [200., 320., 160., 320.].map(px);
        let drag = |divider: [Column; 2], delta: f32| {
            let [delta, unit] = [delta, 2.].map(px);
            adjusted(widths, LEAST.map(px), divider, delta, unit)
        };
        let first = [Column::Name, Column::Folder];
        let last = [Column::Size, Column::Modified];
        assert_eq!(drag(first, 244.), Some([222., 48., 70., 160.]));
        assert_eq!(drag(first, 388.), Some([294., 48., 48., 110.]));
        assert_eq!(drag(first, 2000.), Some([364., 48., 48., 40.]));
        assert_eq!(drag(last, -100.), Some([100., 142., 48., 210.]));
        assert_eq!(drag(last, -2000.), Some([48., 48., 48., 356.]));
    }

    #[test]
    fn a_divider_back_where_it_started_changes_nothing() {
        let widths = [200., 320., 160., 320.].map(px);
        for delta in [0., -0.].map(px) {
            let dragged = adjusted(widths, LEAST.map(px), [Column::Folder, Column::Size], delta, widths[0] / 100.);
            assert_eq!(dragged.unwrap(), [100., 160., 80., 160.]);
        }
    }

    #[test]
    fn columns_away_from_the_dragged_divider_keep_their_exact_place() {
        let widths = [201., 319., 161., 319.].map(px);
        for step in 1_u8..60 {
            let delta = px(f32::from(step));
            let dragged = adjusted(widths, LEAST.map(px), [Column::Size, Column::Modified], delta, widths[0] / 100.5);
            let [name, folder, size, modified] = dragged.unwrap();
            assert_eq!((name, folder, size + modified), (100.5, 159.5, 240.), "dragged by {step}");
        }
    }

    #[test]
    fn each_column_stops_at_its_own_least_width() {
        let widths = [200., 320., 160., 320.].map(px);
        let [delta, unit] = [400., 2.].map(px);
        assert_eq!(
            adjusted(widths, LEAST.map(px), [Column::Size, Column::Modified], delta, unit),
            Some([100., 160., 200., 40.])
        );
    }
}
