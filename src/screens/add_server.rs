//! Signing in to a server, and the text field that this app's forms are made of.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::{Input, InputContentType, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use symphh_engine::sources::ServerKind;

use super::{Hub, Page, Slide};
use crate::look::material::{Material as _, Palette};
use crate::session::plainly;
use crate::look::parts::{self, SIDE};

const ADDRESS: usize = 0;
const NAME: usize = 1;
const PASSWORD: usize = 2;
/// What the fields are called, in the order of the page.
const LABELS: [&str; 3] = ["Address", "Name", "Password"];

pub struct AddServer {
    hub: Hub,
    kind: ServerKind,
    fields: [Entity<InputState>; 3],
    hidden: bool,
    /// What the session says of a failed sign-in is about a try made here.
    /// It keeps the last one, which may be from another time.
    tried: bool,
    /// The fields that were empty when it was to connect.
    missing: Vec<usize>,
    scroll: ScrollHandle,
    /// The field with the focus and the keyboard's height when the page was
    /// last scrolled to that field.
    cleared: (Option<usize>, Pixels),
    _typing: Vec<Subscription>,
}

impl AddServer {
    pub fn new(hub: Hub, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // A field neither corrects nor capitalises unless it is asked to,
        // which is what all three of these need.
        let mut field = |placeholder: &'static str, hidden: bool, key: TextInputAction| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).masked(hidden).input_action(key))
        };
        let fields = [
            field("https://music.example.net", false, TextInputAction::Next),
            field("", false, TextInputAction::Next),
            field("", true, TextInputAction::Go),
        ];
        let typing = fields
            .iter()
            .enumerate()
            .map(|(n, field)| {
                cx.subscribe_in(field, window, move |this, _, event: &InputEvent, window, cx| match event {
                    // What was wrong is being put right.
                    InputEvent::Change => {
                        this.tried = false;
                        this.missing.clear();
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => this.go_on(n, window, cx),
                    _ => {}
                })
            })
            .collect();
        // One begun here before, by someone who left the page and came back.
        let tried = hub.session.read(cx).connecting;
        Self {
            hub,
            kind: ServerKind::Subsonic,
            fields,
            hidden: true,
            tried,
            missing: Vec::new(),
            scroll: ScrollHandle::new(),
            cleared: (None, px(0.)),
            _typing: typing,
        }
    }

    /// Return was pressed in a field.
    fn go_on(&mut self, from: usize, window: &mut Window, cx: &mut Context<Self>) {
        match self.fields.get(from + 1) {
            Some(next) => focus(next, window, cx),
            None => self.connect(window, cx),
        }
    }

    fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hub.session.read(cx).connecting {
            return;
        }
        let [address, name, password] = self.fields.each_ref().map(|field| field.read(cx).value().to_string());
        let address = full_address(&address);
        self.missing = lacking([&address, &name, &password]);
        cx.notify();
        if let Some(&first) = self.missing.first() {
            focus(&self.fields[first], window, cx);
            return;
        }
        // Shown as it is asked for.
        self.fields[ADDRESS].update(cx, |field, cx| {
            if field.value() != address {
                field.set_value(address.clone(), window, cx);
            }
        });
        self.tried = true;
        window.blur(cx);
        let (hub, window) = (self.hub.clone(), window.window_handle());
        let done = move |cx: &mut Context<crate::session::Session>| {
            // The session is in the middle of something here, and the shell
            // looks at it.
            cx.defer(move |cx| {
                window.update(cx, |_, window, cx| leave(&hub, window, cx)).ok();
            });
        };
        let kind = self.kind;
        self.hub.session.update(cx, |session, cx| session.connect(kind, (address, name, password), done, cx));
    }

    /// What to say went wrong, and the fields it is about.
    fn wrong(&self, cx: &App) -> Option<(Vec<usize>, SharedString)> {
        if !self.missing.is_empty() {
            return Some((self.missing.clone(), said_missing(&self.missing).into()));
        }
        let error = self.hub.session.read(cx).connect_error.clone().filter(|_| self.tried)?;
        Some((blamed(&error).to_vec(), plainly(&error).into()))
    }

    /// Scroll the field that is typed in clear of the keyboard, once for each
    /// time either changes: the person may scroll elsewhere in between. After
    /// the last field comes the button, which is then the next thing wanted.
    fn keep_clear(&mut self, places: [usize; 3], window: &Window, cx: &App) {
        let focused = self.fields.iter().position(|field| field.focus_handle(cx).is_focused(window));
        let now = (focused, parts::keyboard(window));
        if self.cleared == now {
            return;
        }
        self.cleared = now;
        match focused {
            Some(PASSWORD) => self.scroll.scroll_to_bottom(),
            Some(field) => self.scroll.scroll_to_item(places[field]),
            None => {}
        }
    }
}

