use gpui::{
    Action, AnyElement, Hsla, MAX_BUTTONS_PER_SIDE, MouseButton, WindowButton, prelude::*, px,
    rgb, rgba, svg, transparent_black,
};
use ui::prelude::*;

#[derive(IntoElement)]
pub struct LinuxWindowControls {
    id: &'static str,
    buttons: [Option<WindowButton>; MAX_BUTTONS_PER_SIDE],
    close_action: Box<dyn Action>,
}

impl LinuxWindowControls {
    pub fn new(
        id: &'static str,
        buttons: [Option<WindowButton>; MAX_BUTTONS_PER_SIDE],
        close_action: Box<dyn Action>,
    ) -> Self {
        Self {
            id,
            buttons,
            close_action,
        }
    }
}

impl RenderOnce for LinuxWindowControls {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let is_maximized = window.is_maximized();
        let supported_controls = window.window_controls();
        let button_elements: Vec<AnyElement> = self
            .buttons
            .iter()
            .filter_map(|b| *b)
            .filter(|button| match button {
                WindowButton::Minimize => supported_controls.minimize,
                WindowButton::Maximize => supported_controls.maximize,
                WindowButton::Close => true,
            })
            .map(|button| {
                create_window_button(button, button.id(), is_maximized, &*self.close_action, cx)
            })
            .collect();

        h_flex()
            .id(self.id)
            .when(!button_elements.is_empty(), |el| {
                el.group("linux-window-controls")
                    .gap_2()
                    .px_3()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .children(button_elements)
            })
    }
}

fn create_window_button(
    button: WindowButton,
    id: &'static str,
    is_maximized: bool,
    close_action: &dyn Action,
    cx: &mut App,
) -> AnyElement {
    match button {
        WindowButton::Minimize => {
            WindowControl::new(id, WindowControlType::Minimize, cx).into_any_element()
        }
        WindowButton::Maximize => WindowControl::new(
            id,
            if is_maximized {
                WindowControlType::Restore
            } else {
                WindowControlType::Maximize
            },
            cx,
        )
        .into_any_element(),
        WindowButton::Close => {
            WindowControl::new_close(id, WindowControlType::Close, close_action.boxed_clone(), cx)
                .into_any_element()
        }
    }
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Clone, Copy)]
pub enum WindowControlType {
    Minimize,
    Restore,
    Maximize,
    Close,
}

impl WindowControlType {
    /// Returns the icon name for the window control type.
    ///
    /// Will take a [PlatformStyle] in the future to return a different
    /// icon name based on the platform.
    pub fn icon(&self) -> IconName {
        match self {
            WindowControlType::Minimize => IconName::GenericMinimize,
            WindowControlType::Restore => IconName::GenericRestore,
            WindowControlType::Maximize => IconName::GenericMaximize,
            WindowControlType::Close => IconName::GenericClose,
        }
    }
}

pub struct WindowControlStyle {
    background: Hsla,
    background_hover: Hsla,
    background_active: Hsla,
    icon: Hsla,
    icon_hover: Hsla,
}

impl WindowControlStyle {
    pub fn traffic_light(control: WindowControlType, active: bool) -> Self {
        let (hover_bg, active_bg) = match control {
            WindowControlType::Close => (rgb(0xe9524a).into(), rgb(0xbf3b34).into()),
            WindowControlType::Minimize => (rgb(0xf1ae1b).into(), rgb(0xc98f12).into()),
            WindowControlType::Maximize | WindowControlType::Restore => {
                (rgb(0x59c837).into(), rgb(0x449e28).into())
            }
        };

        Self {
            background: if active {
                hover_bg
            } else {
                rgba(0xffffff38).into()
            },
            background_hover: hover_bg,
            background_active: active_bg,
            icon: transparent_black(),
            icon_hover: rgba(0x000000b8).into(),
        }
    }

