use std::ops::Range;

use gpui::{
    App, BidiRow, BorderStyle, Bounds, Corners, Edges, Element, ElementId, GlobalElementId,
    HighlightStyle, Hitbox, HitboxBehavior, Hsla, InspectorElementId, LayoutId, PaintQuad, Pixels,
    Point, SharedString, StyledText, Subscription, TextStyleRefinement, Window, transparent_black,
};

use crate::{
    TextSelectionHandle, TextSelectionRegistration, TextSelectionRun, text::RevealHandlerFn,
};

/// Plain text that participates in the window-scoped [`TextSelection`](crate::TextSelection).
///
/// Use [`Self::new`] for an independent run, or [`Self::with_handle`] when
/// several elements form one selectable document.
///
/// Applications must render one [`crate::TextSelectionLayer`] above their
/// content and call [`crate::init`] during startup. Selection and copy then
/// work without depending on `gpui-component`.
pub struct SelectableText {
    id: ElementId,
    handle: Option<TextSelectionHandle>,
    text: SharedString,
    styled_text: StyledText,
    document_order: u64,
    text_style: Option<TextStyleRefinement>,
    selection_color: Option<Hsla>,
    reveal_range: Option<Range<usize>>,
    reveal_handler: Option<Box<RevealHandlerFn>>,
}

/// The range last revealed by a [`SelectableText`], so a reveal only runs
/// when the requested range changes.
struct RevealedRange(Range<usize>);

impl SelectableText {
    /// Creates a run that owns its own selection.
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self::build(id.into(), None, text.into())
    }

    /// Creates a run that joins the document `handle` belongs to.
    pub fn with_handle(
        id: impl Into<ElementId>,
        handle: TextSelectionHandle,
        text: impl Into<SharedString>,
    ) -> Self {
        Self::build(id.into(), Some(handle), text.into())
    }

    fn build(id: ElementId, handle: Option<TextSelectionHandle>, text: SharedString) -> Self {
        Self {
            id,
            handle,
            styled_text: StyledText::new(text.clone()),
            text,
            document_order: 0,
            text_style: None,
            selection_color: None,
            reveal_range: None,
            reveal_handler: None,
        }
    }

    /// Places this run in reading order among the others sharing its handle.
    pub fn document_order(mut self, order: u64) -> Self {
        self.document_order = order;
        self
    }

    /// Sets the text style the run is laid out and painted with.
    pub fn text_style(mut self, style: TextStyleRefinement) -> Self {
        self.text_style = Some(style);
        self
    }

    /// Styles ranges of the text, such as the matches of a search, as
    /// [`StyledText::with_highlights`] does. The ranges are UTF-8 offsets, in
    /// order and without overlap.
    pub fn highlights(
        mut self,
        highlights: impl IntoIterator<Item = (Range<usize>, HighlightStyle)>,
    ) -> Self {
        self.styled_text = self.styled_text.with_highlights(highlights);
        self
    }

    /// Overrides the selection background, which defaults to the theme's
    /// `colors.selection` token.
    pub fn selection_color(mut self, color: Hsla) -> Self {
        self.selection_color = Some(color);
        self
    }

    /// Request that the visual line containing the start of this UTF-8 byte
    /// range scroll into view. The line is revealed once when the range is
    /// first supplied or changes, matching `TextViewState::reveal_range`, so
    /// the user can scroll away afterwards. Invalid ranges are ignored.
    pub fn reveal_range(mut self, range: Range<usize>) -> Self {
        self.reveal_range = Some(range);
        self
    }

    /// Receive the requested line's bounds in window coordinates during
    /// prepaint, for containers that manage scrolling through a custom handle.
    /// Without a handler, the element requests GPUI autoscroll.
    pub fn on_reveal(
        mut self,
        handler: impl Fn(Bounds<Pixels>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.reveal_handler = Some(Box::new(handler));
        self
    }

    fn reveal(
        &self,
        global_id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (Some(range), Some(global_id)) = (self.reveal_range.as_ref(), global_id) else {
            return;
        };
        if self.text.get(range.clone()).is_none() {
            return;
        }
        let changed = window.with_element_state(global_id, |revealed: Option<RevealedRange>, _| {
            let changed = revealed.is_none_or(|revealed| revealed.0 != *range);
            (changed, RevealedRange(range.clone()))
        });
        if !changed {
            return;
        }
        let layout = self.styled_text.layout();
        let Some(position) = layout.position_for_index(range.start) else {
            return;
        };
        let line = Bounds::new(
            gpui::point(bounds.left(), position.y),
            gpui::size(bounds.size.width, layout.line_height()),
        );
        if let Some(handler) = self.reveal_handler.as_ref() {
            handler(line, window, cx);
        } else {
            window.request_autoscroll(line);
        }
    }

    fn paint_selection(
        layout: &gpui::TextLayout,
        range: Range<usize>,
        color: Hsla,
        window: &mut Window,
    ) {
        for bounds in selection_quads(layout, range) {
            window.paint_quad(PaintQuad {
                bounds,
                background: color.into(),
                corner_radii: Corners::default(),
                border_widths: Edges::default(),
                border_color: transparent_black(),
                border_style: BorderStyle::default(),
            });
        }
    }
}

