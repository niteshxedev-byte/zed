use editor::{Editor, EditorEvent};
use gpui::{
    Action, AsyncWindowContext, Context, Entity, EventEmitter, FocusHandle, Focusable,
    IntoElement, ParentElement, Pixels, Render, Styled, Subscription, Task, WeakEntity, Window,
    actions, div, px,
};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use ui::{Button, ButtonStyle, Icon, IconName, IconSize, Label, LabelSize, Tooltip, prelude::*};
use workspace::{
    Workspace,
    dock::{DockPosition, Panel, PanelEvent},
};

actions!(dsa_runner_panel, [ToggleFocus, RunActive]);

const PANEL_KEY: &str = "DsaRunnerPanel";
const RUN_TIMEOUT: Duration = Duration::from_secs(5);

struct RunResult {
    status_line: String,
    is_error: bool,
    output: String,
}

pub struct DsaRunnerPanel {
    workspace: WeakEntity<Workspace>,
    focus_handle: FocusHandle,
    stdin_editor: Entity<Editor>,
    status_line: String,
    is_error: bool,
    output: String,
    running: bool,
    run_task: Option<Task<()>>,
    _stdin_subscription: Subscription,
    position: DockPosition,
    width: Pixels,
}

fn stdin_storage_path() -> PathBuf {
    paths::config_dir().join("dsa_input.txt")
}

fn load_stdin() -> String {
    std::fs::read_to_string(stdin_storage_path()).unwrap_or_default()
}

fn save_stdin(text: &str) {
    let path = stdin_storage_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, text);
}

