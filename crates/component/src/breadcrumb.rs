use std::{panic::Location, rc::Rc};

use gpui::{
    App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, ParentElement, RenderOnce,
    Role, SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};

use crate::{
    ActiveTheme, Icon, IconName, StyledExt, ThemeStyled as _, h_flex, styled::is_focus_visible,
};
use gpui_base::{A11yDisabledExt as _, LayoutDirection, LogicalStyledExt as _};

/// A breadcrumb navigation element.
#[derive(IntoElement)]
pub struct Breadcrumb {
    id: ElementId,
    style: StyleRefinement,
    items: Vec<BreadcrumbItem>,
}

/// Item for the [`Breadcrumb`].
#[derive(IntoElement)]
pub struct BreadcrumbItem {
    id: ElementId,
    style: StyleRefinement,
    label: SharedString,
    on_click: Option<Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
    disabled: bool,
    is_last: bool,
}

impl BreadcrumbItem {
    /// Create a new BreadcrumbItem with the given id and label.
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            id: ElementId::Integer(0),
            style: StyleRefinement::default(),
            label: label.into(),
            on_click: None,
            disabled: false,
            is_last: false,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_click(
        mut self,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(on_click));
        self
    }

    fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    /// For internal use only.
    fn is_last(mut self, is_last: bool) -> Self {
        self.is_last = is_last;
        self
    }
}

impl Styled for BreadcrumbItem {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl From<&'static str> for BreadcrumbItem {
    fn from(value: &'static str) -> Self {
        Self::new(value)
    }
}

impl From<String> for BreadcrumbItem {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

impl From<SharedString> for BreadcrumbItem {
    fn from(value: SharedString) -> Self {
        Self::new(value)
    }
}

impl RenderOnce for BreadcrumbItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let is_link = self.on_click.is_some() && !self.disabled;
        let focus_handle = is_link.then(|| {
            window
                .use_keyed_state((self.id.clone(), "focus"), cx, |_, cx| cx.focus_handle())
                .read(cx)
                .clone()
        });

        div()
            .id(self.id)
            .role(if is_link { Role::Link } else { Role::ListItem })
            .aria_label(self.label.clone())
            .child(self.label)
            .text_color(cx.theme().muted_foreground)
            .when(self.is_last, |this| this.text_color(cx.theme().foreground))
            .when(self.disabled, |this| {
                this.text_color(cx.theme().muted_foreground)
            })
            .refine_style(&self.style)
            .when(!self.disabled, |this| {
                this.when_some(self.on_click, |this, on_click| {
                    this.cursor_pointer().on_click(move |event, window, cx| {
                        on_click(event, window, cx);
                    })
                })
            })
            .when_some(focus_handle, |this, focus_handle| {
                let focus_visible = is_focus_visible(&focus_handle, window);
                this.track_focus(&focus_handle.tab_index(0).tab_stop(true))
                    .on_any_mouse_down(|_, window, _| window.prevent_default())
                    .when(focus_visible, |this| this.focus_ring_style(window, cx))
            })
            .a11y_disabled(self.disabled)
    }
}

impl Breadcrumb {
    /// Create a new breadcrumb.
    #[track_caller]
    pub fn new() -> Self {
        Self {
            id: ElementId::CodeLocation(*Location::caller()),
            items: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    /// Add an [`BreadcrumbItem`] to the breadcrumb.
    pub fn child(mut self, item: impl Into<BreadcrumbItem>) -> Self {
        self.items.push(item.into());
        self
    }

    /// Add multiple [`BreadcrumbItem`] items to the breadcrumb.
    pub fn children(mut self, items: impl IntoIterator<Item = impl Into<BreadcrumbItem>>) -> Self {
        self.items.extend(items.into_iter().map(Into::into));
        self
    }
}

#[derive(IntoElement)]
struct BreadcrumbSeparator;
impl RenderOnce for BreadcrumbSeparator {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        // Points from an item to the next, toward the end edge.
        Icon::new(if LayoutDirection::global(cx).is_rtl() {
            IconName::ChevronLeft
        } else {
            IconName::ChevronRight
        })
        .text_color(cx.theme().muted_foreground)
        .size_3p5()
        .into_any_element()
    }
}

impl Styled for Breadcrumb {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Breadcrumb {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let items_count = self.items.len();

