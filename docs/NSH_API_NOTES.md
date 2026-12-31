# NSH API notes (for the QuickCaps UI migration)

Cheat sheet for writing QuickCaps' UI in **NSH (Native Shell) 0.12.0, pure Rust on Windows**.
Every item was read from the NSH source checkout at `target/nsh-src` (paths below are relative to it) and,
where marked **runtime-verified**, exercised by `QuickCapsUI.exe` on this machine. Anything not confirmed is
marked **UNVERIFIED**. Living examples: `crates/ck-ui/src/**`.

Conventions: `prelude` = `nsh_core::prelude::*` (signals, elements, `window()`, `spawn`, `view/text/scroll/image/svg`,
`px/size/rgb/rgba`, `dark`, `global`, ...). Rust elements are made by a free function (`view()`, `text(..)`,
`nsh_base::button()`) and configured by chainable setters; **every prop setter takes a value, a signal or a closure**
(`impl IntoReactive<T>`), so `text(move || format!("{}", s.get()))` re-renders when `s` changes. Listeners are
closures of the event: `move |text: &str| ..`, or `move || ..` when the event has no data.

## 1. Components, state, effects

| What | API | Where |
|---|---|---|
| Component | `#[component] pub fn App() -> impl IntoElement` makes `pub struct App;` (a `Component`: `Root::of::<App>()`, `registry.register::<App>()`) **and** a snake_case constructor `app()` returning a builder element (`.child(app())`, `.content(app)`, setters per prop, `on_<event>` per event) | `crates/nsh-macros/src/lib.rs:1644-1669`; `crates/nsh-core/src/element/component.rs:674` (`Root`) |
| Signal | `let s = signal(0_u32); s.get(); s.set(1); s.update(|v| *v += 1); s.try_set(..)` | `crates/nsh-core/src/element/reactive.rs:765,1007,1030` |
| App-wide signal | `global::<MyState>() -> Signal<MyState>` (one per type, `Default` the first time) | `element/ambient.rs:701` |
| Computed | `let m = computed(|| s.get() * 2);` (`Memo<T>`, `.get()`) | `element/reactive.rs:1118` |
| Effect | `effect(move || { let v = s.get(); .. });` runs now and on change | `element/reactive.rs:1283` |
| Untracked read | `untracked(|| s.get())`, `s.get_untracked()` | `element/reactive.rs:1459` |
| Control flow | `when(cond, || a).otherwise(|| b)`, `each(items, key_fn, |item, index| ..)`, `dynamic(|| ..)` | `element/flow.rs:376,406,241` |
| Children | `.child(el)`, `.child(Option<Vec<_>>)`, `.children(iter)`; `view()` is a `View` (`Styled` + `ParentElement`) | `element/builder.rs:3634`, `element/flow.rs:197` |
| Context | `provide_context(x)`, `use_context::<T>()` | prelude |

**Threading rule (important for us).** `run_app` runs the whole app on its own `nsh-ui` thread
(`crates/nsh-platform-windows/src/app.rs:744-789`); signals, `WindowRef`s and components belong to it (not `Send`).
Code on other threads (our tokio WebSocket client) talks to it only through channels; a `spawn`ed future on the
engine thread consumes them (**runtime-verified**: engine events open/close windows in `crates/ck-ui/src/lib.rs`).

## 2. Async work

```rust
// Runs on the engine thread; ends with the owner it was made under. Writes signals when done.
spawn(async move {
    let answer = rx.recv().await;              // tokio::sync channels work here (runtime-agnostic)
    quote.set(answer);
});
// timer(Duration), set_timeout(d, f), set_interval(d, f) are in the prelude.
// Work off the engine thread: background(..), blocking(..) (prelude).
// Platform main thread (AppKit status items etc.): run_on_main_thread(|| ..).await (element/ambient.rs:1753).
```
Sources: `element/ambient.rs:1705` (`spawn`), rust.md lines 150-158. **Never** use `tokio::time::*` on the
engine thread (no tokio runtime there); keep timers and tokio on the `ck-ipc` thread (`crates/ck-ui/src/ipc.rs`).

## 3. Elements and styles

```rust
view().flex_1().flex_col().items_center().justify_center().gap(px(10.0))
    .px(px(20.0)).py_3().pt_4().pb_2()          // p/px/py/pt/pb/m/mx/my/..., value or closure
    .w(px(320.0)).h(px(72.0)).min_w(px(100.0))  // sizes
    .rounded(px(10.0)).bg(move || theme().background)          // Hsla/Rgba/AdaptiveColor or closure
    .text_color(move || theme().foreground).text_size(px(14.0))
    .border_1().border_color(move || theme().border)           // border_t_1/border_b_1/border_r_1/...
    .opacity(move || if on() { 1.0 } else { 0.0 })
    .hover(|s| s.bg(move || theme().accent)).active(|s| s.opacity(0.6))  // style-refinement callbacks
    .font_weight(FontWeight::SEMIBOLD).font_family("monospace")
    .child(text("Hello").text_size(px(17.0)));
text(move || format!("Count: {}", count.get())).number_of_lines(1);   // reactive string
scroll().flex_1().child(view().children(rows));                        // element/host.rs:313
image("asset:/@ck-ui/logo.png").size(px(32.0));                        // element/builder.rs:3655
svg("data:image/svg+xml,<svg .../>");                                 // element/host.rs:420, feature "svg"
```
Sources: `element/builder.rs` (`view` 3634, `text` 3640, `image` 3655; `Styled` trait `element/style.rs:1511`),
gallery usage `examples/gallery-rs/native/src/shell.rs:155-357`. Colors: `rgb(0x0e72b4)`, `rgba(0xRRGGBBAA)`,
`hsl/hsla`, `AdaptiveColor::new(light, dark)`, `AdaptiveColor::rgb(light, dark)`, `.opacity(a)`, `Hsla::to_hex()`.

## 4. Presses and base controls (`nsh_base`, unstyled)

Each base component is a props struct + event enum; the macro generates **one setter per `#[prop]` field**
(snake_case = field name) and **one method per event** (`on_<snake_case_event>`):

```rust
button().px(px(20.0)).rounded(px(8.0)).bg(move || theme().primary)
    .disabled(false).selected(sel)                       // ButtonProps: disabled/selected/busy/expanded/...
    .on_press(move || count.update(|c| *c += 1))         // ButtonEvent::Press (also PressDown/PressUp)
    .child(text("Tap").text_color(move || theme().primary_foreground));
checkbox().checked(on).disabled(false).on_change(move |checked: bool| on.set(checked)); // CheckboxEvent::Change
switch().checked(on).on_change(move |checked: bool| on.set(checked));                  // SwitchEvent::Change
select().value(value_signal).placeholder("Choose")                                    // SelectProps
    .items(vec![SelectItem::new("a", "Alpha").group("Letters"), SelectItem::new("b", "Beta")])
    .on_change(move |value: Option<SharedString>| ..)      // SelectEvent::Change(Option<SharedString>)
    .on_query_change(|q: SharedString| ..).on_open_change(|open: bool, reason| ..);
tabs().child(tab().selected(move || tab.get() == 0).on_press(move || tab.set(0)).child(text("General")));
```
Sources: `crates/nsh-base/src/{button,checkbox,switch,select,tabs,tab}.rs` (props structs button.rs:9,
checkbox.rs:10, switch.rs:13, select.rs:234, tabs.rs:28/105; events button.rs:64, select.rs:427, tabs.rs:61).
The app styles them; the base draws nothing.

## 5. Text input (single-line and multiline): `nsh_core` `Input`

```rust
input().value(move || text.get()).placeholder("Search...").auto_focus(true)
    .multiline(true)                                   // multi-line (element/host.rs:878)
    .on_change(move |s: &str| text.set(s.to_owned()))  // host.rs:970
    .on_submit(move |s: &str| ..)                      // host.rs:979
    .keyboard_type(KeyboardType::Search).return_key_type(ReturnKeyType::Search)
    .submit_behavior(SubmitBehavior::Submit).caret(true);
```
Source: `crates/nsh-core/src/element/host.rs:786-979` (re-exported as `nsh_base::input`, `nsh_base::Input`).
**UNVERIFIED**: IME composition (Chinese input) in `Input` on Windows; the platform has `text_input.rs`,
`richedit.rs`, `window/characters.rs`, but nobody has typed CJK into it yet.

