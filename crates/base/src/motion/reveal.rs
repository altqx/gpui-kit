use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, Element, ElementId, GlobalElementId,
    InspectorElementId, LayoutId, Pixels, Style, Window, px, relative, size,
};

/// A measured, clipped vertical reveal driven by normalized progress.
pub struct MotionReveal {
    id: ElementId,
    progress: f32,
    child: AnyElement,
}

#[derive(Clone, Copy, Default)]
struct RevealState {
    height: Option<Pixels>,
}

impl MotionReveal {
    pub fn new(id: impl Into<ElementId>, progress: f32, child: AnyElement) -> Self {
        Self {
            id: id.into(),
            progress: progress.clamp(0.0, 1.0),
            child,
        }
    }
}

impl Element for MotionReveal {
    type RequestLayoutState = Option<LayoutId>;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let height = window.with_element_state(
            global_id.expect("MotionReveal must have an id"),
            |state: Option<RevealState>, _| {
                let state = state.unwrap_or_default();
                (state.height, state)
            },
        );
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        let mut in_flow_child = None;
        match height {
            None if self.progress == 1.0 => {
                in_flow_child = Some(self.child.request_layout(window, cx));
            }
            None => style.size.height = px(0.0).into(),
            Some(height) => style.size.height = (height * self.progress).into(),
        }
        (
            window.request_layout(style, in_flow_child, cx),
            in_flow_child,
        )
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        in_flow_child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let measured = match in_flow_child {
            Some(child) => window.layout_bounds(*child).size,
            None => self.child.layout_as_root(
                size(
                    AvailableSpace::Definite(bounds.size.width),
                    AvailableSpace::MinContent,
                ),
                window,
                cx,
            ),
        };
        let changed = window.with_element_state(
            global_id.expect("MotionReveal must have an id"),
            |state: Option<RevealState>, _| {
                let mut state = state.unwrap_or_default();
                let changed = state.height != Some(measured.height);
                state.height = Some(measured.height);
                (changed, state)
            },
        );
        if changed {
            window.request_animation_frame();
        }
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if in_flow_child.is_some() {
                self.child.prepaint(window, cx);
            } else {
                self.child.prepaint_at(bounds.origin, window, cx);
            }
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            self.child.paint(window, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, canvas, div};

    use super::*;

    struct OpenReveal {
        followers: Rc<RefCell<Vec<Pixels>>>,
    }

    impl Render for OpenReveal {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let followers = self.followers.clone();
            div()
                .w(px(100.))
                .child(MotionReveal::new(
                    "reveal",
                    1.0,
                    div().h(px(60.)).into_any_element(),
                ))
                .child(
                    canvas(
                        move |bounds, _, _| followers.borrow_mut().push(bounds.origin.y),
                        |_, _, _, _| {},
                    )
                    .size(px(10.)),
                )
        }
    }

    #[gpui::test]
    fn an_open_reveal_has_its_full_height_from_the_first_frame(cx: &mut gpui::TestAppContext) {
        let followers = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = cx.add_window_view({
            let followers = followers.clone();
            move |_, _| OpenReveal { followers }
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));

        assert!(!followers.borrow().is_empty());
        assert!(followers.borrow().iter().all(|y| *y == px(60.)));
    }
}