/// What a run that owns its selection keeps between frames.
struct OwnedSelection {
    handle: TextSelectionHandle,
    // A drag changes the selection without a frame of its own.
    _refresh: Subscription,
}

fn selection_quads(layout: &gpui::TextLayout, range: Range<usize>) -> Vec<Bounds<Pixels>> {
    let quads_between = |start: usize, end: usize, to_right_edge: bool| {
        let (Some(start), Some(mut end)) = (
            layout.position_for_index(start),
            layout.position_for_index(end),
        ) else {
            return Vec::new();
        };
        if to_right_edge {
            end.x = layout.bounds().right();
        }
        selection_quad_bounds(start, end, layout.bounds(), layout.line_height())
    };

    let lines = layout.line_layouts();
    if lines.iter().all(|line| line.bidi_rows().is_none()) {
        return quads_between(range.start, range.end, false);
    }

    let mut quads = Vec::new();
    let mut next_line_start = 0;
    for line in &lines {
        let line_start = next_line_start;
        let line_end = line_start + line.len();
        next_line_start = line_end + 1;
        if range.end <= line_start || range.start > line_end {
            continue;
        }
        let (start, end) = (range.start.max(line_start), range.end.min(line_end));
        let Some(rows) = line.bidi_rows() else {
            quads.extend(quads_between(start, end, range.end > line_end));
            continue;
        };
        for row in rows {
            let Some(row_end) = layout.position_for_index(line_start + row.range.end) else {
                continue;
            };
            let left = row_end.x - row.x_for_index(row.range.end);
            for span in row_spans(row, start - line_start..end - line_start) {
                quads.push(Bounds::from_corners(
                    Point::new(left + span.start, row_end.y),
                    Point::new(left + span.end, row_end.y + layout.line_height()),
                ));
            }
        }
    }
    quads
}

fn row_spans(row: &BidiRow, range: Range<usize>) -> impl Iterator<Item = Range<Pixels>> {
    row.visual_runs.iter().filter_map(move |run| {
        let start = range.start.max(run.range.start);
        let end = range.end.min(run.range.end);
        let x = |index: usize| match (index == run.range.end, run.is_rtl) {
            (false, _) => row.x_for_index(index),
            (true, true) => run.x.start,
            (true, false) => run.x.end,
        };
        (start < end).then(|| x(start).min(x(end))..x(start).max(x(end)))
    })
}

fn selection_quad_bounds(
    start: Point<Pixels>,
    end: Point<Pixels>,
    bounds: Bounds<Pixels>,
    line_height: Pixels,
) -> Vec<Bounds<Pixels>> {
    if start.y == end.y {
        return vec![Bounds::from_corners(
            start,
            Point::new(end.x, end.y + line_height),
        )];
    }

    let mut quads = vec![Bounds::from_corners(
        start,
        Point::new(bounds.right(), start.y + line_height),
    )];
    if end.y > start.y + line_height {
        quads.push(Bounds::from_corners(
            Point::new(bounds.left(), start.y + line_height),
            Point::new(bounds.right(), end.y),
        ));
    }
    quads.push(Bounds::from_corners(
        Point::new(bounds.left(), end.y),
        Point::new(end.x, end.y + line_height),
    ));
    quads
}