fn run_with_timeout(mut cmd: Command, stdin_data: &str) -> anyhow::Result<(i32, String, u128)> {
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let start = Instant::now();
    let mut child = cmd.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(stdin_data.as_bytes());
    }

    loop {
        if let Some(status) = child.try_wait()? {
            let elapsed_ms = start.elapsed().as_millis();
            let output = child.wait_with_output()?;
            let mut combined = String::from_utf8_lossy(&output.stdout).into_owned();
            let stderr = String::from_utf8_lossy(&output.stderr);
            if !stderr.is_empty() {
                if !combined.is_empty() && !combined.ends_with('\n') {
                    combined.push('\n');
                }
                combined.push_str(&stderr);
            }
            return Ok((status.code().unwrap_or(-1), combined, elapsed_ms));
        }
        if start.elapsed() >= RUN_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return Ok((
                124,
                format!("Timed out after {}s.", RUN_TIMEOUT.as_secs()),
                start.elapsed().as_millis(),
            ));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn execute_source_file(
    ext: &str,
    source_text: &str,
    abs_path: Option<&PathBuf>,
    stdin_data: &str,
) -> RunResult {
    let temp_dir = std::env::temp_dir();
    let stamp = std::process::id();
    let src_path = temp_dir.join(format!("zed_dsa_{stamp}.{ext}"));
    if let Err(err) = std::fs::write(&src_path, source_text) {
        return RunResult {
            status_line: "Failed to stage source".into(),
            is_error: true,
            output: err.to_string(),
        };
    }

    let bin_path = temp_dir.join(format!("zed_dsa_bin_{stamp}"));
    let cwd = abs_path.and_then(|p| p.parent()).map(PathBuf::from);

    let compile_cmd = match ext {
        "cpp" | "cc" | "cxx" => {
            let mut c = Command::new("g++");
            c.arg("-std=c++20")
                .arg("-O2")
                .arg(&src_path)
                .arg("-o")
                .arg(&bin_path);
            Some(c)
        }
        "c" => {
            let mut c = Command::new("gcc");
            c.arg("-O2").arg(&src_path).arg("-o").arg(&bin_path);
            Some(c)
        }
        "rs" => {
            let mut c = Command::new("rustc");
            c.arg(&src_path).arg("-o").arg(&bin_path);
            Some(c)
        }
        _ => None,
    };

    if let Some(mut comp) = compile_cmd {
        if let Some(dir) = &cwd {
            comp.current_dir(dir);
        }
        match comp.output() {
            Ok(out) if !out.status.success() => {
                let _ = std::fs::remove_file(&src_path);
                return RunResult {
                    status_line: "Compile Error".into(),
                    is_error: true,
                    output: String::from_utf8_lossy(&out.stderr).into_owned(),
                };
            }
            Err(err) => {
                let _ = std::fs::remove_file(&src_path);
                return RunResult {
                    status_line: "Compiler Failed".into(),
                    is_error: true,
                    output: err.to_string(),
                };
            }
            Ok(_) => {}
        }
    }

    let mut run_cmd = match ext {
        "cpp" | "cc" | "cxx" | "c" | "rs" => Command::new(&bin_path),
        "py" => {
            let mut c = Command::new("python3");
            c.arg(&src_path);
            c
        }
        "js" | "mjs" => {
            let mut c = Command::new("node");
            c.arg(&src_path);
            c
        }
        "ts" => {
            let mut c = Command::new("bun");
            c.arg("run").arg(&src_path);
            c
        }
        "sh" => {
            let mut c = Command::new("bash");
            c.arg(&src_path);
            c
        }
        other => {
            let _ = std::fs::remove_file(&src_path);
            return RunResult {
                status_line: format!("Unsupported .{other} file"),
                is_error: true,
                output: "Supported: .cpp, .c, .rs, .py, .js, .ts, .sh".into(),
            };
        }
    };

    if let Some(dir) = &cwd {
        run_cmd.current_dir(dir);
    }

    let result = match run_with_timeout(run_cmd, stdin_data) {
        Ok((code, out, ms)) => RunResult {
            status_line: format!("Exit {code} · {ms} ms"),
            is_error: code != 0,
            output: if out.is_empty() {
                "(no output)".into()
            } else {
                out
            },
        },
        Err(err) => RunResult {
            status_line: "Run Error".into(),
            is_error: true,
            output: err.to_string(),
        },
    };

    let _ = std::fs::remove_file(&src_path);
    let _ = std::fs::remove_file(&bin_path);
    result
}

impl DsaRunnerPanel {
    pub fn new(
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial_stdin = load_stdin();
        let stdin_editor = cx.new(|cx| {
            let mut editor = Editor::multi_line(window, cx);
            editor.set_placeholder_text("Paste stdin test input here…", window, cx);
            if !initial_stdin.is_empty() {
                editor.set_text(initial_stdin, window, cx);
            }
            editor
        });

        let stdin_subscription = cx.subscribe(&stdin_editor, |_, editor, event, cx| {
            if matches!(event, EditorEvent::BufferEdited) {
                let text = editor.read(cx).text(cx);
                save_stdin(&text);
            }
        });

        Self {
            workspace,
            focus_handle: cx.focus_handle(),
            stdin_editor,
            status_line: "Ready".into(),
            is_error: false,
            output: String::new(),
            running: false,
            run_task: None,
            _stdin_subscription: stdin_subscription,
            position: DockPosition::Right,
            width: px(320.),
        }
    }

    pub fn load(
        workspace: WeakEntity<Workspace>,
        cx: AsyncWindowContext,
    ) -> Task<anyhow::Result<Entity<Self>>> {
        cx.spawn(async move |cx| {
            let ws_clone = workspace.clone();
            workspace.update_in(cx, |_, window, cx| {
                cx.new(|cx| Self::new(ws_clone, window, cx))
            })
        })
    }

    pub fn run_active(&mut self, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        let (ext, source_text, abs_path) = workspace.read_with(cx, |workspace, cx| {
            let Some(editor) = workspace.active_item_as::<Editor>(cx) else {
                return (None, String::new(), None);
            };
            let abs_path = workspace.active_item(cx).and_then(|item| {
                let project_path = item.project_path(cx)?;
                let wt = workspace
                    .project()
                    .read(cx)
                    .worktree_for_id(project_path.worktree_id, cx)?;
                Some(wt.read(cx).abs_path().join(&*project_path.path))
            });
            let ext = abs_path
                .as_ref()
                .and_then(|p| p.extension())
                .and_then(|e| e.to_str())
                .map(|s| s.to_lowercase());
            let text = editor.read(cx).text(cx);
            (ext, text, abs_path)
        });

        let Some(ext) = ext else {
            self.status_line = "Open a source file first".into();
            self.is_error = true;
            self.output.clear();
            cx.notify();
            return;
        };

        let stdin_data = self.stdin_editor.read(cx).text(cx);
        save_stdin(&stdin_data);

        self.running = true;
        self.status_line = "Running…".into();
        self.is_error = false;
        cx.notify();

        let task = cx.spawn(async move |panel, cx| {
            let res = cx
                .background_spawn(async move {
                    execute_source_file(&ext, &source_text, abs_path.as_ref(), &stdin_data)
                })
                .await;

            let _ = panel.update(cx, |panel, cx| {
                panel.running = false;
                panel.status_line = res.status_line;
                panel.is_error = res.is_error;
                panel.output = res.output;
                cx.notify();
            });
        });
        self.run_task = Some(task);
    }

    fn clear_io(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stdin_editor.update(cx, |editor, cx| {
            editor.set_text("", window, cx);
        });
        save_stdin("");
        self.output.clear();
        self.status_line = "Ready".into();
        self.is_error = false;
        cx.notify();
    }
}

impl Focusable for DsaRunnerPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<PanelEvent> for DsaRunnerPanel {}

impl Panel for DsaRunnerPanel {
    fn persistent_name() -> &'static str {
        "DSA Runner"
    }

    fn panel_key() -> &'static str {
        PANEL_KEY
    }

    fn activation_focus_handle(&self, cx: &App) -> FocusHandle {
        self.stdin_editor.focus_handle(cx)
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
        Some(IconName::PlayOutlined)
    }

    fn icon_tooltip(&self, _window: &Window, _cx: &App) -> Option<&'static str> {
        Some("DSA Runner")
    }

    fn toggle_action(&self) -> Box<dyn Action> {
        Box::new(ToggleFocus)
    }

    fn activation_priority(&self) -> u32 {
        9
    }
}