impl Render for AddServer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Lives for as long as the page is drawn. With it goes the password,
        // also when the page waits behind another tab.
        window.use_keyed_state("shown", cx, |window, cx| {
            cx.on_release_in(window, |shown: &mut Shown, window, cx| {
                shown.0.update(cx, |password, cx| password.set_value("", window, cx));
            })
            .detach();
            Shown(self.fields[PASSWORD].clone())
        });

        let p = cx.m3();
        let connecting = self.hub.session.read(cx).connecting;
        let wrong = self.wrong(cx);
        let is_wrong = |field: usize| wrong.as_ref().is_some_and(|(fields, _)| fields.contains(&field));
        let this = cx.weak_entity();
        let on_return = |field: usize| -> OnReturn {
            let this = this.clone();
            Rc::new(move |window, cx| {
                this.update(cx, |this, cx| this.go_on(field, window, cx)).ok();
            })
        };
        let draw = |field: usize, content: InputContentType, right: Option<AnyElement>| {
            Field {
                label: LABELS[field],
                state: &self.fields[field],
                content: Some(content),
                dots: field == PASSWORD && self.hidden,
                wrong: is_wrong(field),
                still: connecting,
                right,
                on_return: on_return(field),
            }
            .draw(p, window, cx)
            .mt(px(10.))
            .into_any_element()
        };
        let note = |text: &'static str| parts::quiet(text, p).mx(px(4.)).line_height(relative(1.5));

        let eye = parts::icon_button("eye", if self.hidden { Lucide::Eye } else { Lucide::EyeOff }, p.on_surface_variant, p)
            // The field keeps the focus, or the keyboard would go.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.hidden = !this.hidden;
                let hidden = this.hidden;
                this.fields[PASSWORD].update(cx, |field, cx| field.set_masked(hidden, window, cx));
                cx.notify();
            }));
        let switcher = {
            let this = this.clone();
            let chosen = if self.kind == ServerKind::Subsonic { 0 } else { 1 };
            parts::switcher("server-kind", &["Navidrome", "Jellyfin"], Some(chosen), p, move |picked, _, cx| {
                this.update(cx, |this, cx| {
                    if this.hub.session.read(cx).connecting {
                        return;
                    }
                    this.kind = if picked == 0 { ServerKind::Subsonic } else { ServerKind::Jellyfin };
                    this.tried = false;
                    cx.notify();
                })
                .ok();
            })
        };
        let about = match self.kind {
            ServerKind::Subsonic => "Navidrome is for any other Subsonic server too.",
            ServerKind::Jellyfin => "Sign in with your name and password there.",
        };
        // Said where it is typed, since it is about what is typed next.
        let open = self.fields[ADDRESS].read(cx).value().trim().to_lowercase().starts_with("http://");

        let mut parts_of_it = vec![switcher.into_any_element(), note(about).mt(px(8.)).into_any_element()];
        let mut places = [0; 3];
        places[ADDRESS] = parts_of_it.len();
        parts_of_it.push(draw(ADDRESS, InputContentType::Url, None));
        if open {
            let warning = "With http:// your sign-in is sent unencrypted. Use it only on a network you trust.";
            parts_of_it.push(note(warning).mt(px(8.)).into_any_element());
        }
        places[NAME] = parts_of_it.len();
        parts_of_it.push(draw(NAME, InputContentType::Username, None));
        places[PASSWORD] = parts_of_it.len();
        parts_of_it.push(draw(PASSWORD, InputContentType::Password, Some(eye.into_any_element())));
        if let Some((_, text)) = &wrong {
            parts_of_it.push(
                h_flex()
                    .mt(px(12.))
                    .mx(px(4.))
                    .gap_2()
                    .items_start()
                    .text_size(px(13.5))
                    .line_height(relative(1.4))
                    .text_color(p.error)
                    .child(parts::icon(Lucide::CircleAlert, 17., p.error).flex_none().mt(px(1.)))
                    .child(div().flex_1().min_w_0().child(text.clone()))
                    .into_any_element(),
            );
        }
        parts_of_it.push(note("The password is used once and never saved.").mt(px(12.)).mb(px(14.)).into_any_element());
        parts_of_it.push(
            h_flex()
                .child(
                    parts::pill("connect", None, if connecting { "Connecting…" } else { "Connect" }, true, p)
                        .when(connecting, |button| button.opacity(0.6))
                        .on_click(cx.listener(|this, _, window, cx| this.connect(window, cx))),
                )
                .into_any_element(),
        );
        self.keep_clear(places, window, cx);

        v_flex().size_full().child(parts::page_bar(&self.hub, Some("Add server".into()), None, cx)).child(
            div()
                .id("add-server")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .restrict_scroll_to_axis()
                .track_scroll(&self.scroll)
                .px(SIDE)
                .pt(px(8.))
                .pb(px(16.) + self.hub.room_for_player(window, cx))
                .children(parts_of_it),
        )
    }
}