impl Element for SelectableText {
    type RequestLayoutState = TextSelectionHandle;
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let handle = self.handle.clone().unwrap_or_else(|| {
            window.with_element_state(
                global_id.expect("SelectableText must have a stable element id"),
                |retained: Option<OwnedSelection>, window| {
                    let retained = retained.unwrap_or_else(|| {
                        let handle = TextSelectionHandle::new(self.text.clone(), cx);
                        let refresh = handle.refresh_window_on_change(window, cx);
                        OwnedSelection {
                            handle,
                            _refresh: refresh,
                        }
                    });
                    (retained.handle.clone(), retained)
                },
            )
        });
        let (layout_id, ()) = if let Some(style) = self.text_style.clone() {
            window.with_text_style(Some(style), |window| {
                self.styled_text
                    .request_layout(global_id, inspector_id, window, cx)
            })
        } else {
            self.styled_text
                .request_layout(global_id, inspector_id, window, cx)
        };
        (layout_id, handle)
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        handle: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.styled_text
            .prepaint(global_id, inspector_id, bounds, &mut (), window, cx);
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let registration = TextSelectionRegistration::new(hitbox.clone(), bounds)
            .with_document_order(self.document_order)
            .with_text_bounds(vec![bounds])
            .with_rendered_element(handle, window, cx);
        handle.register(registration, window, cx);
        self.reveal(global_id, bounds, window, cx);
        hitbox
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        handle: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let layout = self.styled_text.layout().clone();
        let copy_text_before = handle.projected_copy_text(cx);
        let projection = handle.update_runs(
            &[
                TextSelectionRun::new(self.text.clone(), layout.clone(), bounds)
                    .with_document_order(self.document_order)
                    .with_text_align(window.text_style().text_align),
            ],
            cx,
        );
        if copy_text_before != handle.projected_copy_text(cx) {
            window.refresh();
        }
        let color = self
            .selection_color
            .unwrap_or_else(|| crate::Theme::global(cx).tokens.colors.selection);
        for range in projection.ranges().iter().flatten().cloned() {
            Self::paint_selection(&layout, range, color, window);
        }
        self.styled_text.paint(
            global_id,
            inspector_id,
            bounds,
            &mut (),
            &mut (),
            window,
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
        sync::Arc,
    };

    use gpui::{
        AppContext as _, Bounds, Context, IntoElement, Modifiers, MouseButton, ParentElement as _,
        Render, Styled as _, StyledText, TestAppContext, TestDispatcher, TextLayout, Window, div,
        point, px, size,
    };

    use super::SelectableText;
    use crate::{
        TextSelection, TextSelectionHandle, TextSelectionLayer,
        text::test_fonts::{MONO, WideMonoTextSystem},
    };

    struct SelectableTextTestView;