impl Render for DsaRunnerPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let status_color = if self.is_error {
            Color::Error
        } else if self.status_line.starts_with("Exit 0") {
            Color::Success
        } else {
            Color::Muted
        };

        v_flex()
            .id("dsa-runner-panel")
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
                    .child(Label::new("DSA Runner").size(LabelSize::Small))
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("dsa-run-btn", if self.running { "Running…" } else { "Run" })
                                    .start_icon(Icon::new(IconName::PlayFilled).size(IconSize::XSmall))
                                    .label_size(LabelSize::XSmall)
                                    .style(ButtonStyle::Tinted(ui::TintColor::Accent))
                                    .disabled(self.running)
                                    .tooltip(Tooltip::text("Compile & run active file with stdin"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.run_active(cx);
                                    })),
                            )
                            .child(
                                Button::new("dsa-clear-btn", "Clear")
                                    .label_size(LabelSize::XSmall)
                                    .style(ButtonStyle::Subtle)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.clear_io(window, cx);
                                    })),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .p_2()
                    .gap_1()
                    .border_b_1()
                    .border_color(colors.border_variant)
                    .child(
                        Label::new("Input (stdin)")
                            .size(LabelSize::XSmall)
                            .color(Color::Muted),
                    )
                    .child(
                        div()
                            .h(px(140.))
                            .w_full()
                            .p_1p5()
                            .rounded_sm()
                            .bg(colors.editor_background)
                            .border_1()
                            .border_color(colors.border_variant)
                            .child(self.stdin_editor.clone()),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .p_2()
                    .gap_1()
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                Label::new("Output")
                                    .size(LabelSize::XSmall)
                                    .color(Color::Muted),
                            )
                            .child(
                                Label::new(self.status_line.clone())
                                    .size(LabelSize::XSmall)
                                    .color(status_color),
                            ),
                    )
                    .child(
                        v_flex()
                            .id("dsa-output-scroll")
                            .flex_1()
                            .w_full()
                            .overflow_y_scroll()
                            .p_2()
                            .rounded_sm()
                            .bg(colors.editor_background)
                            .border_1()
                            .border_color(colors.border_variant)
                            .children(self.output.lines().map(|line| {
                                Label::new(line.to_string()).size(LabelSize::Small)
                            })),
                    ),
            )
    }
}