/// Holds the password's field for as long as the page is on the screen.
struct Shown(Entity<InputState>);

/// It worked: away with the page, back to where the person came from. They
/// may have gone on meanwhile, to another tab or into the player, so it is
/// looked for and not taken to be the one on top.
fn leave(hub: &Hub, window: &mut Window, cx: &mut App) {
    hub.shell
        .update(cx, |shell, cx| {
            let on_top = shell.opened().last().is_some_and(|top| top.page == Page::AddServer);
            for pages in &mut shell.pages {
                pages.retain(|opened| opened.page != Page::AddServer);
            }
            if on_top {
                window.blur(cx);
                shell.page = Slide::resting(1.);
            }
            cx.notify();
        })
        .ok();
}

/// Which fields are empty.
fn lacking(typed: [&str; 3]) -> Vec<usize> {
    (0..typed.len()).filter(|&field| typed[field].trim().is_empty()).collect()
}

/// "The name and password are missing."
fn said_missing(fields: &[usize]) -> String {
    let names: Vec<String> = fields.iter().map(|&field| LABELS[field].to_lowercase()).collect();
    match names.split_last() {
        Some((last, [])) => format!("The {last} is missing."),
        Some((last, others)) => format!("The {} and {last} are missing.", others.join(", ")),
        None => String::new(),
    }
}

/// The fields that a failed sign-in is about, going by what is said of it.
fn blamed(error: &str) -> &'static [usize] {
    if error.starts_with("Wrong username or password") {
        &[NAME, PASSWORD]
    } else if error.contains("already among your sources") {
        &[ADDRESS, NAME]
    } else if ["Could not reach", "Server address", "did not answer like"].iter().any(|about| error.contains(about)) {
        &[ADDRESS]
    } else {
        &[]
    }
}

/// The address with what has to stand before it. Left out, it is taken to be
/// `https://`: that is tiresome to type on a phone, and guessing it gives
/// nothing away. Plain http is only for those who say so.
fn full_address(typed: &str) -> String {
    let typed = typed.trim();
    match typed.split_once("://") {
        Some((scheme, rest)) => format!("{}://{rest}", scheme.to_lowercase()),
        None if typed.is_empty() => String::new(),
        None => format!("https://{typed}"),
    }
}

// ---- A field ------------------------------------------------------------

pub(super) type OnReturn = Rc<dyn Fn(&mut Window, &mut App)>;

/// A line to type in, with its name over it.
pub(super) struct Field<'a> {
    pub label: &'static str,
    pub state: &'a Entity<InputState>,
    /// What belongs in it, for the system.
    pub content: Option<InputContentType>,
    /// Its text shows as dots, which are drawn larger than letters.
    pub dots: bool,
    /// Drawn in the colour of an error.
    pub wrong: bool,
    /// Nothing can be typed for now.
    pub still: bool,
    pub right: Option<AnyElement>,
    /// The keyboard's Return was pressed. A computer's Enter key does not
    /// come here but as the field's `InputEvent::PressEnter`.
    pub on_return: OnReturn,
}