## 6. Images, SVG, fonts

- `image(src)`: `src` is `ImageSrc` = `From<T: Into<SharedString>>` (URI: `asset:/@crate/file.png`, `file:...`,
  `data:image/png;base64,...`, remote only with feature `net`) or `From<ImageAsset>` (`element/asset.rs:116-150`).
  **Bytes**: encode as a `data:` URL yourself; no raw-bytes constructor found (**UNVERIFIED** that none exists).
- `asset!("logo.png")` embeds at compile time (`ImageAsset { url: "asset:/@<crate>/logo.png", size }`);
  `registry.assets(assets!())` in `#[native_module]` ships them (`examples/gallery-rs/native/src/assets.rs`).
- `svg(src)` needs `nsh-core/svg` (we enable it via `nsh-platform-windows`'s `svg`).
- Fonts: `register_font(..)` (prelude), `FontAsset`/`asset!("fonts/X.ttf")`; theme `font-sans`/`font-mono` pick
  families by CSS list. **UNVERIFIED** end to end; the web UI used `quickcaps-funkey.ttf` and Source Code Pro.

## 7. Editor (`nsh_base::Editor`, feature `editor`)

`editor()` + `EditorProps` (`crates/nsh-base/src/editor/mod.rs`, exported under `#[cfg(feature = "editor")]`,
lib.rs:297-315). Off in our Cargo.toml. Enable with `nsh-base = { features = ["editor"] }` **and**
`nsh-platform-windows = { features = ["editor"] }` (the platform gates the parts it links). **UNVERIFIED** usage.

## 8. Theme

```rust
let theme = nsh_base::Theme::from_json(include_str!("../theme.json")).expect("valid theme");
platform::run_app(AppSource::Rust(Root::of::<App>().tokens(theme.into_tokens()).app_id(id)), ..);
// in components: theme() -> Arc<Theme> (reading subscribes)
.bg(move || theme().background).text_color(move || theme().muted_foreground)
theme().radius /* Points */, theme().font_sans /* Option<SharedString> */, theme().color("success"), theme().number("radius-card")
```
`theme.json` is shadcn `cssVars`: `{"cssVars":{"theme":{..both..},"light":{..},"dark":{..}}}` with CSS values
(`#0e72b4`, `oklch(..)`, `var(--primary)`, `6px`, `0.5rem`). Standard tokens: background, foreground, card, popover,
primary, secondary, muted, accent, destructive, border, input, ring, chart-1..5, sidebar-*, radius, font-sans,
font-mono; **any other name is an app token** (`theme().color("name")`). Ours maps README §5.
Sources: `crates/nsh-base/src/theme.rs:68,243,256,269,275,301`; rust.md lines 690-773.
Appearance: `AppOptions { appearance: Appearance::Dark }` + `Root::appearance(..)`; `dark()` (prelude) reads it
reactively. `AdaptiveColor` fields follow the appearance natively, so pin the appearance to `CK_THEME` (we do).

## 9. Windows (`nsh_core::element::desktop`)

```rust
use nsh_core::{desktop::{WindowAttributes, WindowKind, WindowLevel, WindowPointerEvents, WindowPosition,
                                 WindowFrame, QuitMode},
                 element::desktop::{window, open_window, current_window, set_quit_mode}};
let w = window()
    .id("preferences")                                   // one window per id; key of the saved placement
    .kind(WindowKind::Normal)                            // defaults for every attribute
    .parent("main")                                      // owner (dialogs/panels default to the opener)
    .default_size(size(px(1000.0), px(700.0)))           // content size, points
    .default_position(WindowPosition::Center)            // At(point) | Center | ParentCenter
    .title(move || title(locale.get()))                  // value | Signal | closure
    .attributes(overlay_attrs());                           // see below: no struct literal on non_exhaustive types
    .on_close_press(|reason: CloseReason| ..).on_open_change(|change: &OpenChange| ..)  // change.open / change.reason
    .content(|| view().child(text("...")));              // current_window() inside is this window
let r: Option<WindowRef> = open_window(w);               // from anywhere (handler, task). Same id open -> focuses it!

fn overlay_attrs() -> WindowAttributes {
    let mut a = WindowAttributes::default();              // non_exhaustive: assign fields, no `..default()`
    a.taskbar = Some(true);
    a.level = Some(WindowLevel::Floating);
    a
}
```
Sources: builder `element/desktop.rs:599-721`, `open_window` 987-1070, `current_window()` 209 ("the window the
calling code renders in; call it while rendering and keep the handle"), `main_window()` 191 (hidden host ref).

**WindowKind defaults** (`crates/nsh-core/src/desktop/window.rs:546-622`; `WindowAttributes::resolve(kind, &own)` merges overrides):

| kind | frame | resizable/movable | focusable | activate | close on | level | taskbar | notes |
|---|---|---|---|---|---|---|---|---|
| Normal | system | yes | yes | yes | press | Normal | yes | |
| Dialog | system | yes (no min/max) | yes | yes | press, **Escape** | Normal | **no** | owned by a visible app window, else ownerless (`app_window.rs:4113`) |
| Panel | system | yes (no min/max) | yes | **no** | press | **Floating** | no | "floating without activating" |
| Popup | **none** | no (no min/max) | yes | yes | press, **Escape, blur** | Floating | no | workspaces: all |
| Overlay | **none** | no | **no** | **no** | (closable: no) | **AboveDock** | no | transparent, pointer none, no shadow |

**WindowAttributes fields** (all `Option`; `..Default::default()` leaves untouched): title, title_bar
(TitleBarOptions{style: Default|Hidden, height, controls_offset, controls: System|App}), frame (Default|None),
min_size, max_size, aspect_ratio, size_to_content, resizable, movable, minimizable, maximizable, closable, focusable,
activate, close_on_press, close_on_escape, close_on_blur, level (Normal|Floating|AboveDock|DesktopIcon|ScreenSaver),
taskbar, workspaces, pointer_events (Auto|None|BoxNone), transparent, backdrop, shadow, capture, smooth_wheel, progress.
(`desktop/window.rs:479-538`; `desktop.rs:300-326` for WindowLevel/WindowFrameStyle.)

**WindowRef** (`element/desktop.rs:244-540`): `id()`, `state() -> Option<WindowState>` (mode, minimized, **visible**,
focused, bounds, ...; reading subscribes), `set(WindowAttributes)`, `show()` (restores when minimized; never activates
a window whose `activate` is false), `hide()`, `focus()` (show + front + focus), `close()`, `minimize()`, `restore()`,
`set_mode(WindowMode)`, `set_bounds(WindowFrame { x, y, width, height, animated })`, `set_placement(..)`, `center(None)`,
`request_attention(critical)`, `on_close_press(f)`, `on_focus_change(|focused|)`, `on_mode_change`, `on_bounds_change`,
`on_display_change`. Commands to a closed window do nothing.

**What Windows creates** (`crates/nsh-platform-windows/src/shell.rs:219-287`, test 1545-1559): Panel/Popup/Overlay →
`WS_EX_TOOLWINDOW` (no taskbar button unless `taskbar: true` → `WS_EX_APPWINDOW`); `focusable:false` →
`WS_EX_NOACTIVATE`; `pointerEvents:None` → `WS_EX_LAYERED|WS_EX_TRANSPARENT` (click-through); `pointerEvents:BoxNone` →
`WS_EX_LAYERED` and `crate::box_none` toggles `WS_EX_TRANSPARENT` by hit-test; shown with
`ShowWindow(hwnd, SW_SHOWNOACTIVATE)` (window.rs:1460); AboveDock/ScreenSaver levels set `WS_EX_TOPMOST` (shell.rs:891-899).

**Overlays need a capability.** `open_window` checks `capabilities.windows` (`element/desktop.rs:1020-1043` →
`access.rs:2876`): an **undeclared app gets `Capabilities::all()`, which has `overlay: false`** (`access.rs:1395-1417`),
so `WindowKind::Overlay` or `pointerEvents: None/BoxNone` is **refused** (only a `warn!`: "a window of kind `overlay` is
not granted ... (overlays need `overlay: true`)"). A pure-Rust app declares it on the root:
```rust
let mut caps = nsh_core::access::Capabilities::all();
let mut grant = nsh_core::access::WindowsGrant::default(); // non_exhaustive: assign, no struct literal
grant.overlay = true;
caps.windows = Some(grant);
Root::of::<App>().capabilities(caps)
```
(`element/component.rs:829`; the engine uses `root.capabilities_ref()` as the declared policy, `nsh-engine/src/lib.rs:302-311,
636-642`.) nsh.json equivalent: `"capabilities": {"windows": {"overlay": true}}` (access.rs:3292).
**runtime-verified**: with the grant, `--window=hud` opens a transparent, topmost, non-activating window.

**Quit mode.** `QuitMode::{Platform (Windows: quit on last close), LastWindowClosed, Explicit}`;
`set_quit_mode(QuitMode::Explicit)` from the root keeps the process alive with no windows (`element/desktop.rs:1150-1162`).
`Root::application(ApplicationOptions{..})` cannot mark it explicit from outside the crate (`quit_mode_set` is private,
`desktop.rs:87,113`; the engine ignores `quit_mode` without it, `nsh-engine/src/lib.rs:4003-4010`), so call
`set_quit_mode` in the root component (we do). Related: `quit()`, `on_app_quit(..)` (shutdown cleanup: `run_app` never
returns on Windows and `Drop` in `main` never runs, windows.md:167-174), `on_quit_request`, `on_last_window_closed`, `on_reopen`.

**Window model v2 (what our root relies on).** A root that does **not** declare `window()` renders into the hidden host
("the app host never shows", `core/tests/rust_windows.rs:2835`; `element/desktop.rs:182-190`); all user windows come
from `open_window()`. The core's `LiveWindows` registry is private, so keep your own `id → WindowRef` map and drop
entries in `on_open_change` when `!change.open` (`crates/ck-ui/src/windows/mod.rs`). Content is rebuilt each time a window opens.

## 10. Running the app (`nsh_platform_windows`)

```rust
use nsh_platform_windows as platform;
fn main() -> std::process::ExitCode {
    platform::run_app(
        platform::AppSource::Rust(platform::Root::of::<App>().tokens(theme.into_tokens()).app_id("com.cjk.quickcaps-ui")),
        platform::AppOptions { title: "QuickCaps".into(), app_id: "com.cjk.quickcaps-ui".into(),
                               size: (1000, 700), appearance: Appearance::Dark,
                               icon: None /* .ico path; we embed ours via build.rs */, ..Default::default() },
    )   // never returns on Windows: ends the process with exit(0/1) while the UI thread parks
}
```
Sources: `app.rs:124` (AppSource::{Rust, Bundle, DevServer}), `app.rs:165-260` (AppOptions: trace, fps, asset_base,
app_id, title, icon, size, transparent, skip_taskbar, appearance, limits, data_dir, cache, storage, notifications,
login_item, schemes, single_instance, file_types), `app.rs:744` (run_app). `Root` builders: `.tokens(..)`, `.app_id(..)`,
`.appearance(..)`, `.capabilities(..)`, `.main_window(MainWindowOptions)`, `.application(ApplicationOptions)`,
`.capabilities_json(&str)` (`element/component.rs:735-930`). `--nsh-unregister` must reach `run_app` if you parse
args (windows.md:175-181); we only read `--window=`.
**Resources**: embed manifest + icon + version as a `.res` via `cargo:rustc-link-arg-bins` (`crates/ck-ui/build.rs`,
`res/app.rc`, `res/app.manifest`; windows.md:140-165): `nsh-platform-windows` loads resource id 1 as the window class
icon; the manifest gives Common-Controls 6.0 and PerMonitorV2 DPI.
**UI sets**: `platform::set_ui_sets(vec![nsh_base::registry(), my_crate::registry()])`; the default is nsh/base's
*core* part only, "enough for a Rust app" (`app.rs:38-105`) — we keep the default.
`#[native_module("quickcaps/ui")] fn native(registry: &mut Registry) { registry.register::<App>(); }` generates
`pub fn registry() -> Registry` at the crate root (`crates/nsh-macros/src/native_module.rs`).
**Assets**: `AppOptions { asset_base: Some(AssetBase::Directory(path)) }` (`app.rs:173`, `image.rs:66`); the gallery
copies its registered assets next to the exe (`examples/gallery-rs/native/src/main.rs:47-68`).
nsh.json (`examples/gallery-rs/nsh.json`): name, id, icon{windows}, appearance, theme, rust ".", root "App", plus
`application.quitMode` and `capabilities` — read by `nsh run/package`, not by `run_app`.

## 11. Testing

```rust
// [dev-dependencies] nsh-testing = { version = "=0.12.0", default-features = false }, nsh-engine = "=0.12.0"
let mut app = nsh_testing::Headless::start(nsh_engine::EngineConfig::new(Root::of::<App>())).unwrap();
app.wait_for("Count: 0").unwrap(); app.press("Tap").unwrap(); app.screen().texts(); // screen.rs:2940
```
`nsh_testing::Headless` (default features: no QuickJS) runs the root on the real engine without a window
(`headless/mod.rs:628`); `open_window` returns `None` there (logs "windows ... open on the desktops only").

## 12. Runtime-verified on this machine (Phase 0, 2026-12-31)

`QuickCapsUI.exe --window=preferences` → visible `NshWindow` "快键 QuickCaps 偏好设置", content 1000×700
(frame 1016×739), `ex=0x00200100` (window + appwindow); the host window (titled with `AppOptions.title`,
"QuickCaps") stays `vis=False`; log `已连接到引擎 ws://127.0.0.1:<port>/ws?token=…` (port/token came from
`socket.json`, no env), then the engine pushed `/qxf/locale` (`界面语言切换: zh-CN`).
`--window=hud` → `NshWindow` "HUD" at (7,0)-(327,72) = exactly 320×72, frameless,
`ex=0x082800A8` = `TOPMOST|LAYERED|NOACTIVATE|TRANSPARENT|TOOLWINDOW|NOREDIRECTIONBITMAP`; foreground window
unchanged. `--window=which-key` → 460×300, same flags; with the pointer over the card the style becomes
`0x08280088` (TRANSPARENT cleared = clickable), over the empty margin or outside it is `0x082800A8`
(click-through). A GDI screen grab shows the card composited translucently over VS Code with CJK text fine.
Note: a process started from a non-foreground parent (our test shell) cannot take the foreground on Windows,
so the "foreground unchanged" check is only meaningful together with `WS_EX_NOACTIVATE` for overlays.

## 13. Gotchas we hit (Phase 0)

1. `open_window` on an already-open id **focuses** it — never use it to "show" an overlay; keep refs and call `show()`.
2. Overlays are silently refused without `capabilities.windows.overlay` (only a `warn!` in the log).
3. `WindowAttributes`/`Capabilities`/`WindowsGrant` are `#[non_exhaustive]`: from another crate **no struct literal at
   all, not even `..Default::default()`** (E0639). Use `let mut a = WindowAttributes::default(); a.taskbar = Some(true);`
   (rust.md:182-184 does the same).
4. `#[native_module]` must sit on a crate-root free `fn(registry: &mut Registry)`; `#[component]` fn names become
   **unit structs** — `Preferences()` is a compile error, `preferences()` is the element constructor.
5. rc.exe resolves resource file names against the **current dir**: copy `.rc/.manifest/.ico` into `OUT_DIR` first.
6. `tokio::sync::{mpsc, oneshot, broadcast}` await fine on the NSH executor (**runtime-verified**); `tokio::time` does not.
7. Calling `open_window` (or writing any signal) **inside a component body** logs "a signal was written in a component
   body ... it makes the graph run again from inside a run" (debug builds). Open windows from a `spawn`ed task or a
   listener; we open the startup window in `spawn(async move { open_startup(..) })`.
8. `pointerEvents: BoxNone` on the window is not enough for see-through margins: a root view that fills the window
   takes the pointer everywhere. Mark the root view `.pointer_events(PointerEvents::BoxNone)` too (as
   `windows/stub.rs` does) — then only views that take the pointer are clickable (**runtime-verified** above).
9. Windows gives overlays `WS_EX_NOREDIRECTIONBITMAP` + DirectComposition; `GetWindowLongPtr` sampling is the way to
   check flags — `Get-Process .MainWindowHandle` is set for overlays too, but `cua`/`listApps` do not list ownerless
   tool windows (and delegated agents cannot get cua app approval); a GDI `CopyFromScreen` grab works instead.
10. The engine pushes `/qxf/locale` right after the WS handshake; `locale::apply` is idempotent and writes the
    signal every time — **wrong for a `global` signal: it is made with `SignalEquals::Never`, so every write notifies, even an
    equal one** (see §19.3; `apply` now writes only when the locale changed).

## 14. Phase 1 (HUD / toast / which-key, 2026-12-31): patterns we verified

1. **Timers on the engine thread.** `spawn(async move { timer(Duration).await; .. })` works *nested inside an
   already-`spawn`ed task* (every poll runs under the owner again, `element/ambient.rs:1763-1788`), so the App root
   task can schedule follow-ups such as the toast auto-hide. `set_timeout(d, f)` is the same thing with
   `Owner::current()`. Still no `tokio::time` there. **Headless**: `Delay` follows the engine clock; `run_for(d)`
   needs a manual clock: `let mut c = EngineConfig::new(root); c.clock = nsh_core::time::Clock::manual(SystemTime::now()).with_frames();`
   before `Headless::start(c)` (**runtime-verified** in `windows/toast.rs` tests).
2. **Per-window data via broadcast.** Window content is rebuilt on every open, so the component body does
   `spawn(follow(state))` where `follow` is `async`: `ipc::handle().request(..)` for the initial status, then
   `let mut rx = handle.subscribe(); loop { match rx.recv().await { Ok(v) => .., Err(Lagged(_)) => continue,
   Err(Closed) => break } }` writing a `global::<State>()` signal; the task is owned by the window and dies with it.
   **runtime-verified** against the live engine: the engine's `/qxe/debug/ipc-log` lists our `/qxe/key-sequence/status`
   and `/qxe/layer-stack` requests, and its `EVT_SHOW_WINDOW` opened our which-key (`引擎要求显示窗口: which-key (show)`).
3. **Headless state injection.** Signals are written on the engine thread only, so a test component `spawn`s a task
   that awaits a `tokio::sync::mpsc::UnboundedReceiver<State>` taken from a static; the test stores the receiver and
   sends *before* `Headless::start`, so the first poll finds the message (no cross-thread wake needed). Never share
   that static between parallel tests. `#[component]` works on a fn inside `mod tests`; `Root::of::<TestRoot>()`
   mounts it. Assertions: `app.wait_for("<exact text>")`, `app.shows(..)`, `app.screen().texts()` (CJK fine,
   ` ApproxTextEngine`).
4. **Children.** `each(..)` returns *one* `AnyElement` → `.child(each(..))`; `.children(iter)` takes any
   `IntoIterator`, so `Option<AnyElement>` is a conditional child (`children(opt)`, never `child(opt)`).
   `FluentBuilder::when(cond, |view| ..)` is decided once (good for "last row without border").
5. **Fonts / text.** `font_family(impl IntoReactive<SharedString>)` takes **one** family (no CSS list): we use
   `theme().font_mono` or `"Consolas"` — **wrong for Windows: the backend splits a comma stack and uses the first installed
   family (§19.4)**. `TextShadow { color: Color (From<Rgba>/From<Hsla>), offset_x, offset_y, radius: Points }`
   through `Styled::text_shadow([..])` (prelude). `Hsla` fields are `h/s/l/a` (`.alpha(a)` is a *setter*).
   `AdaptiveColor::rgb(light, dark)` / `.opacity(f)`; `theme().color("text-mute")` for app tokens.
6. **Placement.** `default_position(WindowPosition::Center)` puts which-key at exactly the screen centre (460×300 →
   `(730,390)-(1190,690)` on 1920×1080); overlays without it open at `(7,0)`. All three keep
   `ex=0x082800A8` (TOPMOST|LAYERED|NOACTIVATE|TRANSPARENT|TOOLWINDOW|NOREDIRECTIONBITMAP) and leave the foreground alone.
7. **Capturing overlays.** `Graphics.CopyFromScreen` (plain `SRCCOPY`) can omit the DComp overlays — blank grabs
   at (7,0) while the centred which-key captured fine. `BitBlt(.., SRCCOPY|CAPTUREBLT)` includes them, and
   `PrintWindow(hwnd, PW_RENDERFULLCONTENT=2)` captures an overlay's own content (transparent background) reliably.
   `WindowFromPoint` skips layered/transparent overlays (it returns the window below).
8. **Engine-side gotcha for tests.** `ui_running()` only knows the engine's *own child* UI, so `/qxe/utils/show-window`
   while a manually started NSH UI is connected also spawns the installed Tauri UI; both receive the events, and
   `EVT_WINDOW_ACTION close` can arrive twice (the Tauri side re-reports it) → window actions must stay idempotent.

## 15. Phase 2a (preferences shell + form widgets, 2026-12-31): what we verified

1. **Runtime appearance switching works on Windows.** `set_color_scheme(Appearance)` (prelude; `element/ambient.rs:1653`)
   → `Action::Appearance` → `Core::set_appearance` → `MountItem::Appearance` → `nsh-platform-windows/src/system.rs:336`
   (`set_appearance` re-reads the environment, then `environment_applied` → title bar via `shell::set_color_scheme`,
   backdrop refresh, chrome repaint). `Appearance::System` resolves against the registry key
   `HKCU\...\Themes\Personalize\AppsUseLightTheme` (`system.rs:246`) and follows `WM_SETTINGCHANGE`
   (`settings_changed`). `AdaptiveColor` styles repaint with it, nothing to re-subscribe. **runtime-verified**: a UI
   launched without `CK_THEME` (dark) went **light**, title bar included, the moment `load_all` applied the saved
   `general.theme = "system"` on a light-mode machine; `CK_KEEP_THEME=1` skips that apply (screenshots of dark).
   `theme.rs` now has `parse_pref` / `appearance_for` / `apply`; `PrefsState::apply_settings` only reports
   "theme changed" because `act()` panics outside a runtime (`executor().expect(..)`, `ambient.rs:362`) — keep
   `set_color_scheme` on the engine thread (spawn / listener), out of pure model code.
2. **Alert / confirm dialogs**: `nsh_base::alert_dialog()` (no feature gate) → `.title/.description/.cancel(id,label)/
   .destructive(id,label)/.action(id,label).show()` returns an `AlertDialogAnswer` (a `Future`) →
   `Ok(AlertDialogResult { action: Some(id), .. })`. On Windows NSH draws it itself as a card over the window that raised
   it, else the focused / first window (`mount.rs:957`, `system.rs:3733`); themed, no Win32 TaskDialog. Helpers:
   `preferences::settings::{alert, confirm}`.
3. **Inputs**: `input()` is `nsh_base::input` (the prelude exports only the `Input` type); `.placeholder(impl
   IntoReactive<String>)` (convert `SharedString` with `.to_string()`), `.placeholder_color` / `.caret_color` take
   `impl Fn() -> Hsla` → `move || color(theme().foreground)` (prelude `color`, resolves for the appearance) or
   `color(widgets::mute()())`.
4. **Base controls are really unstyled**: `nsh_base::select` is a composite that expects the app to style and place
   its trigger / list (`crates/nsh-base/src/select.rs:546`). We built view-based toggle / checkbox / dropdown in
   `preferences/settings.rs` (dropdown list: `.relative()` parent + `.absolute().top(..).z_index(10)` child,
   `.shadow([BoxShadow { color: rgba(..).into(), .. }])`).
5. **Type-level gotchas**: closures passed to several setters are not `Clone` → `Rc<dyn Fn(..)>` and clone the Rc;
   `impl Fn() -> String` handed to `text()` needs `+ 'static`; one `impl IntoReactive<SharedString>` parameter cannot
   mix closure types → take `Reactive<SharedString>` (`.into_reactive()`); `Signal::update`'s closure returns `()`
   (use an outer `let mut`); `futures_util::try_join` takes two futures (nest for four).
6. **Headless testing gotchas** (`nsh-testing`): `EngineConfig.viewport` is the root size — the default is narrow, so a
   `flex_1` row label next to a wide trailing control (segmented control, three number fields) is laid out at zero
   width and `screen().texts()` omits it; set `config.viewport = size(px(1000.0), px(700.0))`. On the default (manual)
   clock `wait_for` advances virtual time and gives up at once, so a `spawn`ed task's `signal.set` after mount never
   re-renders (values built by `text(closure)` in a component body are taken at build time): inject test state
   **synchronously in the root component's body** (`rx.try_recv()` before building the view; NSH logs a debug line
   about writing a signal in a body, harmless in tests). Split the view (`shell()`) from the data task (`follow`) so the
   test root can mount the view without the follow task.
7. **Translation order** (ck-core table + our `preferences/l10n.rs`): ck-core has punctuation-level entries (`（` → ` (`)
   that would cut our longer entries, and our short words (`设置`) would cut its long ones → `translate_exact` (core) →
   our longest-first substring table → core `translate` for what is left.
8. **Screenshots of a Normal window**: `EnumWindows` by PID also returns the hidden host window (class `NshWindow`,
   titled with `AppOptions.title`, `vis=False`) → match the title; `SetWindowPos(hwnd, 0, 0, 0, w, h, 0x0016)`
   (NOMOVE|NOZORDER|NOACTIVATE) resizes a resizable window so the whole scroll area fits one `PrintWindow(h, dc, 2)`.

## 16. Phase 2b (键位 / 高级 / 应用规则 tabs, 2026-12-31): what we verified

1. **Dropdown popups are `overlay()`s now** (`settings::popup_list`, used by `select` / `select_named`). Pattern:
   `let trigger = element_ref();` (prelude; `executor()` inside, so call it in a component body),
   `.element_ref(&trigger)` on the trigger view, then `when(open, move || overlay().anchor(&trigger)
   .placement(Placement::Bottom).align(Align::Start).offset(px(2.0)).on_press_outside(move |_: &Point<Points>| open.set(false))
   .child(card))` (`element/host.rs:303`, `host.rs:1422-1562`; the core places it, `core/overlay.rs`). The
   `ElementRef` is `Copy`; the anchor is resolved when the overlay mounts, so the trigger is already mounted.
   **runtime-verified** (apps + schemes tabs): the list opens 2px under the trigger, left-aligned, over the rows
   below; picking an option runs `on_change` and closes it. On Windows NSH shows the overlay in **its own popup
   HWND** (same process): `WindowFromPoint` over the list returns a different hwnd and `PrintWindow` of the main
   window does **not** include it — grab the screen (`Graphics.CopyFromScreen` of the window rect) to see it.
   The trigger does not count as "outside" (`on_press_outside`), so pressing it again just toggles.
2. **Why not `absolute + z_index`** (the Phase 2a list): the real engine hits children by `stack_rank`
   (z_index, sticky — `core/measure.rs:1500`, test 1999), but `nsh-testing`'s screen does not model `z_index` at
   all (`nsh-testing/src/screen.rs::hit_in`: header items, sticky cells, then reverse tree order), so a list that
   overlaps later siblings fails `press` with *"… is covered: a press there reaches `view:N`"*. Overlays are hit
   first in that model, so `app.press("<option text>")` works and so does a press elsewhere (`on_press_outside`
   closes the list and that other control still gets its press). Bonus: an overlay is outside the scroll view's
   clip, a z-index list was not.
3. **Headless press gotchas**: `press(text)` needs exactly one match — while the list is open the trigger and the
   selected option carry the same text, so press the trigger text only when closed, option texts only when open;
   `screen().texts()` is `Vec<&str>` (`*t == "✓"`, and `texts[i + 1]` is the row after the tick).
4. **Legacy `stripJsonc` quirks kept on purpose** (`advanced::strip_jsonc`, tested against the regexes): block
   comments are stripped inside strings too (`"e": "/* x */"` → `"e": ""`), a `//` counts as a comment unless the
   char before it is `:` (so `http://a//b` is cut at the second `//`), `.` never eats `\r`, and
   `,(\s*[}\]])` → `$1` means **the whitespace and the bracket stay** (`[1, 2, , ]` → `[1, 2,  ]`; scanning continues
   after the bracket, which is the same as continuing after the comma). The first port dropped the bracket and
   the text after it — serde_json then reported "expected `,` or `]`" at the line of the next key.
5. **Sending a real click to an NSH window** (for runtime checks without `cua`): `PostMessage(WM_LBUTTONDOWN)` is
   ignored — the Windows backend reads `WM_POINTER*` (`nsh-platform-windows/src/input.rs:508`). What works:
   foreground it (`keybd_event(VK_MENU)` down/up, then `SetForegroundWindow`, `BringWindowToTop`), check
   `GetForegroundWindow() == hwnd` and that `WindowFromPoint` at the target is our hwnd (or its popup),
   `SetCursorPos` to the client point (`ClientToScreen`), then `SendInput` **down and up only**. Do not pass
   pixel coordinates with `MOUSEEVENTF_ABSOLUTE` (they are 0..65535 normalized; one such click landed at the
   screen's top-left corner). Put the cursor back afterwards. Helper: `target\ck-click.ps1` (not in git).
6. **Multiline `Input`** (`nsh_base::input().multiline(true).readonly(b).spell_check(false).auto_correct(false)`
   in `settings::text_area`): the keymap editor (min 300 / max 420) shows the whole `keymap.jsonc` in monospace
   with its own scrollbar and the dark code background; the read-only log box is selectable (**runtime-verified**
   for the editor; the log box only compiles — nobody pressed 查看引擎日志).
7. `reveal_path(path) -> Answer<Result<(), String>>` (prelude, `element/ambient.rs:1080`) is NSH's
   "show selected in Explorer"; 配置文件夹 calls it with the path from `/qxe/config/path` and falls back to
   `/qxe/config/reveal`. **UNVERIFIED at runtime** (would pop up Explorer on the user's desktop).
8. **Window placement persists**: the preferences window came back at 1016×1620 after an earlier tall capture
   (NSH saves the placement per window id), so do not assume 1000×700 in screenshots; `SetWindowPos(.. 0x0016)`
   still resizes it.
9. Engine values the tabs were compared with (read-only `/qxe/config`, `/qxe/app-rules`, `/qxe/config/status`):
   `general.key_sequence_timeout_ms=1200`, `tap_timeout_ms=250`, `experimental_actions=false`; one layer
   `QuickCaps 1.0 (Windows)` with 76 items (first: `cx-.` → `shift-ctrl-right`, `cx-0` → `activate_window` slot 10);
   `app-rules` → `{"layers":[]}` (empty state); status valid. The screenshots show exactly these.

## 17. Phase 3 (速查表 / 键盘图 / 剪贴板历史 / 关于 / 应用规则 windows, 2026-12-31): what we verified

1. **Image from a data URL** (`image("data:image/png;base64,..")`) works at runtime: the clipboard thumbnails
   rendered with `.max_w_full().max_h(px(110.0)).rounded(px(6.0)).object_fit(ResizeMode::Contain)` and kept their
   aspect ratio — `core/text_measure.rs::image_size` clamps the natural width by the style's max limits and derives
   the height from the ratio. Nothing to enable; `ImageSrc: From<T: Into<SharedString>>`, a `String` goes straight in.
2. **Focus at mount**: `nsh_base::input().auto_focus(true)` ("Focused when it appears", `host.rs:935`) focuses the
   input when the window opens — the caret shows in the PrintWindow capture of the cheat sheet, a Panel shown with
   `SW_SHOWNOACTIVATE`. `ElementRef::focus()` (`element/element_ref.rs:516`, prelude `element_ref()` +
   `.element_ref(&r)`) is the imperative variant for later. **Typing for runtime checks**: `SendInput` keystrokes
   (`KEYEVENTF_UNICODE` and plain VK codes) never reached the input, even with `GetForegroundWindow() == hwnd` and the
   caret showing (probably dropped as injected input on the way — QuickCaps' `WH_KEYBOARD_LL` hook? unverified);
   `PostMessageW(hwnd, WM_CHAR, ch, 1)` (what `nsh-platform-windows/src/keymap.rs` tests do) is delivered to the
   focused input and ran `on_change` → signal → re-render (**runtime-verified**: typed `cx-0` → tag `1 / 76 条`, one
   row). `SendInput` mouse down/up still works on views (`on_press`), as in Phase 2b.
3. **Tooltips**: `Interactive::tooltip(impl IntoTooltip)` (`element/builder.rs:2104`; `AnyElement` is `IntoTooltip`,
   `builder.rs:2022`) wraps the content in a core-made hint overlay (`Tag::Overlay`, `OverlayProp::Hint(500 ms)`,
   `Placement::Top`, pointer-events none) that the core shows while the pointer rests on the element
   (`core/overlay.rs:1997-2042`) and hides on leave / press. The content is drawn as it is → style it yourself (we draw
   a popover card: `theme().popover` bg, 1px border, radius 4, shadow). **runtime-verified** on the keyboard map:
   hovering a bound key for ~1 s showed「发送按键 ctrl-left」above it, in **its own popup HWND** (`WindowFromPoint`
   over the tip returned another hwnd) → `PrintWindow` of the main window does not include it, a screen grab does.
   Headless: the hint overlay is not laid out until shown, so its text is not in `screen().texts()`.
4. **Headless `screen().texts()` omits input placeholders** (use `screen().matches("text:<placeholder>")`, as the
   preferences tests do) and hidden overlays.
5. **Panel windows with `taskbar: true`** (cheat-sheet / keyboard-map / clipboard) open centred with
   `ex=0x00040108` (WINDOWEDGE|APPWINDOW|TOPMOST) and leave the foreground alone when launched from our shell (which
   cannot take the foreground anyway, §12). `SetWindowPos(.. 0x0016)` grows them for one tall capture (clipboard
   476×1620 showed 24+ rows); NSH saves the placement per window id, so resize back before exiting.
6. **The engine pushes `/qxf/locale` right after the handshake**, so a `CK_LOCALE=en-US` launch is switched back to
   zh-CN within ~100 ms: English texts can only be checked by unit tests (or with no engine).
7. Type-level: `BoxShadow { offset_x, offset_y, blur, spread, color, inset }` — every field required (`effects.rs:461`);
   `Styled::basis(..)` (not `flex_basis`); `nsh_core::geometry::relative(0.45)` for percentage `max_w`; a module-level
   `fn color(..)` shadows the prelude's `color(AdaptiveColor) -> Hsla` (`element/ambient.rs:428`, private module) →
   import it under an alias: `use nsh_core::prelude::color as resolve_color;`.
8. **Keyboard map layout**: the legacy flattened 60 key names into a 14-column CSS grid (rows 3–5 misaligned); we keep
   each legacy row as one grid row and give the wide keys spans (enter / shift 2, space 6, bottom ctrl 2) so every row
   sums to 14 (`windows::keyboard_map::ROWS`, tested against the legacy key list). Hint overlays need the action cloned
   into the closure (`&Value` borrowed from the state does not live `'static`).
9. Engine comparison (read-only routes ↔ `ui.log`): `/qxe/commands` 76 items in 1 layer ↔ `速查表: 76 条键位，1 个层`;
   `/qxe/config` base layer `QuickCaps 1.0 (Windows)` with 76 bindings, 37 of them on grid keys ↔ `键盘图: 基础层 …，76 条绑定，
   37 个键高亮` (the screenshot highlights match); `/qxe/clipboard/list {limit: 80}` → 80 items (34 images, 2 with
   thumbnails) ↔ `剪贴板历史: 80 条（图片 34，缩略图 2）`. The UI log never records clipboard contents.
10. Pre-existing NSH debug warning seen with the apps window (same in preferences): "a signal was written in an effect
    at preferences/apps.rs:283" (the tab's draft-sync effect; debug builds only). Not touched here.

## 18. Phase 4 (命令面板 / 编辑键位 / IPC 调试, 2026-12-31): what we verified

1. **Keys while an `Input` has the focus.** On Windows a focused single-line `Input` keeps every editing key to
   itself: ancestor `on_key_down` listeners only hear function keys and Tab (`nsh_core::keyboard::input_passes_key`,
   `keyboard.rs:208`; platform `keyboard.rs:578 passing_field`), and `Input::on_key_press` is emitted only for
   `Backspace` / `Enter` / `Escape` (`nsh-platform-windows/src/text_input.rs:5648, 5680, 5695` — the doc also
   promises ArrowUp/ArrowDown, the Windows backend does not send them). Window dispatch order (`input.rs:2250`):
   shortcuts → system → **keymap** (`crate::keymap::key`) → raw `on_key_down` + capture rules → … → `text_input::key`
   → `app_window::escape` (closeOnEscape) → navigation → scroll → tab. So the palette binds its keys with the app
   keymap: `on_key_with("down"|"up"|"enter"|"escape", KeyOptions { when: When::Always, ..Default::default() }, |_: &str| ..)`
   in the component body (prelude; `When` is `nsh_core::keymap::When`). `When::Auto` would not fire — named keys count as
   `edits_text()` (`keymap.rs:490`); with `Always` the binding runs before the input, so the caret does not move and a
   Popup's Escape-close never happens (Escape hides the pad instead, as legacy). **runtime-verified**: `PostMessageW(hwnd,
   WM_KEYDOWN/WM_KEYUP, VK_DOWN)` twice moved the highlight to row 3, five VK_UP presses clamped at row 0, VK_ESCAPE left
   the HWND alive but invisible. Headless: bindings are kept but nothing fires them; test the selection logic directly.
2. **Clipboard write API exists**: `set_clipboard_text(text) -> Answer<ClipboardWrite>` (prelude, `element/ambient.rs:903`;
   Windows backend `system.rs:5059+`). `Answer<T>` is a `Future<Output = T>`; `ClipboardWrite::{Written, Failed, Requested}`
   (Requested = platform does not say). Await it in a `spawn`. 复制 JSON uses it (**UNVERIFIED at runtime** — nobody pressed
   复制 JSON on the user's desktop; it would overwrite their clipboard).
3. **Polling pattern** (IPC 调试): three tasks `spawn`ed from the component body, all owned by the window:
   `loop { refresh(state).await; timer(Duration::from_secs(2)).await; }`, `loop { rx.changed().await; state.update(..) }`
   on a `tokio::sync::watch` (`ipc::subscribe_requests`) and the usual `broadcast` event loop. No `tokio::time` anywhere.
   **runtime-verified**: the window showed `界面 1 条 · 引擎 150 条` within 4 s, matching `/qxe/debug/ipc-log {limit:150}`
   (150 items) read with a PowerShell ClientWebSocket; the UI's own `/qxe/environment` row sat between the engine rows
   at the right timestamps (engine `at_ms` converted with `now - uptime_secs*1000 + at_ms`).
4. **Scroll metrics / follow**: `scroll().element_ref(&r).on_scroll(|e: &ScrollEvent| ..)` gives `offset`, `content_size`,
   `size` (prelude `ScrollEvent`; points are `Points(f32)`, `.0`), so legacy's `scrollHeight - scrollTop - clientHeight
   < 40` is `e.content_size.height.0 - e.offset.y.0 - e.size.height.0 < 40.0`; `ElementRef::scroll_to_end(false)`
   (`element_ref.rs:713`) is the auto-scroll. An `effect` on a signature of the row set schedules `set_timeout(40 ms, ..)`
   so the command goes out after the new rows are laid out. `ElementRef` has `measure()` / `measure_scroll_position()`
   (async) but no scroll-offset getter, hence the event. **UNVERIFIED at runtime** (needs wheel input).
5. **Multiline `Input` does not wrap** long lines (no wrap prop anywhere in nsh-core); the read-only detail / result panes
   use a wrapped mono `text` in a scroll box (`ipc_debug::pre_box`) instead of `settings::text_area` — not selectable,
   but readable. The editable composer body stays an `Input`; `settings::text_area_placeholder` is the new placeholder
   variant.
6. **Datalist-like field**: `settings::combo_field(value, placeholder, &'static [&str], width, on_change)` — text field +
   ▾ trigger whose `overlay()` lists only the suggestions containing the current text (case-insensitive) inside a
   `scroll().max_h(220)` (`popup_list`'s own card is not scrollable, 45 routes would be clipped). **UNVERIFIED at
   runtime** (opening it needs a click; headless covers the filtering).
7. **Headless gotchas**: input *values* are not in `texts()` (placeholders are not either); `screen().input_text("text:…")`
   or `matches("text:…")` match an input's text or placeholder. A `text:` value that starts with `/` is parsed as a regex
   (`/pattern/flags`, nsh-testing `selector.rs:73`) — write `text:/qxe\\/environment/` or anchor with `^`. `Point::new(x, y)`
   and `geometry::size(..)` build a `ScrollEvent` for unit tests. serde_json's map is sorted (no `preserve_order`), so
   `ipc_brief` of a multi-key object is not in insertion order (JS `JSON.stringify` is) — irrelevant for display.
8. **Popup focus**: `--window=command-pad` from our shell stays out of the foreground (`ex=0x88` = TOPMOST|TOOLWINDOW, 680×520
   at (620,264), title 命令面板, caret visible in the search box); the OS keeps whatever was focused. Prev-window capture
   (`command_pad::capture_prev`, run in the component body before the pad activates) found `None` in that scenario; the
   "opened from preferences" case was not exercised (needs a `/qxf/window/action` push) — unit-level only.
9. **Runtime click gotcha**: the IPC window rebuilds its rows every 2 s (`dynamic`), so a SendInput down/up that straddles a
   rebuild is lost; one of three row clicks did not select. Not an app bug (legacy re-painted every 2 s too).
10. **Engine values compared** (read-only): `/qxe/commands` 76 items in 1 layer `QuickCaps 1.0 (Windows)` ↔ `命令面板: 76 条命令`
   and the list; `/qxe/config` 1 enabled layer ↔ `编辑键位: 1 个启用的层`; `/qxe/debug/socket-sessions` → `#1 ws tauri://localhost`
   (origin is the engine's default for a WS client) ↔ the sessions panel; `/qxe/environment` `socket_port=58071` ↔
    `ws://127.0.0.1:58071/ws?token=***`. The debug window's own two poll routes never enter the UI log (`ipc::QUIET_ROUTES`).

## 19. Phase 5 (cleanup & polish, 2026-12-31): what we verified

1. **`close_on_blur` on Popups.** `WindowKind::Popup` closes on press, **Escape and blur** (§9 table) — a menu's semantics. The
   legacy command palette stayed open when the user clicked another app, so `command-pad` sets `close_on_blur: Some(false)`
   (`windows::command_pad_stays_open`) and keeps Escape. Unit-tested on the resolved attributes
   (`command_pad_keeps_open_when_it_loses_focus`).
2. **"a signal was written in an effect"** (`reactive.rs::warn_write`: debug builds only, once per signal and site). Both sites
   now derive instead of write:
   - `preferences/apps.rs`: the layer pick is `linked_signal(move || layer_names.get().first()..)` over a `computed` names list —
     NSH's prescribed replacement (reactivity.md: "Use it in place of an effect that writes a signal"). A memo notifies only
     when its result changes, so the per-second tick (another field of `PrefsState`) does not re-run it; the user's pick holds
     until the list really changes, then resets to the first entry (what the legacy re-rendered form did too).
     **`linked_signal` / `LinkedSignal` are not in the 0.12.0 prelude**: `use nsh_core::element::linked_signal;`.
     `LinkedSignal<T>` is `Copy` with `get / with / get_untracked / set / update`; `set` holds "until `f`'s sources change, then
     `f()` replaces it, even when it is equal to the old result".
   - `preferences/keymap.rs`: the editor draft is a derived value (`Draft { raw: Memo<String>, edited: Signal<Option<String>>,
     base: Signal<String> }`, text = `edited.get().unwrap_or_else(|| raw.get())`), written only by the editor's `on_change`
     listener and by `resync()` after the page's own actions; the old `effect` comparing previous / new raw (`draft_sync`) is
     gone, the pure decisions are `edited_after` (input equal to raw = clean) and `keep_hint`. Headless test
     `keymap_tab_mounts_and_follows_a_reload` (injected state + manual clock + `run_for`).
   **runtime-verified**: `ui.log` for `--window=command-pad`, `preferences` with `CK_TAB=apps` / `CK_TAB=keymap` and
   `--window=ipc-debug` has no `signal was written` line any more.
3. **A pre-existing panic this exposed: "a signal always holds a value"** (`element/reactive.rs::read_any`), logged as
   `ERROR [js] …keymap::Keymap failed` on every keymap-tab open since Phase 2b (nobody grepped ui.log for ERROR). Cause:
   `Signal::update` **takes the value out of the node** while its closure runs (`take_signal_value` → `UpdateGuard` puts it back
   on drop), and `store::load_all` called `s.apply_env_locale()` inside `state.update(..)`, which writes the locale signal — a
   `global` (`SignalEquals::Never`, every write notifies) — so every reader of `state` (the keymap tab's layer table, in a
   `dynamic`) re-ran synchronously and read a value-less node. Fix: `locale::apply` writes only when the locale changed, and
   `load_all` applies the environment locale after the `update` (`state.with_untracked(..)`). **Rule: never write a signal
   inside another signal's `update` closure.** **runtime-verified**: keymap tab opens with zero WARN / ERROR lines now.
4. **Fonts work at 0.12.0** (**runtime-verified**, A/B screenshots). The engine's `Engine::register_font` setup hook is not
   reachable from `run_app` (no `setup` in `AppOptions`), and registry `FontAsset`s (`asset!("fonts/X.ttf")`) are loaded from an
   on-disk `asset_base` (`nsh-engine/src/lib.rs:4152,5594`), i.e. packaged apps. What works for an exe-embedded font is the
   prelude's `register_font(data: impl Into<Vec<u8>>) -> Answer<Result<String, String>>` (`element/ambient.rs:1019`) awaited in
   a `spawn`ed task on the engine thread before the startup window opens. It answers the font's **internal** family name
   (`text::font_family`: typographic name 16, else name 1). `crates/ck-ui/assets/fonts/quickcaps-funkey.ttf` answers **`capslox`**
   — the legacy `quickcaps-funkey` was only the CSS @font-face alias — so `theme.json` names `capslox`; Source Code Pro (variable)
   answers `Source Code Pro`. Registration: DirectWrite in-memory loader + custom collection (`text.rs::add_font`) and GDI
   `AddFontMemResourceEx` (for RichEdit inputs); the font cache is cleared. Tokens `font-sans` / `font-mono` are comma stacks:
   the core makes `font-sans` the default text font (`Core::set_default_font`, laid out again when tokens change), and the
   Windows backend splits a stack and uses the first installed family, custom fonts first, with a DWrite fallback chain for
   missing glyphs (`nsh-platform-windows/src/text.rs::family_names` / `resolve_family`) — so `font_family(..)` **does** take a
   CSS list on Windows (§14.5 corrected); CJK falls back to Microsoft YaHei. Headless: `ApproxTextEngine` refuses custom fonts
   ("this text engine does not support custom fonts"), so headless tests can only check the stack strings; a registration
   after the first frame re-measures (`Core::fonts_changed`).
5. **Release profile is fine with NSH**: `cargo build --release -p ck-ui` (opt-level=s, lto, codegen-units=1, panic=abort,
   strip) builds in ~4.5 min, `QuickCapsUI.exe` = 11.1 MB (11,659,264 bytes); the release binary opens the preferences window, registers both
   fonts and logs `已连接到引擎`. `cargo build -p ck-ui`: no warnings; `cargo test --workspace --locked`: 157 passed
   (ck-core 39 + ck-engine 23 + ck-ui 95).
6. **Tooling**: `makensis` v3.13 is at `..\tools\nsis\Bin\makensis.exe` (build.ps1's fallback path), not on PATH. Compiling
   the stripped `QuickCaps.nsi` through a wrapper (`!include "..\installer\QuickCaps.nsi"` + an overridden `OutFile`, run with
   `/NOCD /V2` from `installer\`) into `target\ck-setup-compile-test.exe` works (5.2 MB with the final exes) and touches no process.
   Test scripts (`tests/*.ps1`) can only be parser-checked here (`Parser::ParseFile`), never executed: `Start-TestEngine` kills
   every QuickCaps process and the user's daily-driver engine was running.

## 20. Idle exit + launching the engine (post-migration follow-up)

- **Tasks spawned inside a window's `on_open_change` (or any window-owned listener) die with the window.**
  Our first idle-quit timer was `spawn`ed from `on_open_change` → it logged "timer started" and then never
  fired, because the window's component tree (the task's owner) was disposed right after. Long-lived work
  belongs to the root component: the window callback only pushes a request into an `mpsc` channel, and a
  task spawned by the root (`App`) loops on `requests.recv()`.
- **A root-owned task is woken with no visible window** — by engine events (verified: `/qxe/utils/show-window`
  after all windows were closed reopened the window within 2 s) and by a `tokio::sync::oneshot` fired from the
  `ck-ipc` thread (`ipc::sleep`). So "UI process alive with zero windows" is a usable state; we use it to
  delay quitting (`CK_UI_IDLE_SECS`=180, `CK_UI_HIDDEN_IDLE_SECS`=420 when only hidden overlays remain).
- `set_quit_mode(QuitMode::Explicit)` + `quit()` from `nsh_core::element::desktop`; `nsh.json`
  `application.quitMode: "explicit"` for `nsh run`. Headless: `QUITTING` is an `AtomicBool` so tests on
  another thread can observe it; `IdleHost` builds its own channel because the real one is process-global.
- `tasklist /FI "IMAGENAME eq QuickCaps.exe" /FO CSV /NH` + `CREATE_NO_WINDOW` is enough to avoid a second
  engine (two engines = two global hooks). Engine lookup mirrors the engine's `ui_exe_path`: `CK_ENGINE_PATH`
  → own dir → sibling `target\{release,debug}` → `%LOCALAPPDATA%\Programs\QuickCaps`.
- Headless `run_for` advances frame by frame but the first poll of a freshly spawned task may happen at the end
  of the first `run_for`; assert only outside the uncertain window (see `idle_tests`).

## 21. UI redesign + review fixes (2026-12-31): what we learned

1. **`view()` defaults to a column.** The legacy-ported code often wrote `view().h(26).items_center()`
   expecting a row. That centers horizontally only, so text and segment labels stuck to the top. Every fixed-height
   control now spells out `.flex_row().items_center()` (or `.justify_center()` in a column) and text carries an
   explicit `line_height`. The empty-circle / chevron / close icons were `● ▾ × ✓ ›` characters before; they are now
   inline SVG with `stroke='currentColor'`, tinted by `.text_color()` (works on the native canvas path as well as
   the text), and they centre cleanly because the icon box has an exact size.
2. **AdaptiveColor follows NSH's appearance, but the saved preference has to be applied globally.** Only
   `preferences::store::follow` used to call `theme::apply`; launching the UI with `--window=cheat-sheet` (or any
   non-Preferences window) left it in the startup `CK_THEME` appearance forever. The root `App` now fetches
   `/qxe/user-settings` once before opening the first window and applies `general.theme`; if the engine is not up yet
   it retries in a root-owned task. The startup window is opened after that first attempt so its first frame is right.
3. **A global signal notifies on every write.** `PrefsState` is a `global` (`SignalEquals::Never`): its once-per-second
   `tick` update re-ran the old `effect` draft sync and reset number fields / toggles while the user was typing.
   The fix is `let saved = computed(...); let draft = linked_signal(move || saved.get()...);` — the memo only notifies
   when the saved value really changes. The same `computed + linked_signal` pattern replaced the effect-written drafts
   in `settings::number_field` / `text_field_with`. Regression: `advanced::headless::editing_a_number_survives_the_per_second_state_tick`.
4. **Timers belong to their task's owner.** `toast::show` used to `spawn(timer(...).await; hide("toast"))` from a button
   handler, so closing the preferences window (or switching tabs) within the toast duration killed the hide timer and
   left the overlay on screen. Toast hide requests now go through a channel to a root-owned loop, the same pattern as
   idle quitting. The idle loop also re-reads pending requests after waking, so an earlier hide can no longer make the
   process quit immediately after the last window closes.
5. **Subscribe before the initial fetch.** Every `follow` that did `fetch().await; let mut rx = subscribe()` could drop
   events arriving in between (which-key, HUD, cheat sheet, clipboard, command pad, edit keymap, app info, keyboard map).
   They now subscribe first, then fetch. Scheme / App Rules tabs additionally retry every 2 s while `error` is set, so
   the offline banner's "start engine" path recovers without switching tabs.
6. **Toast position fallback.** `WindowPosition` only has `At / Center / ParentCenter` (the `BottomRight` name belongs to
   `ResizeEdge`). The UI fallback toast now computes the primary work area with Win32 `SPI_GETWORKAREA` +
   `GetDpiForSystem` (logical points) and uses `WindowPosition::At` with a 16pt margin. Native engine toasts are
   unaffected.
7. **Don't translate twice.** `settings::alert` / `toast` translate their input; callers that pass `tr_format(...)` or
   engine error strings should use `alert_raw` / `toast_raw` instead (the substring table would run over dynamic values,
   including paths or names). Alert dialog titles now go through `l10n::translate("快键 QuickCaps")`.
8. **Fonts.** The body stack is now `Segoe UI, Microsoft YaHei UI, sans-serif`, the mono stack starts with
   `Cascadia Mono`; `capslox` / Source Code Pro remain embedded and registered as fallbacks. The Windows backend picks
   the first installed family from a comma stack and falls back per glyph, so CJK in Segoe UI resolves to YaHei.
9. **Testing the draft reset.** Headless `type_text` appends at the caret, so typing `"0"` at the end of `1200` gives
   `12000`; `Clock::manual(now).with_frames()` + `run_for` advances the simulated state tick deterministically.
10. **Mini windows draw only the inner title bar.** The cheat sheet / clipboard / keyboard map / edit keymap / About
    windows used to show both the system title bar and the card's own header + close button. They now set
    `WindowFrameStyle::None` + `transparent: true` + `TitleBarOptions { style: Hidden, controls: App }` and
    `resizable: false`; the card's header has `.window_drag(true)` so dragging the header moves the window while
    buttons with press handlers still receive clicks. The inner close button hides the window (the window is not
    destroyed); Alt+F4 / taskbar close still closes it normally. `preferences` / `apps` / `ipc-debug` keep the
    system title bar because their pages have no second close button.
11. **Clip the window itself to rounded corners.** Even with `transparent: true`, some rendering/fallback situations
    can leave the window's rectangular background visible in the corner square. The mini windows now also set a
    Win32 window region (`CreateRoundRectRgn` + `SetWindowRgn`, radius 12pt — slightly smaller than the card's 14pt
    so the card border and its antialiasing stay inside) via `windows::apply_round_region`. The native HWND is
    found with `EnumWindows` by current PID + localized window title; since the HWND may appear slightly after
    `show()`, a short background retry loop applies it. The region is re-applied on display change; the cache keyed by
    window title avoids repeated calls while dragging.
