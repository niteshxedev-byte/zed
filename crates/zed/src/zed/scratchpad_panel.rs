use editor::{Editor, EditorEvent};
use gpui::{
    Action, AsyncWindowContext, Context, Entity, EventEmitter, FocusHandle, Focusable,
    IntoElement, ParentElement, Pixels, Render, Styled, Subscription, Task, WeakEntity, Window,
    actions, div, px,
};
use std::path::PathBuf;
use ui::{Button, ButtonStyle, IconName, Label, LabelSize, prelude::*};
use workspace::{
    Workspace,
    dock::{DockPosition, Panel, PanelEvent},
};

actions!(scratchpad_panel, [ToggleFocus]);

const PANEL_KEY: &str = "ScratchpadPanel";

pub struct ScratchpadPanel {
    focus_handle: FocusHandle,
    editor: Entity<Editor>,
    _editor_subscription: Subscription,
    position: DockPosition,
    width: Pixels,
}

fn scratchpad_path() -> PathBuf {
    paths::config_dir().join("scratchpad.md")
}

fn load_notes() -> String {
    std::fs::read_to_string(scratchpad_path()).unwrap_or_default()
}

fn save_notes(text: &str) {
    let path = scratchpad_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, text);
}

impl ScratchpadPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let initial = load_notes();
        let editor = cx.new(|cx| {
            let mut editor = Editor::multi_line(window, cx);
            editor.set_placeholder_text("Quick notes (auto-saved)…", window, cx);
            if !initial.is_empty() {
                editor.set_text(initial, window, cx);
            }
            editor
        });

        let subscription = cx.subscribe(&editor, |_, editor, event, cx| {
            if matches!(event, EditorEvent::BufferEdited) {
                let text = editor.read(cx).text(cx);
                save_notes(&text);
            }
        });

        Self {
            focus_handle: cx.focus_handle(),
            editor,
            _editor_subscription: subscription,
            position: DockPosition::Right,
            width: px(300.),
        }
    }

    pub fn load(
        workspace: WeakEntity<Workspace>,
        cx: AsyncWindowContext,
    ) -> Task<anyhow::Result<Entity<Self>>> {
        cx.spawn(async move |cx| {
            workspace.update_in(cx, |_, window, cx| cx.new(|cx| Self::new(window, cx)))
        })
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| {
            editor.set_text("", window, cx);
        });
        save_notes("");
        cx.notify();
    }
}

impl Focusable for ScratchpadPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<PanelEvent> for ScratchpadPanel {}

impl Panel for ScratchpadPanel {
    fn persistent_name() -> &'static str {
        "Scratchpad"
    }

    fn panel_key() -> &'static str {
        PANEL_KEY
    }

    fn activation_focus_handle(&self, cx: &App) -> FocusHandle {
        self.editor.focus_handle(cx)
    }

    fn position(&self, _window: &Window, _cx: &App) -> DockPosition {
        self.position
    }

    fn position_is_valid(&self, position: DockPosition) -> bool {
        matches!(position, DockPosition::Left | DockPosition::Right)
    }

    fn set_position(&mut self, position: DockPosition, _window: &mut Window, cx: &mut Context<Self>) {
        if self.position_is_valid(position) {
            self.position = position;
            cx.notify();
        }
    }

    fn default_size(&self, _window: &Window, _cx: &App) -> Pixels {
        self.width
    }

    fn icon(&self, _window: &Window, _cx: &App) -> Option<IconName> {
        Some(IconName::FileTextOutlined)
    }

    fn icon_tooltip(&self, _window: &Window, _cx: &App) -> Option<&'static str> {
        Some("Scratchpad")
    }

    fn toggle_action(&self) -> Box<dyn Action> {
        Box::new(ToggleFocus)
    }

    fn activation_priority(&self) -> u32 {
        10
    }
}

impl Render for ScratchpadPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();

        v_flex()
            .id("scratchpad-panel")
            .track_focus(&self.focus_handle)
            .size_full()
            .bg(colors.panel_background)
            .child(
                h_flex()
                    .px_3()
                    .py_2()
                    .justify_between()
                    .border_b_1()
                    .border_color(colors.border_variant)
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Label::new("Scratchpad").size(LabelSize::Small))
                            .child(
                                Label::new("auto-saved")
                                    .size(LabelSize::XSmall)
                                    .color(Color::Muted),
                            ),
                    )
                    .child(
                        Button::new("scratchpad-clear", "Clear")
                            .label_size(LabelSize::XSmall)
                            .style(ButtonStyle::Subtle)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.clear(window, cx);
                            })),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .p_2()
                    .child(
                        div()
                            .size_full()
                            .p_1p5()
                            .rounded_sm()
                            .bg(colors.editor_background)
                            .border_1()
                            .border_color(colors.border_variant)
                            .child(self.editor.clone()),
                    ),
            )
    }
}