    impl Render for SelectableTextTestView {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(TextSelectionLayer).child(
                div()
                    .w(px(240.))
                    .h(px(32.))
                    .child(SelectableText::new("local", "alpha beta")),
            )
        }
    }

    #[gpui::test]
    fn explicit_handle_constructor_preserves_document_contract(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let handle = TextSelectionHandle::new("alpha beta", cx);
            let _ = SelectableText::with_handle("plain", handle, "alpha beta").document_order(42);
        });
    }

    #[gpui::test]
    fn local_handle_participates_in_window_selection(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| SelectableTextTestView);
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });

        cx.simulate_mouse_down(
            gpui::point(px(1.), px(12.)),
            MouseButton::Left,
            Modifiers::default(),
        );
        cx.simulate_mouse_move(
            gpui::point(px(220.), px(12.)),
            Some(MouseButton::Left),
            Modifiers::default(),
        );
        cx.simulate_mouse_up(
            gpui::point(px(220.), px(12.)),
            MouseButton::Left,
            Modifiers::default(),
        );
        cx.update(|window, cx| {
            let _ = window.draw(cx);
            assert_eq!(TextSelection::selected_text(window, cx), "alpha beta");
        });
    }

    #[test]
    fn a_drag_over_right_aligned_text_selects_the_letters_under_it() {
        struct RightAlignedView;

        impl Render for RightAlignedView {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div().size_full().child(TextSelectionLayer).child(
                    div()
                        .w(px(240.))
                        .h(px(32.))
                        .font_family(MONO)
                        .text_size(px(10.))
                        .text_right()
                        .child(SelectableText::new("local", "alpha beta")),
                )
            }
        }

        let fonts = Arc::new(WideMonoTextSystem);
        let mut cx = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, fonts);
        let (_, cx) = cx.add_window_view(|_, _| RightAlignedView);
        cx.update(|window, cx| window.draw(cx).clear(cx));

        let end = point(px(171.), px(5.));
        cx.simulate_mouse_down(
            point(px(1.), px(5.)),
            MouseButton::Left,
            Modifiers::default(),
        );
        cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::default());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            assert_eq!(TextSelection::selected_text(window, cx), "alp");
        });
    }

    struct HighlightedTestView;

    impl Render for HighlightedTestView {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let mark = gpui::HighlightStyle {
                background_color: Some(gpui::red()),
                font_weight: Some(gpui::FontWeight::BOLD),
                ..Default::default()
            };
            div().size_full().child(TextSelectionLayer).child(
                div()
                    .w(px(240.))
                    .h(px(32.))
                    .child(SelectableText::new("local", "alpha beta").highlights([(6..10, mark)])),
            )
        }
    }

    #[gpui::test]
    fn highlighted_text_selects_and_copies_as_plain_text(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| HighlightedTestView);
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });

        cx.simulate_mouse_down(
            gpui::point(px(1.), px(12.)),
            MouseButton::Left,
            Modifiers::default(),
        );
        cx.simulate_mouse_move(
            gpui::point(px(220.), px(12.)),
            Some(MouseButton::Left),
            Modifiers::default(),
        );
        cx.simulate_mouse_up(
            gpui::point(px(220.), px(12.)),
            MouseButton::Left,
            Modifiers::default(),
        );
        cx.update(|window, cx| {
            let _ = window.draw(cx);
            assert_eq!(TextSelection::selected_text(window, cx), "alpha beta");
        });
    }

    struct RevealTestView {
        first: Rc<Cell<Option<Bounds<gpui::Pixels>>>>,
        last: Rc<Cell<Option<Bounds<gpui::Pixels>>>>,
        invalid: Rc<Cell<Option<Bounds<gpui::Pixels>>>>,
    }

    impl Render for RevealTestView {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let text = "é alpha beta gamma delta epsilon";
            let reveal = |id, range, observed: Rc<Cell<_>>| {
                div().w(px(80.)).child(
                    SelectableText::new(id, text)
                        .reveal_range(range)
                        .on_reveal(move |bounds, _, _| observed.set(Some(bounds))),
                )
            };
            div()
                .flex()
                .items_start()
                .child(TextSelectionLayer)
                .child(reveal("first", 0..2, self.first.clone()))
                .child(reveal("last", 26..33, self.last.clone()))
                .child(reveal("invalid", 1..2, self.invalid.clone()))
        }
    }

    #[gpui::test]
    fn reveal_reports_the_wrapped_line_and_ignores_invalid_utf8(cx: &mut TestAppContext) {
        let first = Rc::new(Cell::new(None));
        let last = Rc::new(Cell::new(None));
        let invalid = Rc::new(Cell::new(None));
        let (_, cx) = cx.add_window_view(|_, _| RevealTestView {
            first: first.clone(),
            last: last.clone(),
            invalid: invalid.clone(),
        });
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });

        let first = first.get().expect("first line bounds");
        let last = last.get().expect("last line bounds");
        assert!(last.top() >= first.bottom());
        assert_eq!(last.size.height, first.size.height);
        assert_eq!(invalid.get(), None);
    }

    #[gpui::test]
    fn reveal_runs_once_per_range(cx: &mut TestAppContext) {
        let first = Rc::new(Cell::new(None));
        let last = Rc::new(Cell::new(None));
        let invalid = Rc::new(Cell::new(None));
        let (view, cx) = cx.add_window_view(|_, _| RevealTestView {
            first: first.clone(),
            last: last.clone(),
            invalid: invalid.clone(),
        });
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        assert!(first.take().is_some());

        // Redrawing with the same range must not reveal again.
        cx.update(|window, cx| {
            view.update(cx, |_, cx| cx.notify());
            let _ = window.draw(cx);
        });
        assert_eq!(first.get(), None);
    }

    struct CachedText {
        renders: Rc<Cell<usize>>,
    }

    impl Render for CachedText {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            SelectableText::new("local", "alpha beta")
        }
    }

    struct CachedTextParent {
        text: gpui::Entity<CachedText>,
    }

    impl Render for CachedTextParent {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(TextSelectionLayer).child(
                gpui::AnyView::from(self.text.clone())
                    .cached(gpui::StyleRefinement::default().w(px(240.)).h(px(32.))),
            )
        }
    }

    #[gpui::test]
    fn a_drag_redraws_the_text_before_the_button_is_released(cx: &mut TestAppContext) {
        let renders = Rc::new(Cell::new(0));
        let (_, cx) = cx.add_window_view({
            let renders = renders.clone();
            move |_, cx| CachedTextParent {
                text: gpui::AppContext::new(cx, |_| CachedText { renders }),
            }
        });
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        draw(cx);
        let before = renders.get();
        draw(cx);
        assert_eq!(
            renders.get(),
            before,
            "the text is cached while nothing changes"
        );

        cx.simulate_mouse_down(
            gpui::point(px(1.), px(12.)),
            MouseButton::Left,
            Modifiers::default(),
        );
        draw(cx);
        let pressed = renders.get();
        cx.simulate_mouse_move(
            gpui::point(px(220.), px(12.)),
            Some(MouseButton::Left),
            Modifiers::default(),
        );
        draw(cx);
        assert!(
            renders.get() > pressed,
            "the selection is drawn as the pointer moves"
        );
    }

    struct CopyCallbackTestView {
        handle: TextSelectionHandle,
    }

    impl Render for CopyCallbackTestView {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .child(TextSelectionLayer)
                .child(SelectableText::new("local", "alpha beta"))
                .child(SelectableText::with_handle(
                    "custom",
                    self.handle.clone(),
                    "gamma",
                ))
        }
    }

    #[gpui::test]
    fn paint_does_not_resolve_window_selected_text(cx: &mut TestAppContext) {
        let copies = Rc::new(Cell::new(0));
        let handle = cx.update(|cx| {
            let handle = TextSelectionHandle::new("gamma", cx);
            let copies = copies.clone();
            handle.copy_with(
                move |_| {
                    copies.set(copies.get() + 1);
                    "gamma".into()
                },
                cx,
            );
            handle.set_local_selection(true, cx);
            handle
        });
        let (_, cx) = cx.add_window_view(|_, _| CopyCallbackTestView { handle });
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        copies.set(0);

        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });

        assert_eq!(copies.get(), 0);
    }

    #[test]
    fn wrapped_selection_paints_full_width_middle_lines() {
        let bounds = Bounds::new(point(px(10.), px(20.)), size(px(100.), px(100.)));
        let quads = super::selection_quad_bounds(
            point(px(40.), px(20.)),
            point(px(30.), px(80.)),
            bounds,
            px(20.),
        );

        assert_eq!(
            quads,
            vec![
                Bounds::from_corners(point(px(40.), px(20.)), point(px(110.), px(40.))),
                Bounds::from_corners(point(px(10.), px(40.)), point(px(110.), px(80.))),
                Bounds::from_corners(point(px(10.), px(80.)), point(px(30.), px(100.))),
            ]
        );
    }

    #[test]
    fn right_to_left_selection_covers_the_letters_where_they_are_drawn() {
        const CELL: gpui::Pixels = px(10.);

        struct TextTestView {
            text: &'static str,
            cells: f32,
            layout: Rc<RefCell<TextLayout>>,
        }

        impl Render for TextTestView {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let text = StyledText::new(self.text);
                self.layout.replace(text.layout().clone());
                div()
                    .w(CELL * self.cells)
                    .font_family(MONO)
                    .text_size(CELL)
                    .child(text)
            }
        }

        let selected = |text: &'static str, cells: f32, range: std::ops::Range<usize>| {
            let fonts = Arc::new(WideMonoTextSystem);
            let mut cx =
                TestAppContext::build_with_text_system(TestDispatcher::new(0), None, fonts);
            let layout = Rc::new(RefCell::new(TextLayout::default()));
            let (_, cx) = cx.add_window_view({
                let layout = layout.clone();
                move |_, _| TextTestView {
                    text,
                    cells,
                    layout,
                }
            });
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let layout = layout.borrow();
            let origin = layout.bounds().origin;
            super::selection_quads(&layout, range)
                .into_iter()
                .map(|quad| {
                    let row = (quad.top() - origin.y) / layout.line_height();
                    let left = (quad.left() - origin.x) / CELL;
                    let right = (quad.right() - origin.x) / CELL;
                    (row, left, right)
                })
                .collect::<Vec<_>>()
        };

        assert_eq!(selected("سلام", 30., 0..4), [(0., 2., 4.)]);
        assert_eq!(
            selected("{b}سلام", 30., 2..5),
            [(0., 2., 3.), (0., 6., 7.)],
            "both directions"
        );
        assert_eq!(
            selected("سلامسلامسلام", 8., 4..20),
            [(0., 0., 6.), (1., 2., 4.)],
            "wrapped rows"
        );
        assert_eq!(
            selected("ab\nسلام", 30., 1..7),
            [(0., 1., 30.), (1., 2., 4.)],
            "a left-to-right line before it"
        );
    }

    /// A selectable line, and under it a control that acts on the selection,
    /// drawn by a view of its own: cached when `cached`.
    struct ControlTestView {
        control: gpui::Entity<ControlView>,
        cached: bool,
    }

    struct ControlView {
        renders: Rc<Cell<usize>>,
    }

    impl Render for ControlView {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            use crate::ElementExt as _;
            self.renders.set(self.renders.get() + 1);
            div().w(px(60.)).h(px(20.)).keep_text_selection("control")
        }
    }

    impl Render for ControlTestView {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let control = gpui::AnyView::from(self.control.clone());
            let control = if self.cached {
                control
                    .cached(gpui::StyleRefinement::default().w(px(60.)).h(px(20.)))
                    .into_any_element()
            } else {
                control.into_any_element()
            };
            div()
                .size_full()
                .child(TextSelectionLayer)
                .child(
                    div()
                        .w(px(240.))
                        .h(px(32.))
                        .child(SelectableText::new("local", "alpha beta")),
                )
                .child(control)
        }
    }

    fn press(position: gpui::Point<gpui::Pixels>, cx: &mut gpui::VisualTestContext) {
        cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
    }

    fn select_line(cx: &mut gpui::VisualTestContext) {
        cx.simulate_mouse_down(
            point(px(1.), px(12.)),
            MouseButton::Left,
            Modifiers::default(),
        );
        cx.simulate_mouse_move(
            point(px(220.), px(12.)),
            Some(MouseButton::Left),
            Modifiers::default(),
        );
        cx.simulate_mouse_up(
            point(px(220.), px(12.)),
            MouseButton::Left,
            Modifiers::default(),
        );
        cx.update(|window, cx| {
            let _ = window.draw(cx);
            assert_eq!(TextSelection::selected_text(window, cx), "alpha beta");
        });
    }

    fn selected(cx: &mut gpui::VisualTestContext) -> String {
        cx.update(|window, cx| {
            let _ = window.draw(cx);
            TextSelection::selected_text(window, cx)
        })
    }

    #[gpui::test]
    fn a_press_on_an_element_marked_keep_text_selection_keeps_it(cx: &mut TestAppContext) {
        for cached in [false, true] {
            let renders = Rc::new(Cell::new(0));
            let (view, cx) = cx.add_window_view(|_, cx| ControlTestView {
                control: cx.new(|_| ControlView {
                    renders: renders.clone(),
                }),
                cached,
            });
            cx.update(|window, cx| {
                let _ = window.draw(cx);
            });
            select_line(cx);
            // drawn again: a cached control is replayed, not drawn
            let drawn = renders.get();
            view.update(cx, |_, cx| cx.notify());
            assert_eq!(selected(cx), "alpha beta");
            assert_eq!(renders.get() == drawn, cached);

            press(point(px(30.), px(42.)), cx);
            assert_eq!(selected(cx), "alpha beta", "cached: {cached}");
            // beside the control, the press clears it as before
            press(point(px(120.), px(42.)), cx);
            assert_eq!(selected(cx), "", "cached: {cached}");
        }
    }
}
