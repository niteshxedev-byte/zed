use editor::Editor;
use gpui::{
    Action, AsyncWindowContext, Context, Entity, EventEmitter, FocusHandle, Focusable,
    IntoElement, KeyBinding, ParentElement, Pixels, Render, Styled, Task, WeakEntity, Window,
    actions, div, px,
};
use language::Point;
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use ui::{
    Button, ButtonStyle, Checkbox, IconButton, IconName, IconSize, Label, LabelSize,
    ToggleState, Tooltip, prelude::*,
};
use workspace::{
    OpenOptions, OpenVisible, Workspace,
    dock::{DockPosition, Panel, PanelEvent},
};

actions!(todo_panel, [ToggleFocus]);

const PANEL_KEY: &str = "TodoPanel";
const MAX_SCAN_FILE_BYTES: u64 = 512 * 1024;
const MAX_CODE_TODO_HITS: usize = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum TodoPriority {
    #[default]
    None,
    Low,
    Med,
    High,
}

impl TodoPriority {
    fn next(self) -> Self {
        match self {
            Self::None => Self::Low,
            Self::Low => Self::Med,
            Self::Med => Self::High,
            Self::High => Self::None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::None => "·",
            Self::Low => "LOW",
            Self::Med => "MED",
            Self::High => "HIGH",
        }
    }

    fn color(self) -> Color {
        match self {
            Self::None => Color::Muted,
            Self::Low => Color::Accent,
            Self::Med => Color::Warning,
            Self::High => Color::Error,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TodoScope {
    Global,
    Project,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TodoFilter {
    All,
    Open,
    Done,
    Code,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TodoItem {
    id: u64,
    title: String,
    done: bool,
    #[serde(default)]
    priority: TodoPriority,
}

#[derive(Default, Serialize, Deserialize)]
struct TodoStore {
    next_id: u64,
    items: Vec<TodoItem>,
}

#[derive(Clone, Debug)]
struct CodeTodoHit {
    abs_path: PathBuf,
    display_path: String,
    row: u32,
    text: String,
}

pub struct TodoPanel {
    workspace: WeakEntity<Workspace>,
    focus_handle: FocusHandle,
    input: Entity<Editor>,
    edit_editor: Entity<Editor>,
    editing_id: Option<u64>,
    scope: TodoScope,
    filter: TodoFilter,
    items: Vec<TodoItem>,
    next_id: u64,
    code_hits: Vec<CodeTodoHit>,
    scanning_code: bool,
    scan_task: Option<Task<()>>,
    position: DockPosition,
    width: Pixels,
}

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some("TodoPanelInput > Editor")),
        KeyBinding::new("enter", menu::Confirm, Some("TodoPanelEdit > Editor")),
        KeyBinding::new("escape", menu::Cancel, Some("TodoPanelEdit > Editor")),
    ]);
}

fn project_key_for_roots(roots: &[PathBuf]) -> Option<String> {
    let first = roots.first()?;
    let mut hasher = DefaultHasher::new();
    first.hash(&mut hasher);
    Some(format!("{:016x}", hasher.finish()))
}

fn storage_path(scope: TodoScope, project_key: Option<&str>) -> PathBuf {
    match (scope, project_key) {
        (TodoScope::Project, Some(key)) => paths::config_dir()
            .join("project_todos")
            .join(format!("{key}.json")),
        _ => paths::config_dir().join("todos.json"),
    }
}

fn load_store(path: &Path) -> TodoStore {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return TodoStore::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_store(path: &Path, next_id: u64, items: &[TodoItem]) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let store = TodoStore {
        next_id,
        items: items.to_vec(),
    };
    if let Ok(json) = serde_json::to_string_pretty(&store) {
        let _ = std::fs::write(path, json);
    }
}

fn should_skip_dir(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | "target"
            | "node_modules"
            | "dist"
            | "build"
            | ".next"
            | ".cache"
            | "__pycache__"
            | ".venv"
    )
}

fn extract_todo_comment(line: &str) -> Option<String> {
    for marker in ["TODO:", "FIXME:", "HACK:", "TODO(", "FIXME("] {
        if let Some(idx) = line.find(marker) {
            return Some(line[idx..].trim().to_string());
        }
    }
    None
}