        let mut children = vec![];
        for (ix, item) in self.items.into_iter().enumerate() {
            let is_last = ix == items_count - 1;

            let item = item.id(ix);
            children.push(item.is_last(is_last).into_any_element());
            if !is_last {
                children.push(BreadcrumbSeparator.into_any_element());
            }
        }

        h_flex()
            // A breadcrumb is a navigation aid, so assistive technology
            // should reach it as a navigation landmark rather than an
            // anonymous row of links and list items. A role needs a stateful
            // element, so give the row an id as well.
            .id(self.id)
            .role(Role::Navigation)
            .flex_row_dir(cx)
            .gap_1p5()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .refine_style(&self.style)
            .children(children)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Element as _;

    struct Probe {
        nodes: std::rc::Rc<std::cell::RefCell<Vec<(bool, gpui::accesskit::Node)>>>,
    }

    impl gpui::Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            let nodes = self.nodes.clone();
            gpui::canvas(
                move |_, window, cx| {
                    let mut nodes = nodes.borrow_mut();
                    nodes.clear();
                    for disabled in [false, true] {
                        let element = BreadcrumbItem::new("Crumb")
                            .disabled(disabled)
                            .render(window, cx)
                            .into_element();
                        let mut node = gpui::accesskit::Node::new(Role::Unknown);
                        element.write_a11y_info(&mut node);
                        nodes.push((disabled, node));
                    }
                },
                |_, _, _, _| {},
            )
        }
    }

    #[gpui::test]
    fn a_disabled_breadcrumb_item_marks_its_node_disabled(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| crate::init(cx));
        let nodes = std::rc::Rc::default();
        let (_, cx) = cx.add_window_view({
            let nodes = std::rc::Rc::clone(&nodes);
            move |_, _| Probe { nodes }
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));

        let nodes = nodes.borrow();
        assert_eq!(nodes.len(), 2);
        for (disabled, node) in nodes.iter() {
            assert_eq!(node.is_disabled(), *disabled, "disabled {disabled}");
        }
    }

    #[gpui::test]
    fn a_clickable_breadcrumb_item_activates_from_the_keyboard(cx: &mut gpui::TestAppContext) {
        use std::cell::Cell;

        struct Harness(Rc<Cell<usize>>);

        impl gpui::Render for Harness {
            fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
                let clicks = self.0.clone();
                div().tab_group().child(
                    Breadcrumb::new().child(BreadcrumbItem::new("Home")).child(
                        BreadcrumbItem::new("Documents")
                            .on_click(move |_, _, _| clicks.set(clicks.get() + 1)),
                    ),
                )
            }
        }

        cx.update(crate::init);
        let clicks = Rc::new(Cell::new(0));
        let (_, cx) = cx.add_window_view({
            let clicks = clicks.clone();
            move |_, _| Harness(clicks)
        });
        cx.update(crate::test_redraw);
        cx.update(|window, cx| window.focus_next(cx));
        cx.update(crate::test_redraw);
        cx.simulate_keystrokes("enter");
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse("enter").unwrap(),
        });

        assert_eq!(clicks.get(), 1);
    }

    #[gpui::test]
    fn a_breadcrumb_is_a_navigation_landmark(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| crate::init(cx));
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            let element = Breadcrumb::new()
                .child("Home")
                .child("Documents")
                .render(window, cx)
                .into_element();

            assert_eq!(element.a11y_role(), Some(Role::Navigation));
        });
    }

    #[gpui::test]
    fn a_breadcrumb_item_exposes_its_label(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| crate::init(cx));
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            let mut node = gpui::accesskit::Node::new(Role::Unknown);
            BreadcrumbItem::new("Documents")
                .render(window, cx)
                .into_element()
                .write_a11y_info(&mut node);

            assert_eq!(node.label(), Some("Documents"));
        });
    }
}
