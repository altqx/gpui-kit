use std::sync::Arc;

use super::*;
use crate::{
    input::{Input, InputState, Textarea, TextareaMode, TextareaState},
    text::test_fonts::{MONO, WideMonoTextSystem},
};
use gpui::{
    AppContext as _, Context, Render, TestAppContext, TestDispatcher, VisualTestContext, div,
};

/// Every character of the test font is as wide as the font size, so positions are in characters.
const CELL: Pixels = px(10.);

struct Harness {
    area: Entity<TextareaState>,
    field: Entity<InputState>,
    width: Pixels,
}

impl Render for Harness {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(self.width)
            .font_family(MONO)
            .text_size(CELL)
            .child(div().h(px(200.)).child(Textarea::new(&self.area)))
            .child(Input::new(&self.field))
    }
}

struct Drawn {
    area: LastLayout,
    field: LastLayout,
}

fn draw(text: &'static str, cells: f32) -> Drawn {
    draw_with(text, cells, |harness, cx| Drawn {
        area: harness.area.read(cx).last_layout.clone().unwrap(),
        field: harness.field.read(cx).last_layout.clone().unwrap(),
    })
}

fn draw_with<R>(text: &'static str, cells: f32, read: impl FnOnce(&Harness, &gpui::App) -> R) -> R {
    let fonts = Arc::new(WideMonoTextSystem);
    let mut cx = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, fonts);
    cx.update(crate::init);
    let window = cx.open_window(size(px(600.), px(400.)), |window, cx| Harness {
        area: cx.new(|cx| TextareaState::new(window, cx).default_value(text)),
        field: cx.new(|cx| {
            InputState::new(window, cx).default_value(text.lines().next().unwrap_or_default())
        }),
        width: CELL * cells,
    });
    let harness = window.root(&mut cx).unwrap();
    let mut cx = VisualTestContext::from_window(window.into(), &cx);
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        read(harness.read(cx), cx)
    })
}

fn row_left(layout: &LastLayout, row: usize) -> Pixels {
    layout.lines[0].row_x(row, layout.content_width)
}

fn carets(layout: &LastLayout, row: usize, indices: &[usize]) -> Vec<f32> {
    let caret = |index: &usize| {
        let position = layout.lines[0].position_for_index(*index, layout, false);
        let position = position.unwrap();
        assert_eq!(position.y, layout.line_height * row as f32);
        (position.x - row_left(layout, row)) / CELL
    };
    indices.iter().map(caret).collect()
}

fn clicks(layout: &LastLayout, row: usize, cells: &[f32]) -> Vec<usize> {
    let click = |cell: &f32| {
        let x = row_left(layout, row) + CELL * *cell;
        let y = layout.line_height * (row as f32 + 0.5);
        let index = layout.lines[0].closest_index_for_position(point(x, y), layout);
        index.unwrap().0
    };
    cells.iter().map(click).collect()
}

fn boxes(layout: &LastLayout, range: Range<usize>) -> Vec<Vec<(f32, f32)>> {
    let rows = TextElement::<TextareaMode>::layout_range_rows(&range, layout).unwrap();
    let in_cells = |(row, boxes): (usize, &Vec<Corners<Point<Pixels>>>)| {
        let cell = |x: Pixels| (x - row_left(layout, row)) / CELL;
        let edges = |corners: &Corners<Point<Pixels>>| {
            (cell(corners.top_left.x), cell(corners.top_right.x))
        };
        boxes.iter().map(edges).collect()
    };
    rows.iter().enumerate().map(in_cells).collect()
}

#[test]
fn arabic_text_reads_from_the_right() {
    let Drawn { area, field } = draw("سلام\nx", 30.);
    let first_letters = draw_with("سلام", 30., |harness, cx| {
        harness.field.read(cx).range_to_bounds(&(0..4)).unwrap()
    });
    assert_eq!(first_letters.size.width, CELL * 2.);
    for layout in [&area, &field] {
        assert_eq!(carets(layout, 0, &[0, 2, 8]), [4., 3., 0.]);
        assert_eq!(clicks(layout, 0, &[9., 2.9, -1.]), [0, 2, 8]);
        assert_eq!(boxes(layout, 0..4), [[(2., 4.)]]);
        assert_eq!(boxes(layout, 0..8), [[(0., 4.)]]);
    }
    assert_eq!(field.lines[0].closest_index_for_x(CELL * 9., &field), 0);
    assert_eq!(boxes(&area, 0..9), [[(-1., 4.)]], "with its line break");

    let columns_past_right_edge = |line: usize| {
        let line = &area.lines[line];
        let right = line.row_x(0, area.content_width) + line.wrapped_lines[0].width;
        line.columns_past_line_end(point(right + CELL * 5., px(0.)), &area)
    };
    assert_eq!([0, 1].map(columns_past_right_edge), [0, 5]);
}

