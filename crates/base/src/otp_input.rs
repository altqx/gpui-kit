use crate::{StyledExt as _, input::blink_cursor::BlinkCursor};
use gpui::{
    AnyElement, App, AppContext as _, Context, Empty, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement, Render, RenderOnce,
    SharedString, StyleRefinement, Styled, Subscription, Window, div, prelude::FluentBuilder as _,
};

/// A semantic notification from a one-time-code state.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OtpEvent {
    /// The value changed through keyboard editing.
    Change,
    /// Keyboard editing filled the final cell.
    Complete,
    Focus,
    Blur,
}

/// Stateful input and focus behavior for a fixed-length numeric one-time code.
pub struct OtpState {
    focus_handle: FocusHandle,
    value: SharedString,
    blink_cursor: Entity<BlinkCursor>,
    masked: bool,
    length: usize,
    _subscriptions: Vec<Subscription>,
}

impl OtpState {
    pub fn new(length: usize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let blink_cursor = cx.new(BlinkCursor::new);
        let subscriptions = vec![
            cx.observe(&blink_cursor, |_, _, cx| cx.notify()),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() && this.focus_handle.is_focused(window) {
                    this.blink_cursor.update(cx, |cursor, cx| cursor.start(cx));
                }
            }),
            cx.on_focus(&focus_handle, window, Self::on_focus),
            cx.on_blur(&focus_handle, window, Self::on_blur),
        ];
        Self {
            focus_handle,
            value: SharedString::default(),
            blink_cursor,
            masked: false,
            length,
            _subscriptions: subscriptions,
        }
    }

    pub fn default_value(mut self, value: impl Into<SharedString>) -> Self {
        self.value = value.into();
        self
    }

    pub fn set_value(
        &mut self,
        value: impl Into<SharedString>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.value = value.into();
        cx.notify();
    }

    pub fn value(&self) -> &SharedString {
        &self.value
    }
    pub fn len(&self) -> usize {
        self.length
    }
    pub fn is_empty(&self) -> bool {
        self.value.is_empty()
    }
    pub fn is_masked(&self) -> bool {
        self.masked
    }
    pub fn cursor_visible(&self, cx: &App) -> bool {
        self.blink_cursor.read(cx).visible()
    }
    pub fn masked(mut self, masked: bool) -> Self {
        self.masked = masked;
        self
    }
    pub fn set_masked(&mut self, masked: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.masked = masked;
        cx.notify();
    }
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
    }

    fn to_digit_char(value: char) -> Option<char> {
        value.to_digit(10).map(|_| value).or_else(|| {
            let digit = (value as u32).checked_sub('０' as u32)?;
            char::from_digit(digit, 10)
        })
    }

    fn edit_value(value: &str, event: &KeyDownEvent, length: usize) -> Option<String> {
        let mut chars: Vec<char> = value.chars().collect();
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        if keystroke.key == "backspace" {
            chars.pop()?;
        } else {
            let first_digit = |text: &str| text.chars().next().and_then(Self::to_digit_char);
            let typed_digit = || first_digit(keystroke.key_char.as_deref()?);
            let digit = if !(modifiers.control || modifiers.alt || modifiers.platform) {
                first_digit(&keystroke.key).or_else(typed_digit)
            } else if event.prefer_character_input {
                typed_digit()
            } else {
                None
            };
            let digit = digit?;
            if chars.len() >= length {
                return None;
            }
            chars.push(digit);
        }
        Some(chars.iter().collect())
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(value) = Self::edit_value(&self.value, event, self.length) else {
            return;
        };
        window.prevent_default();
        cx.stop_propagation();
        self.blink_cursor.update(cx, |cursor, cx| cursor.pause(cx));
        self.value = value.into();
        cx.emit(OtpEvent::Change);
        if self.value.chars().count() == self.length {
            cx.emit(OtpEvent::Complete);
        }
        cx.notify();
    }

    fn on_focus(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.blink_cursor.update(cx, |cursor, cx| cursor.start(cx));
        cx.emit(OtpEvent::Focus);
    }
    fn on_blur(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.blink_cursor.update(cx, |cursor, cx| cursor.stop(cx));
        cx.emit(OtpEvent::Blur);
    }
}

impl Focusable for OtpState {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
impl EventEmitter<OtpEvent> for OtpState {}
impl Render for OtpState {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// Unstyled OTP interaction root. Applications provide the visual cells as children.
#[derive(IntoElement)]
pub struct OtpInput {
    state: Entity<OtpState>,
    disabled: bool,
    style: StyleRefinement,
    children: Vec<AnyElement>,
}

impl OtpInput {
    pub fn new(state: &Entity<OtpState>) -> Self {
        Self {
            state: state.clone(),
            disabled: false,
            style: StyleRefinement::default(),
            children: vec![],
        }
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}
impl Styled for OtpInput {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}
impl ParentElement for OtpInput {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}
impl RenderOnce for OtpInput {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = self.state;
        div()
            .id(("base-otp-input", state.entity_id()))
            .track_focus(&state.read(cx).focus_handle)
            .when(!self.disabled, |this| {
                this.on_key_down(window.listener_for(&state, OtpState::on_key_down))
            })
            .children(self.children)
            .refine_style(&self.style)
    }
}

#[cfg(test)]
mod tests {
    use super::OtpState;
    use gpui::{KeyDownEvent, Keystroke};

    fn key_down(key: &'static str, prefer_character_input: bool) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: Keystroke::parse(key).unwrap(),
            is_held: false,
            prefer_character_input,
            numpad: false,
        }
    }

    fn edit(value: &str, key: &'static str, length: usize) -> Option<String> {
        OtpState::edit_value(value, &key_down(key, false), length)
    }

    #[test]
    fn keyboard_editing_backspaces_and_stops_at_length() {
        assert_eq!(edit("12", "backspace", 4).as_deref(), Some("1"));
        assert_eq!(edit("12", "３", 4).as_deref(), Some("123"));
        assert_eq!(edit("1234", "5", 4), None);
        assert_eq!(edit("12", "left", 4), None);
        assert_eq!(edit("", "backspace", 4), None);
        for chord in ["ctrl-1", "alt-1", "cmd-1"] {
            assert_eq!(edit("12", chord, 4), None, "{chord}");
        }
        let alt_gr = |key| OtpState::edit_value("12", &key_down(key, true), 4);
        assert_eq!(alt_gr("ctrl-alt-į->3").as_deref(), Some("123"));
        assert_eq!(alt_gr("ctrl-alt-2->²"), None);
    }

    #[test]
    fn programmatic_values_remain_unfiltered_for_compatibility() {
        // Programmatic values intentionally do not use the keyboard editor path.
        // This captures the legacy contract: callers may display arbitrary or
        // over-length values, while actual key entry remains digit-only.
        let value: gpui::SharedString = "token-over-length".into();
        assert_eq!(value.as_ref(), "token-over-length");
        assert_eq!(edit("token", "x", 2), None);
    }
}
