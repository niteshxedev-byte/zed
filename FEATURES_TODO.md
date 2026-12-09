# Custom Zed Features & Build TODO

Repository: `/home/niteshxe.dev/build/zed` (upstream `zed-industries/zed`)

## 1. Missing Fedora 43 Build Dependencies (Run Once)

Checked against `script/linux` — these packages from Zed's Fedora dependency list are not installed yet:

```bash
sudo dnf install -y \
  musl-gcc clang lld cmake \
  alsa-lib-devel libva-devel libxkbcommon-x11-devel sqlite-devel \
  perl-FindBin perl-IPC-Cmd
```

After installing dependencies, build & install locally:

```bash
cd ~/build/zed
cargo build --release --package zed
```

---

## 2. Feature Backlog (Edit or Add Features Here)

### UI & Titlebar
- [x] **Single compact top bar (no 2nd row, no `≡` button, no `Zed` / `dsa` text):**
  - Target: `🔴 🟡 🟢` + `Zed File Edit Selection View Go Run Window Help` + login/user profile on the right, all in **one single row**.
  - File: `crates/title_bar/src/title_bar.rs` (lines `336-348` and `431-465`): when `show_menus` is `true`, render `application_menu` + `children` inside `self.platform_titlebar` instead of stacking a `v_flex()` second row.
- [x] **macOS colored traffic-light buttons in Zed client-side decorations (`window_decorations: "client"`):**
  - Target: render `#e9524a` (close), `#f1ae1b` (minimize), `#59c837` (maximize/restore) circles with hover glyphs directly in Zed so no outer KWin bar is needed.
  - File: `crates/platform_title_bar/src/platforms/platform_linux.rs` (`WindowControl::render`, lines `202-256`).
- [x] **Built-in Todo Panel inside Zed:**
  - Dockable Todo checklist panel (`IconName::ListTodo`, `View → Todo Panel` / `todo_panel::ToggleFocus`) to add, check off, clear completed, and delete tasks persisted to `~/.config/zed/todos.json`.
  - Files: `crates/zed/src/zed/todo_panel.rs`, `crates/zed/src/zed.rs`, `crates/zed/src/zed/app_menus.rs`.
- [x] **Top-bar `▶ Run` button & `Terminal` top-level menu:**
  - `Run` button in `crates/title_bar/src/title_bar.rs` dispatches `zed_actions::RunActiveFile` (`.cpp`, `.c`, `.rs`, `.py`, `.js`, `.ts`, `.sh`) in the bottom terminal.
  - Added **Terminal** menu (`New Terminal`, `New Center Terminal`, `Toggle Terminal`, `Run Active File`) in `crates/zed/src/zed/app_menus.rs`.
- [x] **Upgraded Todo Panel (`crates/zed/src/zed/todo_panel.rs`):**
  - Global / Project scope switch, `All` / `Open` / `Done` / `Code //` filter tabs, priority cycle (`LOW` / `MED` / `HIGH`), inline editing, and project `TODO:` / `FIXME:` / `HACK:` scanner with click-to-jump.
- [x] **DSA Runner, Scratchpad, and Focus Timer buttons:**
  - **DSA Runner** (`crates/zed/src/zed/dsa_runner_panel.rs`, right dock `PlayOutlined` button): `stdin` input, 5s-timeout compile/run, stdout/stderr, and runtime in `ms`.
  - **Quick Scratchpad** (`crates/zed/src/zed/scratchpad_panel.rs`, right dock `FileTextOutlined` button): auto-saved multi-line notes in `~/.config/zed/scratchpad.md`.
  - **Focus Timer** (`crates/zed/src/zed/focus_timer.rs`, bottom status bar `CountdownTimer` button): left-click Start/Pause, right-click Reset / switch 25m Focus ↔ 5m Break.

### Add Your Next Features Below
- [ ] _(Add feature title and notes here)_
- [ ] 

---

## 3. Workflow Notes
- Keep `~/.config/zed/settings.json` with `"window_decorations": "client"` once the custom build is installed so Zed renders the single unified bar.
- You can also track tasks visually in **OpenBoard** (`openboard` command / app launcher) if you prefer a Kanban board alongside this checklist.