fn scan_dir_for_todos(root: &Path, dir: &Path, hits: &mut Vec<CodeTodoHit>) {
    if hits.len() >= MAX_CODE_TODO_HITS {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if hits.len() >= MAX_CODE_TODO_HITS {
            break;
        }
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            if let Some(name) = path.file_name().and_then(|n| n.to_str())
                && !should_skip_dir(name)
            {
                scan_dir_for_todos(root, &path, hits);
            }
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.len() > MAX_SCAN_FILE_BYTES {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if bytes.contains(&0) {
            continue;
        }
        let Ok(content) = std::str::from_utf8(&bytes) else {
            continue;
        };
        let display_path = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .into_owned();
        for (idx, line) in content.lines().enumerate() {
            if let Some(text) = extract_todo_comment(line) {
                hits.push(CodeTodoHit {
                    abs_path: path.clone(),
                    display_path: display_path.clone(),
                    row: idx as u32,
                    text,
                });
                if hits.len() >= MAX_CODE_TODO_HITS {
                    break;
                }
            }
        }
    }
}

impl TodoPanel {
    pub fn new(
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let store = load_store(&storage_path(TodoScope::Global, None));
        let next_id = store
            .next_id
            .max(store.items.iter().map(|i| i.id + 1).max().unwrap_or(1));

        let input = cx.new(|cx| {
            let mut editor = Editor::single_line(window, cx);
            editor.set_placeholder_text("Add a task and press Enter…", window, cx);
            editor
        });
        let edit_editor = cx.new(|cx| Editor::single_line(window, cx));

        Self {
            workspace,
            focus_handle: cx.focus_handle(),
            input,
            edit_editor,
            editing_id: None,
            scope: TodoScope::Global,
            filter: TodoFilter::All,
            items: store.items,
            next_id,
            code_hits: Vec::new(),
            scanning_code: false,
            scan_task: None,
            position: DockPosition::Right,
            width: px(300.),
        }
    }

    pub fn load(
        workspace: WeakEntity<Workspace>,
        cx: AsyncWindowContext,
    ) -> Task<anyhow::Result<Entity<Self>>> {
        cx.spawn(async move |cx| {
            let workspace_clone = workspace.clone();
            workspace.update_in(cx, |_, window, cx| {
                cx.new(|cx| Self::new(workspace_clone, window, cx))
            })
        })
    }

    fn worktree_roots(&self, cx: &App) -> Vec<PathBuf> {
        self.workspace
            .upgrade()
            .map(|ws| {
                ws.read(cx)
                    .worktrees(cx)
                    .map(|wt| wt.read(cx).abs_path().to_path_buf())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn current_storage_path(&self, cx: &App) -> PathBuf {
        let roots = self.worktree_roots(cx);
        let key = project_key_for_roots(&roots);
        storage_path(self.scope, key.as_deref())
    }

    fn reload_current_scope(&mut self, cx: &mut Context<Self>) {
        let path = self.current_storage_path(cx);
        let store = load_store(&path);
        self.items = store.items;
        self.next_id = store
            .next_id
            .max(self.items.iter().map(|i| i.id + 1).max().unwrap_or(1));
        self.editing_id = None;
        cx.notify();
    }

    fn set_scope(&mut self, scope: TodoScope, cx: &mut Context<Self>) {
        if self.scope != scope {
            self.scope = scope;
            self.reload_current_scope(cx);
        }
    }

    fn persist(&self, cx: &App) {
        let path = self.current_storage_path(cx);
        save_store(&path, self.next_id, &self.items);
    }

    fn add_todo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.input.read(cx).text(cx).trim().to_string();
        if title.is_empty() {
            return;
        }
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        self.items.insert(
            0,
            TodoItem {
                id,
                title,
                done: false,
                priority: TodoPriority::None,
            },
        );
        self.input.update(cx, |editor, cx| {
            editor.set_text("", window, cx);
        });
        if self.filter == TodoFilter::Code || self.filter == TodoFilter::Done {
            self.filter = TodoFilter::All;
        }
        self.persist(cx);
        cx.notify();
    }

    fn toggle_todo(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(item) = self.items.iter_mut().find(|item| item.id == id) {
            item.done = !item.done;
            self.persist(cx);
            cx.notify();
        }
    }

    fn cycle_priority(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(item) = self.items.iter_mut().find(|item| item.id == id) {
            item.priority = item.priority.next();
            self.persist(cx);
            cx.notify();
        }
    }

    fn start_editing(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(title) = self
            .items
            .iter()
            .find(|item| item.id == id)
            .map(|i| i.title.clone())
        else {
            return;
        };
        self.editing_id = Some(id);
        self.edit_editor.update(cx, |editor, cx| {
            editor.set_text(title, window, cx);
            window.focus(&editor.focus_handle(cx), cx);
        });
        cx.notify();
    }

    fn commit_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.editing_id.take() else {
            return;
        };
        let new_title = self.edit_editor.read(cx).text(cx).trim().to_string();
        if !new_title.is_empty()
            && let Some(item) = self.items.iter_mut().find(|item| item.id == id)
        {
            item.title = new_title;
            self.persist(cx);
        }
        window.focus(&self.input.focus_handle(cx), cx);
        cx.notify();
    }

    fn cancel_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing_id = None;
        window.focus(&self.input.focus_handle(cx), cx);
        cx.notify();
    }

    fn delete_todo(&mut self, id: u64, cx: &mut Context<Self>) {
        let prev_len = self.items.len();
        self.items.retain(|item| item.id != id);
        if self.editing_id == Some(id) {
            self.editing_id = None;
        }
        if self.items.len() != prev_len {
            self.persist(cx);
            cx.notify();
        }
    }

    fn clear_completed(&mut self, cx: &mut Context<Self>) {
        let prev_len = self.items.len();
        self.items.retain(|item| !item.done);
        if self.items.len() != prev_len {
            self.persist(cx);
            cx.notify();
        }
    }

    fn scan_code_todos(&mut self, cx: &mut Context<Self>) {
        let roots = self.worktree_roots(cx);
        self.scanning_code = true;
        cx.notify();

        let task = cx.spawn(async move |panel, cx| {
            let hits = cx
                .background_spawn(async move {
                    let mut collected = Vec::new();
                    for root in roots {
                        scan_dir_for_todos(&root, &root, &mut collected);
                    }
                    collected
                })
                .await;

            let _ = panel.update(cx, |panel, cx| {
                panel.code_hits = hits;
                panel.scanning_code = false;
                cx.notify();
            });
        });
        self.scan_task = Some(task);
    }

    fn open_code_hit(
        &mut self,
        abs_path: PathBuf,
        row: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        let task = workspace.update(cx, |workspace, cx| {
            workspace.open_abs_path(
                abs_path,
                OpenOptions {
                    visible: Some(OpenVisible::All),
                    ..Default::default()
                },
                window,
                cx,
            )
        });
        cx.spawn_in(window, async move |_, cx| {
            if let Ok(item) = task.await
                && let Ok(Some(editor)) = cx.update(|_, cx| item.act_as::<Editor>(cx))
            {
                let _ = editor.update_in(cx, |editor, window, cx| {
                    editor.go_to_singleton_buffer_point(Point::new(row, 0), window, cx);
                });
            }
        })
        .detach();
    }
}

impl Focusable for TodoPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<PanelEvent> for TodoPanel {}

impl Panel for TodoPanel {
    fn persistent_name() -> &'static str {
        "Todo Panel"
    }

    fn panel_key() -> &'static str {
        PANEL_KEY
    }

    fn activation_focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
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
        Some(IconName::ListTodo)
    }

    fn icon_tooltip(&self, _window: &Window, _cx: &App) -> Option<&'static str> {
        Some("Todo Panel")
    }

    fn toggle_action(&self) -> Box<dyn Action> {
        Box::new(ToggleFocus)
    }

    fn activation_priority(&self) -> u32 {
        8
    }
}