impl Field<'_> {
    pub fn draw(self, p: Palette, window: &Window, cx: &App) -> Stateful<Div> {
        let field = self.state.read(cx);
        let (focus_handle, dots) = (field.focus_handle(cx), self.dots && !field.value().is_empty());
        let focused = focus_handle.is_focused(window);
        let edge = match (self.wrong, focused) {
            (true, _) => p.error,
            (false, true) => p.primary,
            (false, false) => transparent_black(),
        };
        let (state, still) = (self.state.clone(), self.still);
        h_flex()
            .id(("field", self.state.entity_id()))
            .w_full()
            .h(px(56.))
            .pl(px(14.))
            .pr(px(6.))
            .gap_2()
            .rounded(px(16.))
            .border_2()
            .border_color(edge)
            .bg(p.surface_container_high)
            // Anywhere on it will do, and the focus stays where it is until
            // the finger is up, or the keyboard would go and come back.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(move |_, window, cx| {
                if !still {
                    focus(&state, window, cx);
                }
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(11.5))
                            .line_height(relative(1.3))
                            .text_color(if self.wrong || focused { edge } else { p.on_surface_variant })
                            .child(self.label),
                    )
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(px(21.))
                            .child({
                                let input = Input::new(self.state).appearance(false).readonly(self.still).p_0();
                                let input = Styled::h(input, px(21.)).text_size(px(if dots { 19. } else { 15. }));
                                input.when_some(self.content, |input, content| input.content_type(content))
                            })
                            .child(listen_for_return(self.state, focus_handle, self.on_return)),
                    ),
            )
            .children(self.right)
    }
}

/// Type in this one from now on.
pub(super) fn focus(field: &Entity<InputState>, window: &mut Window, cx: &mut App) {
    field.update(cx, |field, cx| field.focus(window, cx));
    // It may have been put away with the focus left where it was.
    window.request_virtual_keyboard();
}

/// Draws nothing. The iPhone's keyboard types a line break for Return, and a
/// field of one line drops those without telling anyone. So what is typed
/// comes through here on its way to the field: the last to be named while the
/// window is drawn is the one the system talks to, and this comes after it.
fn listen_for_return(field: &Entity<InputState>, focus: FocusHandle, on_return: OnReturn) -> impl IntoElement {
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

#[cfg(test)]
mod tests {
    // By name: all of GPUI would bring its own `test` along.
    use super::{ADDRESS, NAME, PASSWORD, blamed, full_address, lacking, said_missing};

    #[test]
    fn what_is_missing_is_named() {
        assert_eq!(lacking(["https://a", " ", ""]), [NAME, PASSWORD]);
        assert_eq!(lacking(["https://a", "mika", "pw"]), [0; 0]);
        assert_eq!(said_missing(&[PASSWORD]), "The password is missing.");
        assert_eq!(said_missing(&[NAME, PASSWORD]), "The name and password are missing.");
        assert_eq!(said_missing(&[ADDRESS, NAME, PASSWORD]), "The address, name and password are missing.");
    }

    #[test]
    fn an_address_gets_what_stands_before_it() {
        assert_eq!(full_address(" music.example.net "), "https://music.example.net");
        assert_eq!(full_address("Http://10.0.0.2:4533"), "http://10.0.0.2:4533", "plain http when it was typed");
        assert_eq!(full_address("https://a/B"), "https://a/B");
        assert_eq!(full_address("  "), "");
    }

    #[test]
    fn a_failure_points_at_the_fields_it_is_about() {
        assert_eq!(blamed("Wrong username or password."), [NAME, PASSWORD]);
        assert_eq!(blamed("Could not reach https://a: timed out"), [ADDRESS]);
        assert_eq!(blamed("The server did not answer like a Subsonic server. Check the address."), [ADDRESS]);
        assert_eq!(blamed("This server and name are already among your sources."), [ADDRESS, NAME]);
        assert_eq!(blamed("Server error: down for repairs"), [0; 0]);
    }
}