    pub fn default(cx: &mut App) -> Self {
        let colors = cx.theme().colors();

        Self {
            background: colors.ghost_element_background,
            background_hover: colors.ghost_element_hover,
            background_active: colors.ghost_element_active,
            icon: colors.icon,
            icon_hover: colors.icon_muted,
        }
    }

    /// Sets the background color of the control.
    #[allow(unused)]
    pub fn background(mut self, color: impl Into<Hsla>) -> Self {
        self.background = color.into();
        self
    }

    /// Sets the background color of the control when hovered.
    #[allow(unused)]
    pub fn background_hover(mut self, color: impl Into<Hsla>) -> Self {
        self.background_hover = color.into();
        self
    }

    /// Sets the color of the icon.
    #[allow(unused)]
    pub fn icon(mut self, color: impl Into<Hsla>) -> Self {
        self.icon = color.into();
        self
    }

    /// Sets the color of the icon when hovered.
    #[allow(unused)]
    pub fn icon_hover(mut self, color: impl Into<Hsla>) -> Self {
        self.icon_hover = color.into();
        self
    }
}

#[derive(IntoElement)]
pub struct WindowControl {
    id: ElementId,
    icon: WindowControlType,
    style: Option<WindowControlStyle>,
    close_action: Option<Box<dyn Action>>,
}

impl WindowControl {
    pub fn new(id: impl Into<ElementId>, icon: WindowControlType, _cx: &mut App) -> Self {
        Self {
            id: id.into(),
            icon,
            style: None,
            close_action: None,
        }
    }

    pub fn new_close(
        id: impl Into<ElementId>,
        icon: WindowControlType,
        close_action: Box<dyn Action>,
        _cx: &mut App,
    ) -> Self {
        Self {
            id: id.into(),
            icon,
            style: None,
            close_action: Some(close_action.boxed_clone()),
        }
    }

    #[allow(unused)]
    pub fn custom_style(
        id: impl Into<ElementId>,
        icon: WindowControlType,
        style: WindowControlStyle,
    ) -> Self {
        Self {
            id: id.into(),
            icon,
            style: Some(style),
            close_action: None,
        }
    }
}

impl RenderOnce for WindowControl {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = self
            .style
            .unwrap_or_else(|| WindowControlStyle::traffic_light(self.icon, window.is_window_active()));
        let enabled = match self.icon {
            WindowControlType::Minimize => window.is_minimizable(),
            WindowControlType::Restore | WindowControlType::Maximize => window.is_resizable(),
            WindowControlType::Close => true,
        };
        let icon = svg()
            .size(px(9.))
            .flex_none()
            .path(self.icon.icon().path())
            .text_color(if enabled {
                style.icon
            } else {
                cx.theme().colors().icon_disabled
            })
            .when(enabled, |this| {
                this.group_hover("linux-window-controls", |this| {
                    this.text_color(style.icon_hover)
                })
            });

        h_flex()
            .id(self.id)
            .justify_center()
            .items_center()
            .rounded_full()
            .size(px(13.))
            .bg(if enabled {
                style.background
            } else {
                cx.theme().colors().ghost_element_disabled
            })
            .when(enabled, |this| {
                this.cursor_pointer()
                    .group_hover("linux-window-controls", |this| {
                        this.bg(style.background_hover)
                    })
                    .active(|this| this.bg(style.background_active))
            })
            .child(icon)
            .on_mouse_move(|_, _, cx| cx.stop_propagation())
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                if !enabled {
                    return;
                }
                match self.icon {
                    WindowControlType::Minimize => window.minimize_window(),
                    WindowControlType::Restore => window.zoom_window(),
                    WindowControlType::Maximize => window.zoom_window(),
                    WindowControlType::Close => window.dispatch_action(
                        self.close_action
                            .as_ref()
                            .expect("Use WindowControl::new_close() for close control.")
                            .boxed_clone(),
                        cx,
                    ),
                }
            })
    }
}
