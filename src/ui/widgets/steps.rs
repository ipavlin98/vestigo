use super::super::tip::{Tip, with_tip};
use super::path::shape;
use crate::theme::rem;
use gpui::{Div, ElementId, Stateful, TextAlign, canvas, div, prelude::*};
use std::cell::Cell;
use std::rc::Rc;

pub(crate) fn stepped_label(id: impl Into<ElementId>, steps: Vec<String>, tip: Tip, line: f32) -> Stateful<Div> {
    let shortened = Rc::new(Cell::new(None));
    let measured = shortened.clone();
    let text = canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let color = window.text_style().color;
            let room = bounds.size.width;
            let step = widest_fitting(&steps, |step| shape(&same_digits(step), color, window).width <= room);
            measured.set((step > 0).then_some(bounds));
            let Some(shown) = steps.get(step) else { return };
            let line = shape(shown, color, window);
            if let Err(error) = line.paint(bounds.origin, bounds.size.height, TextAlign::Left, None, window, cx) {
                log::warn!("label paint failed: {error}");
            }
        },
    )
    .size_full();
    with_tip(div().h(rem(line)).line_height(rem(line)).child(text).id(id), tip, shortened)
}

fn same_digits(text: &str) -> String {
    text.chars().map(|ch| if ch.is_ascii_digit() { '0' } else { ch }).collect()
}

fn widest_fitting(steps: &[String], fits: impl Fn(&str) -> bool) -> usize {
    steps.iter().position(|step| fits(step)).unwrap_or(steps.len().saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_narrower_label_steps_down_and_stops_at_the_shortest() {
        let steps = ["15.12.2026 09:46", "15.12.2026", "12.2026", "2026"].map(str::to_owned);
        let step = |width: usize| widest_fitting(&steps, |text| text.len() <= width);
        assert_eq!([16, 15, 10, 9, 7, 6, 4, 1].map(step), [0, 1, 1, 2, 2, 3, 3, 3]);
    }
}