#[test]
fn tokens_and_whitespace_marks_follow_right_to_left_text() {
    let fonts = Arc::new(WideMonoTextSystem);
    let cx = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, fonts);
    cx.update(|cx| {
        let system = gpui::WindowTextSystem::new(cx.text_system().clone());
        let shape = |text: &'static str| {
            let run = TextRun {
                len: text.len(),
                font: gpui::font(MONO),
                color: gpui::black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            system.shape_line(text.into(), CELL, &[run], None)
        };
        let fragment = |range, x, width, text| crate::input::display_map::InlineFragment {
            range,
            x,
            width,
            text,
            cells: None,
            caret_before: false,
        };
        let row = InputLine::inline(
            "@aسلام".into(),
            vec![
                fragment(0..2, px(0.), px(20.), None),
                fragment(2..10, px(20.), px(40.), Some(shape("سلام"))),
            ],
        );
        let carets = [2, 4, 10].map(|ix| row.x_for_index(ix));
        assert_eq!(carets, [px(60.), px(50.), px(20.)]);
        let clicks = [90., 49., 21.].map(|x| row.closest_index_for_x(px(x)));
        assert_eq!(clicks, [2, 4, 10]);
        assert_eq!(row.x_spans(0..6)[..], [px(0.)..px(20.), px(40.)..px(60.)]);
        assert_eq!(row.x_spans(0..10)[..], [px(0.)..px(60.)]);

        let words = InputLine::from(shape("سلام سلام"));
        assert_eq!(words.x_range_for_chars(8..9), (px(40.), px(50.)));
    });
}

#[test]
fn wrapped_rows_of_an_indented_arabic_paragraph_are_indented_from_the_right() {
    let Drawn { area, .. } = draw("    سلام سلام سلام", 12.);
    let line = &area.lines[0];
    assert_eq!(line.wrapped_lines.len(), 3);
    for row in 1..3 {
        let right = row_left(&area, row) + line.wrapped_lines[row].width;
        assert_eq!(right, area.content_width - CELL * 4.);
    }
}

#[test]
fn arabic_text_after_tags_is_selected_where_it_is_drawn() {
    let Drawn { area, field } = draw("{b}سلام\nx", 30.);
    for layout in [&area, &field] {
        assert_eq!(carets(layout, 0, &[0, 2, 3, 5, 11]), [0., 2., 7., 6., 3.]);
        assert_eq!(clicks(layout, 0, &[0.1, 6.1, 3.1]), [0, 5, 11]);
        assert_eq!(boxes(layout, 2..5), [[(2., 3.), (6., 7.)]]);
        assert_eq!(boxes(layout, 0..11), [[(0., 7.)]]);
    }
    assert_eq!(boxes(&area, 0..12), [[(0., 8.)]]);
    assert_eq!(boxes(&area, 5..12), [[(3., 6.), (7., 8.)]]);
}

#[test]
fn digits_in_arabic_text_keep_their_own_direction() {
    let Drawn { area, field } = draw("سلام 26\nx", 30.);
    for layout in [&area, &field] {
        assert_eq!(carets(layout, 0, &[0, 8, 10, 11]), [7., 3., 1., 2.]);
        assert_eq!(clicks(layout, 0, &[1.1, 5.1]), [10, 4]);
        assert_eq!(boxes(layout, 6..10), [[(0., 1.), (2., 4.)]]);
    }
}

#[test]
fn each_row_of_wrapped_arabic_text_reads_from_the_right() {
    let Drawn { area, .. } = draw("سلام سلام سلام", 8.);
    assert_eq!(area.lines[0].wrapped_lines.len(), 3);
    assert_eq!(carets(&area, 0, &[0, 4]), [5., 3.]);
    assert_eq!(carets(&area, 1, &[9, 11]), [5., 4.]);
    assert_eq!(clicks(&area, 1, &[9., 2.9]), [9, 13]);
    assert_eq!(boxes(&area, 4..13), [[(0., 3.)], [(3., 5.)]]);
}

#[test]
fn an_empty_line_has_a_caret_and_a_line_break() {
    let Drawn { area, field } = draw("\nسلام", 30.);
    for layout in [&area, &field] {
        assert_eq!(carets(layout, 0, &[0]), [0.]);
        assert_eq!(clicks(layout, 0, &[0., 3.]), [0, 0]);
    }
    assert_eq!(boxes(&area, 0..1), [[(0., 1.)]]);
}

#[test]
fn left_to_right_text_keeps_its_carets_and_one_box() {
    let Drawn { area, field } = draw("To 本\nx", 30.);
    for layout in [&area, &field] {
        assert_eq!(carets(layout, 0, &[0, 3, 6]), [0., 3., 4.]);
        assert_eq!(clicks(layout, 0, &[-1., 1.6, 9.]), [0, 2, 6]);
        assert_eq!(boxes(layout, 1..3), [[(1., 3.)]]);
    }
    assert_eq!(boxes(&area, 1..7), [[(1., 5.)]]);
}