impl Render for TodoPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let open_count = self.items.iter().filter(|item| !item.done).count();
        let has_done = self.items.iter().any(|item| item.done);
        let has_project = !self.worktree_roots(cx).is_empty();
        let colors = cx.theme().colors();

        let filtered_items: Vec<TodoItem> = self
            .items
            .iter()
            .filter(|item| match self.filter {
                TodoFilter::All => true,
                TodoFilter::Open => !item.done,
                TodoFilter::Done => item.done,
                TodoFilter::Code => false,
            })
            .cloned()
            .collect();

        v_flex()
            .id("todo-panel")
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
                            .child(Label::new("Todo").size(LabelSize::Small))
                            .child(
                                Label::new(format!("{open_count} open"))
                                    .size(LabelSize::XSmall)
                                    .color(Color::Muted),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("todo-scope-global", "Global")
                                    .label_size(LabelSize::XSmall)
                                    .style(if self.scope == TodoScope::Global {
                                        ButtonStyle::Tinted(ui::TintColor::Accent)
                                    } else {
                                        ButtonStyle::Subtle
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_scope(TodoScope::Global, cx);
                                    })),
                            )
                            .when(has_project, |header| {
                                header.child(
                                    Button::new("todo-scope-project", "Project")
                                        .label_size(LabelSize::XSmall)
                                        .style(if self.scope == TodoScope::Project {
                                            ButtonStyle::Tinted(ui::TintColor::Accent)
                                        } else {
                                            ButtonStyle::Subtle
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_scope(TodoScope::Project, cx);
                                        })),
                                )
                            })
                            .when(has_done && self.filter != TodoFilter::Code, |header| {
                                header.child(
                                    Button::new("todo-clear-done", "Clear")
                                        .label_size(LabelSize::XSmall)
                                        .style(ButtonStyle::Subtle)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.clear_completed(cx);
                                        })),
                                )
                            }),
                    ),
            )
            .child(
                h_flex()
                    .px_2()
                    .py_1()
                    .gap_1()
                    .border_b_1()
                    .border_color(colors.border_variant)
                    .children([
                        ("todo-filter-all", "All", TodoFilter::All),
                        ("todo-filter-open", "Open", TodoFilter::Open),
                        ("todo-filter-done", "Done", TodoFilter::Done),
                        ("todo-filter-code", "Code //", TodoFilter::Code),
                    ]
                    .into_iter()
                    .map(|(id, label, filter)| {
                        Button::new(id, label)
                            .label_size(LabelSize::XSmall)
                            .style(if self.filter == filter {
                                ButtonStyle::Tinted(ui::TintColor::Accent)
                            } else {
                                ButtonStyle::Subtle
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.filter = filter;
                                if filter == TodoFilter::Code && this.code_hits.is_empty() {
                                    this.scan_code_todos(cx);
                                } else {
                                    cx.notify();
                                }
                            }))
                    }))
                    .when(self.filter == TodoFilter::Code, |bar| {
                        bar.child(
                            IconButton::new("todo-scan-refresh", IconName::RefreshTitle)
                                .icon_size(IconSize::XSmall)
                                .tooltip(Tooltip::text("Rescan project for TODO / FIXME comments"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.scan_code_todos(cx);
                                })),
                        )
                    }),
            )
            .when(self.filter != TodoFilter::Code, |panel| {
                panel.child(
                    h_flex()
                        .px_2()
                        .py_1p5()
                        .gap_1()
                        .border_b_1()
                        .border_color(colors.border_variant)
                        .child(
                            div()
                                .key_context("TodoPanelInput")
                                .flex_1()
                                .min_w_0()
                                .px_1p5()
                                .py_1()
                                .rounded_sm()
                                .bg(colors.editor_background)
                                .border_1()
                                .border_color(colors.border_variant)
                                .on_action(cx.listener(|this, _: &menu::Confirm, window, cx| {
                                    this.add_todo(window, cx);
                                }))
                                .child(self.input.clone()),
                        )
                        .child(
                            IconButton::new("todo-add", IconName::Plus)
                                .icon_size(IconSize::Small)
                                .tooltip(Tooltip::text("Add Todo"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.add_todo(window, cx);
                                })),
                        ),
                )
            })
            .child(
                v_flex()
                    .id("todo-items-list")
                    .flex_1()
                    .overflow_y_scroll()
                    .p_1p5()
                    .gap_1()
                    .when(self.filter == TodoFilter::Code, |list| {
                        list.when(self.scanning_code, |list| {
                            list.child(
                                div().px_2().py_3().child(
                                    Label::new("Scanning project files…")
                                        .size(LabelSize::Small)
                                        .color(Color::Muted),
                                ),
                            )
                        })
                        .when(!self.scanning_code && self.code_hits.is_empty(), |list| {
                            list.child(
                                div().px_2().py_3().child(
                                    Label::new("No TODO: / FIXME: comments found.")
                                        .size(LabelSize::Small)
                                        .color(Color::Muted),
                                ),
                            )
                        })
                        .children(self.code_hits.iter().enumerate().map(|(idx, hit)| {
                            let path = hit.abs_path.clone();
                            let row = hit.row;
                            let loc = format!("{}:{}", hit.display_path, hit.row + 1);
                            let text = hit.text.clone();
                            div()
                                .id(("code-todo-hit", idx))
                                .w_full()
                                .px_2()
                                .py_1()
                                .rounded_sm()
                                .cursor_pointer()
                                .hover(|style| style.bg(colors.element_hover))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_code_hit(path.clone(), row, window, cx);
                                }))
                                .child(
                                    v_flex()
                                        .gap_0p5()
                                        .child(
                                            Label::new(loc)
                                                .size(LabelSize::XSmall)
                                                .color(Color::Accent),
                                        )
                                        .child(Label::new(text).size(LabelSize::Small)),
                                )
                        }))
                    })
                    .when(self.filter != TodoFilter::Code, |list| {
                        list.when(filtered_items.is_empty(), |list| {
                            list.child(
                                div().px_2().py_3().child(
                                    Label::new("No tasks here. Add one above.")
                                        .size(LabelSize::Small)
                                        .color(Color::Muted),
                                ),
                            )
                        })
                        .children(filtered_items.into_iter().map(|item| {
                            let id = item.id;
                            let is_editing = self.editing_id == Some(id);
                            let toggle_state = if item.done {
                                ToggleState::Selected
                            } else {
                                ToggleState::Unselected
                            };

                            h_flex()
                                .id(("todo-row", id))
                                .w_full()
                                .px_2()
                                .py_1()
                                .gap_1p5()
                                .rounded_sm()
                                .hover(|style| style.bg(colors.element_hover))
                                .child(
                                    Checkbox::new(("todo-check", id), toggle_state).on_click(
                                        cx.listener(move |this, _, _, cx| {
                                            this.toggle_todo(id, cx);
                                        }),
                                    ),
                                )
                                .when(is_editing, |row| {
                                    row.child(
                                        div()
                                            .key_context("TodoPanelEdit")
                                            .flex_1()
                                            .min_w_0()
                                            .px_1()
                                            .py_0p5()
                                            .rounded_sm()
                                            .bg(colors.editor_background)
                                            .border_1()
                                            .border_color(colors.border_focused)
                                            .on_action(cx.listener(
                                                |this, _: &menu::Confirm, window, cx| {
                                                    this.commit_edit(window, cx);
                                                },
                                            ))
                                            .on_action(cx.listener(
                                                |this, _: &menu::Cancel, window, cx| {
                                                    this.cancel_edit(window, cx);
                                                },
                                            ))
                                            .child(self.edit_editor.clone()),
                                    )
                                    .child(
                                        IconButton::new(("todo-save-edit", id), IconName::Check)
                                            .icon_size(IconSize::XSmall)
                                            .tooltip(Tooltip::text("Save"))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.commit_edit(window, cx);
                                            })),
                                    )
                                })
                                .when(!is_editing, |row| {
                                    row.child(
                                        div().flex_1().min_w_0().child(
                                            Label::new(item.title.clone())
                                                .size(LabelSize::Small)
                                                .when(item.done, |label| {
                                                    label.color(Color::Muted).strikethrough()
                                                }),
                                        ),
                                    )
                                    .child(
                                        Button::new(("todo-prio", id), item.priority.label())
                                            .label_size(LabelSize::XSmall)
                                            .color(item.priority.color())
                                            .style(ButtonStyle::Subtle)
                                            .tooltip(Tooltip::text("Cycle priority"))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.cycle_priority(id, cx);
                                            })),
                                    )
                                    .child(
                                        IconButton::new(("todo-edit", id), IconName::Pencil)
                                            .icon_size(IconSize::XSmall)
                                            .tooltip(Tooltip::text("Edit"))
                                            .on_click(cx.listener(
                                                move |this, _, window, cx| {
                                                    this.start_editing(id, window, cx);
                                                },
                                            )),
                                    )
                                    .child(
                                        IconButton::new(("todo-delete", id), IconName::Trash)
                                            .icon_size(IconSize::XSmall)
                                            .tooltip(Tooltip::text("Delete"))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.delete_todo(id, cx);
                                            })),
                                    )
                                })
                        }))
                    }),
            )
    }
}
