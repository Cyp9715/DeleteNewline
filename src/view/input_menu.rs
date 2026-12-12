use super::*;
use gpui_base::input::{InputBaseState, InputModeKind};
use gpui_component::{
    input::{self, RopeExt},
    menu::PopupMenu,
};

// Keep our localized text menu and use the component's input
// actions so undo, clipboard handling and keyboard bindings stay the same.
pub(crate) struct InputMenu {
    position: Point<Pixels>,
    menu: Entity<PopupMenu>,
    _dismiss: Subscription,
}

impl InputMenu {
    pub(super) fn view(&self) -> impl IntoElement {
        deferred(
            anchored()
                .position(self.position)
                .snap_to_window_with_margin(px(8.))
                .child(self.menu.clone()),
        )
    }
}

pub(super) fn text_field<M: InputModeKind>(
    field: &Entity<InputBaseState<M>>,
    read_only: bool,
    cx: &mut Cx,
    input: impl IntoElement,
) -> Div {
    let field = field.clone();
    div()
        .w_full()
        .child(input)
        .capture_any_mouse_down(cx.listener(move |editor, event: &MouseDownEvent, w, cx| {
            if event.button != MouseButton::Right || cx.has_active_drag() {
                return;
            }
            cx.stop_propagation();
            w.prevent_default();
            let position = event.position;
            let selected = field.update(cx, |state, cx| {
                let selection = state
                    .selected_text_range(false, w, cx)
                    .map(|v| v.range)
                    .unwrap_or_default();
                if let Some(index) = state.character_index_for_point(position, w, cx)
                    && !selection.contains(&index)
                {
                    let text = state.text();
                    let pos = text.offset_to_position(text.offset_utf16_to_offset(index));
                    state.set_cursor_position(pos, w, cx);
                    return false;
                }
                !selection.is_empty()
            });
            let focus = field.focus_handle(cx);
            let paste = !read_only && cx.read_from_clipboard().is_some();
            let menu = PopupMenu::build(w, cx, |menu, _, _| {
                menu.action_context(focus)
                    .menu_with_enable(
                        editor.l("Cut", "잘라내기"),
                        Box::new(input::Cut),
                        !read_only && selected,
                    )
                    .menu_with_enable(editor.l("Copy", "복사"), Box::new(input::Copy), selected)
                    .menu_with_enable(editor.l("Paste", "붙여넣기"), Box::new(input::Paste), paste)
                    .separator()
                    .menu(
                        editor.l("Select All", "모두 선택"),
                        Box::new(input::SelectAll),
                    )
            });
            let dismiss = cx.subscribe(&menu, |s, _, _: &DismissEvent, cx| {
                s.input_menu = None;
                cx.notify();
            });
            w.focus(&menu.focus_handle(cx), cx);
            editor.input_menu = Some(InputMenu {
                position,
                menu,
                _dismiss: dismiss,
            });
            cx.notify();
        }))
}
