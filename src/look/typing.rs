//! Typing on a phone: bringing the keyboard, and hearing its Return.

use std::ops::Range;
use std::rc::Rc;

use gpui::*;
use gpui_kit::component::input::InputState;

pub type OnReturn = Rc<dyn Fn(&mut Window, &mut App)>;

/// Type in this one from now on.
pub fn focus(field: &Entity<InputState>, window: &mut Window, cx: &mut App) {
    field.update(cx, |field, cx| field.focus(window, cx));
    // It may have been put away with the focus left where it was.
    window.request_virtual_keyboard();
}

/// Draws nothing. The iPhone's keyboard types a line break for Return, and a
/// field of one line drops those without telling anyone. So what is typed
/// comes through here on its way to the field: the last to be named while the
/// window is drawn is the one the system talks to, and this comes after it.
pub fn listen_for_return(field: &Entity<InputState>, focus: FocusHandle, on_return: OnReturn) -> impl IntoElement {
    let field = field.clone();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let typed = Typed { field: ElementInputHandler::new(bounds, field), on_return };
            window.handle_input(&focus, typed, cx);
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

struct Typed {
    field: ElementInputHandler<InputState>,
    on_return: OnReturn,
}

/// Everything but Return is the field's own business.
impl InputHandler for Typed {
    fn replace_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, window: &mut Window, cx: &mut App) {
        if matches!(text, "\n" | "\r" | "\r\n") {
            let on_return = self.on_return.clone();
            // The system waits for this to be over.
            window.defer(cx, move |window, cx| on_return(window, cx));
        } else {
            self.field.replace_text_in_range(range, text, window, cx);
        }
    }

    fn selected_text_range(&mut self, ignore_disabled: bool, window: &mut Window, cx: &mut App) -> Option<UTF16Selection> {
        self.field.selected_text_range(ignore_disabled, window, cx)
    }

    fn marked_text_range(&mut self, window: &mut Window, cx: &mut App) -> Option<Range<usize>> {
        self.field.marked_text_range(window, cx)
    }

    fn text_for_range(&mut self, range: Range<usize>, adjusted: &mut Option<Range<usize>>, window: &mut Window, cx: &mut App) -> Option<String> {
        self.field.text_for_range(range, adjusted, window, cx)
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.field.replace_and_mark_text_in_range(range, text, selected, window, cx);
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut App) {
        self.field.unmark_text(window, cx);
    }

    fn paste(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut App) {
        self.field.paste(item, window, cx);
    }

    fn bounds_for_range(&mut self, range: Range<usize>, window: &mut Window, cx: &mut App) -> Option<Bounds<Pixels>> {
        self.field.bounds_for_range(range, window, cx)
    }

    fn selection_bounds_for_range(&mut self, range: Range<usize>, window: &mut Window, cx: &mut App) -> Vec<Bounds<Pixels>> {
        self.field.selection_bounds_for_range(range, window, cx)
    }

    fn character_index_for_point(&mut self, point: Point<Pixels>, window: &mut Window, cx: &mut App) -> Option<usize> {
        self.field.character_index_for_point(point, window, cx)
    }

    fn set_selected_text_range(&mut self, range: Range<usize>, window: &mut Window, cx: &mut App) {
        self.field.set_selected_text_range(range, window, cx);
    }

    fn element_bounds(&mut self, window: &mut Window, cx: &mut App) -> Option<Bounds<Pixels>> {
        self.field.element_bounds(window, cx)
    }

    fn text_length_utf16(&mut self, window: &mut Window, cx: &mut App) -> Option<usize> {
        self.field.text_length_utf16(window, cx)
    }

    fn accepts_text_input(&mut self, window: &mut Window, cx: &mut App) -> bool {
        self.field.accepts_text_input(window, cx)
    }

    fn text_input_editable_range(&mut self, window: &mut Window, cx: &mut App) -> Option<Range<usize>> {
        self.field.text_input_editable_range(window, cx)
    }

    fn prefers_ime_for_printable_keys(&mut self, window: &mut Window, cx: &mut App) -> bool {
        self.field.prefers_ime_for_printable_keys(window, cx)
    }

    fn text_input_configuration(&mut self, window: &mut Window, cx: &mut App) -> TextInputConfiguration {
        self.field.text_input_configuration(window, cx)
    }
}
