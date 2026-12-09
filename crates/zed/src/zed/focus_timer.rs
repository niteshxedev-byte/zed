use gpui::{Context, IntoElement, MouseButton, ParentElement, Render, Task, Window, div};
use std::time::Duration;
use ui::{ButtonLike, Icon, IconName, IconSize, Label, LabelSize, Tooltip, prelude::*};
use workspace::{HideStatusItem, ItemHandle, StatusItemView};

const FOCUS_SECONDS: u32 = 25 * 60;
const BREAK_SECONDS: u32 = 5 * 60;

#[derive(Clone, Copy, PartialEq, Eq)]
enum TimerMode {
    Focus,
    Break,
}

impl TimerMode {
    fn duration_secs(self) -> u32 {
        match self {
            Self::Focus => FOCUS_SECONDS,
            Self::Break => BREAK_SECONDS,
        }
    }

    fn toggle(self) -> Self {
        match self {
            Self::Focus => Self::Break,
            Self::Break => Self::Focus,
        }
    }
}

pub struct FocusTimer {
    mode: TimerMode,
    remaining_secs: u32,
    running: bool,
    tick_task: Option<Task<()>>,
}

impl FocusTimer {
    pub fn new() -> Self {
        Self {
            mode: TimerMode::Focus,
            remaining_secs: FOCUS_SECONDS,
            running: false,
            tick_task: None,
        }
    }

    fn toggle_run(&mut self, cx: &mut Context<Self>) {
        if self.running {
            self.running = false;
            self.tick_task = None;
            cx.notify();
            return;
        }
        if self.remaining_secs == 0 {
            self.remaining_secs = self.mode.duration_secs();
        }
        self.running = true;
        self.spawn_ticker(cx);
        cx.notify();
    }

    fn reset_or_switch(&mut self, cx: &mut Context<Self>) {
        self.running = false;
        self.tick_task = None;
        if self.remaining_secs == self.mode.duration_secs() {
            self.mode = self.mode.toggle();
        }
        self.remaining_secs = self.mode.duration_secs();
        cx.notify();
    }

    fn spawn_ticker(&mut self, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |timer, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let keep_going = timer
                    .update(cx, |timer, cx| {
                        if !timer.running {
                            return false;
                        }
                        if timer.remaining_secs > 1 {
                            timer.remaining_secs -= 1;
                            cx.notify();
                            true
                        } else {
                            timer.running = false;
                            timer.mode = timer.mode.toggle();
                            timer.remaining_secs = timer.mode.duration_secs();
                            cx.notify();
                            false
                        }
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        });
        self.tick_task = Some(task);
    }
}

impl Render for FocusTimer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mins = self.remaining_secs / 60;
        let secs = self.remaining_secs % 60;
        let prefix = match self.mode {
            TimerMode::Focus => "Focus",
            TimerMode::Break => "Break",
        };
        let label = format!("{prefix} {mins:02}:{secs:02}");
        let color = if self.running {
            Color::Accent
        } else {
            Color::Muted
        };

        div()
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.reset_or_switch(cx);
                }),
            )
            .child(
                ButtonLike::new("status-focus-timer")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_run(cx);
                    }))
                    .tooltip(Tooltip::text(
                        "Focus Timer · Left-click: Start/Pause · Right-click: Reset / Switch Focus↔Break",
                    ))
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Icon::new(IconName::CountdownTimer)
                                    .size(IconSize::XSmall)
                                    .color(color),
                            )
                            .child(Label::new(label).size(LabelSize::Small).color(color)),
                    ),
            )
    }
}

impl StatusItemView for FocusTimer {
    fn set_active_pane_item(
        &mut self,
        _active_pane_item: Option<&dyn ItemHandle>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
    }

    fn hide_setting(&self, _: &App) -> Option<HideStatusItem> {
        None
    }
}
