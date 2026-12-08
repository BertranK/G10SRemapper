[한국어](README.md) | [English](README.en.md)

# G10SRemapper

A **driverless Windows tray button remapper & bilingual (Korean / English) standalone GUI** for the **G10S Pro BT 2.4G adapter (`VID_1915&PID_1025`)** and compatible BLE/USB air-mouse remotes.

---

## Key Features

- **Driverless Single Binary & ~0% Idle CPU**:
  - Runs from a single standalone `G10SRemapper.exe` built purely with Rust `std` and Win32 FFI (no kernel drivers, external runtimes, or dependencies).
  - **On-Demand Low-Level Hooks with Deferred Unhook**: When no buttons are mapped or remapping is paused, `WH_KEYBOARD_LL` and `WH_MOUSE_LL` hooks are completely uninstalled. When exiting Detect Mode or reverting a mapping while a button is still held, hooks remain installed until the trailing `WM_KEYUP` / `WM_LBUTTONUP` / `WM_RBUTTONUP` is swallowed to prevent click or context-menu leaks.
  - **Blocking HTTP + Long-Polling UI**: Keeps idle CPU usage at 0% without 50Hz timers while synchronizing state immediately between the tray icon and the Web GUI.
- **100% Passthrough by Default**:
  - Out of the box, the default profile has **0 button mappings** — every remote button passes straight through to Windows untouched.
  - Only buttons you explicitly remap are intercepted; reverting any button (or resetting the profile) immediately restores zero-overhead passthrough.
  - Switching between Korean and English never alters, clears, or adds any button mappings.
- **Per-Channel Driverless Input Handling (v0.4.0)**:
  - **Consumer (`MI_03&COL02`)**: Non-VK Consumer HID buttons (`Mic 0x00CF`, `OK Gyro OFF 0x0041`) are handled directly on the Raw Input thread with zero hooks. BLE Mic (`0x0221`) and VK-translated Consumer buttons use a pre-warmed device cache plus up to ~30ms Raw Input + Hook correlation to suppress only target remote inputs (failing open safely on timeout).
  - **Keyboard (`MI_02` — Arrows, PgUp/PgDn, DEL, Light/Menu `VK 0x5D`)**: When explicitly mapped, intercepted at 0ms directly in `WH_KEYBOARD_LL` with consistent DOWN/UP suppression (zero context-menu leaks); unmapped `Passthrough` keys stay 0% hooked. In Detect Mode, `WM_KEYUP` is suppressed for target remote key presses.
  - **Mouse (`MI_03&COL01` — Gyro ON Left/Right Click)**: Tracked via Raw Input `last_active_mouse_is_target` only when Detect Mode or a mouse mapping is active, enabling 0ms interception and suppression of clicks and right-click menus during Detect Mode and mapped usage.
- **1:1 Transparent G10S Pro BT Overlay UI + Bilingual Tray Sync + DPI-Invariant Auto-Fit (v0.4.1 – v0.4.2)**:
  - Styled after Apple macOS dark mode with an OpenAI-aligned typography stack inside a compact balanced window, featuring an exact 1:1 transparent-background **G10S Pro BT** product render with pixel-aligned button hotspots, floating mapping badges, and a compact 3-button bar below for `Back (Long · Home)` and `Gyro ON Left/Right Click`.
  - **Isolated App Profile & DPI-Invariant Window Auto-Fit (v0.4.2)**: Launches the Chromium `--app` window using a dedicated profile (`%LOCALAPPDATA%\G10SRemapper\app-profile`, `--no-first-run --disable-sync`) so regular browser windows never hijack window geometry and first-run/sync modals never appear; reopening focuses/restores the existing `"G10S Remapper"` window instead of spawning duplicates. After initial render, `POST /api/window/fit` + Win32 `SetWindowPos` automatically fits the outer window size once to the measured content height across 100%–200%+ Windows display scaling, eliminating wasted bottom whitespace.
  - Includes a clickable **Active Mappings Summary** card, a collapsible **Hardware-Unsupported Buttons** strip, and full GUI keyboard shortcuts (**`Ctrl+1/2/3`**, **`Ctrl+Tab`/`Shift+Tab`**, **`Ctrl+D`** / **`Esc`**, **`Ctrl+R`**, **`Ctrl+T`/`Ctrl+Enter`**, **`Ctrl+P`**, **`Ctrl+Backspace`**, **`Ctrl+K`**, and **`Ctrl+S`** — all preserved as recordable inputs whenever Shortcut Recording is active).
  - **Stable Tab-Switch Layout & Dark Scrollbars (v0.4.4)**: Applies `color-scheme: dark`, `scrollbar-gutter: stable`, 8px macOS-style dark scrollbars, single-row header protection, and dedicated per-tab grid/scroll containers (`minmax(0, 1fr)`, `overflow-wrap: anywhere`) across Profiles and Live Input Monitor so switching tabs never causes horizontal header jumps, outer double scrollbars, or hotspot drift.
- **Double-Press & Software Long-Press Multi-Trigger Remapping (v0.5.0)**:
  - **Up to 3 Triggers per Button**: Configure independent actions for **Single Press**, **Double Press**, and **Long Press** on any supported button (`Consumer`, `Keyboard MI_02`, or `Mouse`).
  - **0ms Single-Only Fast-Path & 0% Idle CPU Timer**: Buttons without Double/Long mappings execute immediately at 0ms with zero timers registered. When a multi-trigger deadline is active, a single `Mutex + Condvar` background thread handles timing and sleeps infinitely (`0.00%` CPU) whenever idle.
  - **`Light / Menu` Tip (`Single = Ctrl + E`, `Double = Enter`)**: Since G10S remote firmware consumes a long-press on the `Light` key internally for LED backlighting, assigning `Ctrl + E` to **Single Press** and `Enter` to **Double Press** unlocks two actions on the same button. Even when `Single` remains `Passthrough`, hooks automatically activate and safely replay native input (`MAGIC_EXTRA` + `KEYEVENTF_EXTENDEDKEY`) if a double-press does not follow.
  - **Software Long-Press & Timing Controls**: Buttons that emit press/release events to Windows (`OK`, `Mic`, `Play / Pause`, etc.) fire their Long Press action immediately once held for `long_press_ms`. Customize `double_press_ms` (default `280ms`, `150–600ms`) and `long_press_ms` (default `450ms`, `250–1500ms`) under **Profiles & Settings**.
  - Toggle **`한국어 | EN`** in the header bar at any time to switch 100% of the Web GUI (including `2.4G 어댑터` ↔ `2.4G Adapter` and `기본` ↔ `Default` display), Windows system tray tooltip, and tray context menu live without mutating saved mappings.
- **UI Polish (v0.5.1)**: Unifies the trigger color language (`Single` = blue · `Double` = yellow · `Long` = orange) across the trigger segment dots, on-remote mapping chips, summary chips, and monitor badges, and renders `2×`/`Long` color tags on the remote overlay chips. A subtle **`⌨ Shortcuts`** chip at the right end of the tab row reveals all 11 GUI shortcuts in a hover/focus popover (no extra window height), and Korean/English layouts now share pixel-identical heights.
- **Profile Copy-From-Source · One-Click Row Clone · Button Context Menu · Trigger UX (v0.5.2)**:
  - **Copy-from-Source & One-Click Row Clone**: Under **Profiles & Settings**, choose **`Copy from`** (`Empty Profile (Passthrough)` or any existing profile with mapping counts) to deep-copy `Single`, `Double`, and `Long` trigger maps into a new profile, or click **`Copy`** directly on any profile row to clone it immediately with an auto-generated unique name (`Copy`, `Copy 2`).
  - **Trigger Tab Persistence & Long-Press Segment Hiding**: Switching between buttons now preserves your selected trigger slot (e.g., staying in **Double Press** while mapping multiple keys in sequence). Buttons whose hardware/firmware cannot emit software long-press signals (`Light / Menu`, `Back (Short)`, `Back (Long · Home)`) hide the **Long Press** tab cleanly (showing an equal 2-column **Single Press** | **Double Press** bar) to avoid confusion.
  - **Right-Click Button Context Menu**: Right-click any supported remote hotspot, secondary variant card, or summary chip to open a macOS-style dark context menu for 1-click **`Copy <Trigger>`**, **`Copy All Triggers`**, **`Paste Settings`**, **`Reset Current Trigger`**, and **`Reset All on Button`** (automatically suppressed while Detect Mode or Shortcut Recording is active).
- **Dedicated `MI_02` Keyboard Isolation via Inbox Windows `WinUSB` (v0.6.0)**:
  - **0% Main Keyboard Impact & 0ms Latency**: Isolates strictly the target `&MI_02` keyboard interface (`USB\VID_1915&PID_1025&MI_02`) using Microsoft's signed inbox `winusb.inf` without touching `MI_00` (audio) or `MI_03` (mouse/consumer).
  - **Zero `WH_KEYBOARD_LL` Hook for `MI_02` Keys & Automatic Fallback**: When WinUSB isolation is active, `MI_02` keys (Arrows, `PgUp`/`PgDn`, `DEL`, `Light / Menu`) are completely removed from the keyboard hook mask regardless of Single/Double/Long mappings — your main keyboard sees 0% hooks and 0ms delay. If WinUSB is not installed or the receiver is unplugged, G10SRemapper automatically falls back 100% to driverless HID mode.
  - **Asynchronous Overlapped `WinUsb_ReadPipe` (`0.00%` Idle CPU) & Full Usage `0x07` Typematic**: Waits cleanly via `FILE_FLAG_OVERLAPPED` + `WaitForMultipleObjects`, forwards unmapped `MI_02` keys directly via `MAGIC_EXTRA` `SendInput` with standard hold repeat, and drops back to `INFINITE` idle wait on key release.
  - **1-Click GUI Switch & Elevated CLI**: Toggle **`Enable Isolation (0% Main Kbd)`** / **`Restore Default HID`** under **Profiles & Settings → Target Device VID/PID List**, or run `--install-mi02-winusb` / `--restore-mi02-hid` (Windows 11 Driver Signature Enforcement compliant, no reboot required).
  - Persists `"language": "ko" | "en"` in `%APPDATA%\G10SRemapper\config.json` (backward-compatible with older configs, defaulting cleanly to `"ko"`).

---

## Hardware Compatibility

- **Primary Target**: G10S Pro BT 2.4G USB receiver (`VID_1915&PID_1025`), exposing `MI_02` (Keyboard), `MI_03&Col01` (Gyro Mouse), and `MI_03&Col02` (Consumer Control).
- **Bluetooth Low Energy (BLE) & Custom Remotes**:
  - Add any USB (`vid_XXXX&pid_YYYY`) or BLE (`vid&XXXXXX_pid&YYYY` — lower 16-bit hex extracted automatically) `VID:PID` under **Profiles & Settings → Target Device VID/PID List**.

---

## Quick Start & Windows Autostart

1. Build or download `G10SRemapper.exe` and launch it:
   - Normal launch opens the tray icon and opens the standalone Edge/Chrome/Brave `--app` GUI window.
   - Use `--minimized` to start quietly in the system tray without opening the window.
2. **Enable Autostart**: Right-click the tray icon → **Start with Windows**, or check **Start with Windows** in the GUI top bar (registers `G10SRemapper --minimized` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`).
3. **Clean Uninstall**:
   1. Uncheck **Start with Windows** in the tray menu or GUI, then select **Exit**.
   2. Delete `%APPDATA%\G10SRemapper` and `G10SRemapper.exe`.

---

## GUI Usage Guide

![English Main GUI](docs/screenshots/gui-main-en.png)

### 1. Tray Launch & Opening Settings

- Launch `G10SRemapper.exe` to start the background remapper and open the GUI window.
- Closing the browser app window keeps the remapper running in the system tray. **Left-click** the tray icon (or run `G10SRemapper.exe` again) to focus/restore the existing window or reopen settings.
- Use **`Ctrl+1`** (Button Remapping), **`Ctrl+2`** (Profiles & Settings), and **`Ctrl+3`** (Live Input Monitor) to switch tabs quickly (while Shortcut Recording is active, `Ctrl+1/2/3` are recorded as key combos as expected).
- **Right-click** the tray icon for quick controls: **Open Settings**, **Switch Profile**, **Pause Remapping** / **Resume Remapping**, **Start with Windows**, and **Exit**.
- The top-left status badge shows **Adapter Connected (N interfaces)** when your target receiver or BLE remote is active.

### 2. Selecting a Button (Click or `Detect Button`)

- Click any physical button directly on the **G10S Pro BT Layout** product image on the left, or choose **`Back (Long · Home)`**, **`OK (Gyro ON · Left)`**, or **`Back (Gyro ON · Right)`** in the compact bar directly below it. You can also **right-click** any supported button, variant card, or summary chip to open a quick context menu for copying, pasting, or resetting that trigger or all triggers on the button.
  - **Blue outline + pill badge**: Button currently has an active remapping.
  - **Yellow outline**: Button currently selected in the editor.
  - Editing a Keyboard (`MI_02`) button shows either the green **`WinUSB Direct Isolation Active: Your main keyboard has 0% impact.`** banner or the shared-HID reminder with a quick **`Enable WinUSB isolation in Profiles & Settings →`** jump link.
- Not sure which button maps to which code? Click **`Detect Button`** (turns pulsing green **`Listening...`**) and press the physical button on your G10S remote to jump directly to it (clicks, right-click menus, and target `WM_KEYUP` context menus are suppressed while listening).
- Buttons marked **Unsupported** (`Power (IR)`, `Mouse Gyro`, `Backlight`) operate internally on the remote or via IR and do not transmit PC HID signals; clicking them on the image displays the reason and automatically expands **Hardware-Unsupported Buttons** at the bottom right.

### 3. Multi-Trigger Slots (`Single` · `Double` · `Long`), Shortcut Recording, Testing & Saving

![Button Action Editor and Shortcut Recorder](docs/screenshots/gui-editor-ko.png)

1. Choose the trigger slot at the top of **Button Action Editor** (**`Single Press`**, **`Double Press`**, or **`Long Press`** — mapped slots display a blue/yellow/orange dot indicator). Your active trigger tab persists when clicking between buttons, and buttons that do not support software long-press at the hardware/firmware level (`Light / Menu`, `Back (Short)`, `Back (Long · Home)`) hide the **Long Press** slot to show a clean 2-way **Single** | **Double** bar.
   - **`Light / Menu` example**: Save `Ctrl + E` under **Single Press** and `Enter` under **Double Press** to unlock two actions even though remote firmware uses long-press internally for LED backlighting.
2. Choose an action type:
   - **Passthrough** / **Key Shortcut** / **Mouse Action** / **Media Key** / **Launch App** / **Block (Ignore)**
3. For **Key Shortcut**, click **`Record Shortcut`** and press your desired key combination directly (supports `Hangul`, `Hanja`, `F1`–`F24`, punctuation, and `Esc` to cancel), or configure **Modifiers** (`Ctrl`, `Shift`, `Alt`, `Win`) and **Main Key (Manual)** / `VK_0x...` hex codes manually.
4. Unsaved edits display an amber **`Unsaved Changes`** badge next to the active slot summary.
5. Click **`Test Action`** to test-fire the draft action for the selected trigger slot once without touching the remote.
6. Click **`Save & Apply (Ctrl+S)`** to atomically write `config.json` and hot-reload the hook/Raw Input engine instantly (**`Revert to Passthrough (Ctrl+Backspace)`** clears only the currently selected trigger slot).

### 4. Reverting, Profiles, Target VID/PID & Live Input Monitor

![Live Input Monitor and Connected Devices](docs/screenshots/gui-monitor-devices-ko.png)

- **Revert to Passthrough**: Click **`Revert to Passthrough`** to restore a single button's native behavior, or **`Reset All`** to clear all mappings in the active profile.
- **Profiles & Settings Tab**: Create a new empty profile or pick a **`Copy from`** source profile to deep-copy all 3 trigger maps (`Single`, `Double`, `Long`), 1-click **`Copy`** any profile row with automatic unique naming, rename/switch/delete profiles, export/import `config.json`, and tune **Multi-Trigger Timing Settings** (`double_press_ms` `150–600ms`, `long_press_ms` `250–1500ms`).
- **Target Device VID/PID List & `MI_02` WinUSB Isolation**: Add custom USB (`vid_XXXX&pid_YYYY`) or BLE (`vid&XXXXXX_pid&YYYY`) entries, and use the **`MI_02 Keyboard Isolation (WinUSB)`** bar (**`Enable Isolation (0% Main Kbd)`** / **`Restore Default HID`**) to isolate or restore only the `MI_02` keyboard interface via UAC elevation with zero reboot.
- **Live Input Monitor Tab**: Inspect all enumerated Raw Input interfaces and `Direct WinUSB` (`MI_02`) status, and monitor live `HID`/`VK` events (including the `WinUSB (MI_02)` channel) with `[Single]` / `[Double]` / `[Long]` trigger tags and applied actions.

### 5. Switching Between 한국어 and English

![Korean Main GUI](docs/screenshots/gui-main-ko.png)

- Click **`한국어`** or **`EN`** in the header bar at any time.
- The GUI, tray tooltip (`G10S Remapper (Active) [Profile]`), and tray menu localize immediately and persist `"language"` in `config.json` without modifying any mappings:

```json
{
  "version": 1,
  "language": "en",
  "active_profile": "Default",
  "double_press_ms": 280,
  "long_press_ms": 450,
  "profiles": [
    {
      "name": "Default",
      "mappings": {
        "key_menu": { "type": "shortcut", "modifiers": ["ctrl"], "key": "E" }
      },
      "double_press_mappings": {
        "key_menu": { "type": "shortcut", "modifiers": [], "key": "Enter" }
      },
      "long_press_mappings": {}
    }
  ]
}
```

(`"double_press_ms"` accepts `150..=600` and `"long_press_ms"` accepts `250..=1500`. Existing `v0.4.x` `config.json` files without the new fields load cleanly with defaults `280` / `450` and empty maps.)

### 6. GUI Keyboard Shortcuts

| Shortcut | Action | Scope & Safeguards |
| :--- | :--- | :--- |
| `Ctrl+S` | Save & immediately apply the current button action | Global |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | Switch to **Button Remapping** / **Profiles & Settings** / **Live Input Monitor** | Global (outside text inputs) |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Cycle tabs forward (`0→1→2→0`) / backward (`0→2→1→0`) | Global (outside text inputs) |
| `Ctrl+D` | Toggle **Detect Button** (switches to Tab 1 if needed when enabling) | Global (outside text inputs) |
| `Esc` | Cancel **Shortcut Recording** or immediately stop **Detect Button (`Listening...`)** | While recording or listening |
| `Ctrl+R` | Switch to **Key Shortcut** and start **Record Shortcut** (blocks browser reload) | Global (skips unsupported buttons; records `Ctrl + R` while recording) |
| `Ctrl+T` / `Ctrl+Enter` | Run **Test Action** once on the current draft (`Ctrl+T` blocks new tab) | **Button Remapping** tab (outside text inputs) |
| `Ctrl+P` | Toggle **Pause / Resume Remapping** (blocks browser print dialog) | Global (outside text inputs) |
| `Ctrl+Backspace` | Immediately **Revert to Passthrough** for the selected button | **Button Remapping** tab (never hijacked inside text inputs) |
| `Ctrl+K` | Clear the live HID / input event log | **Live Input Monitor** tab (outside text inputs) |

- **Shortcut Recording Priority**: While **Record Shortcut** is active, only plain `Esc` cancels recording; every other combination (`Ctrl+D`, `Ctrl+R`, `Ctrl+T`, `Ctrl+Enter`, `Ctrl+P`, `Ctrl+Tab`, `Ctrl+Shift+Tab`, `Ctrl+Backspace`, `Ctrl+K`, `Ctrl+S`, `Ctrl+1/2/3`) is captured directly as the remapped remote shortcut instead of triggering a GUI command.
- **IME-Independent & Input-Safe**: Shortcuts match physical `e.code` so they work regardless of Korean/English IME state, and text fields (`<input>`, `<textarea>`, `contentEditable`) preserve standard editing such as `Ctrl+Backspace` word deletion.

---

## Supported G10S Pro BT Buttons

| Category | Button Name | Interface / Code | Default Behavior |
| :--- | :--- | :--- | :--- |
| Consumer (Raw HID / BLE) | **Mic (2.4G / BLE)** | `MI_03&COL02` / `0x00CF` (BLE `0x0221` / `VK 0xAA`) | Passthrough |
| Consumer (Raw HID) | **OK (Gyro OFF)** | `MI_03&COL02` / `0x0041` | Passthrough |
| Consumer (VK Translated) | **Back (Short)** | `MI_03&COL02` / `0x0224` (`VK 0xA6`) | Passthrough |
| Consumer (VK Translated) | **Back (Long · Home)** | `MI_03&COL02` / `0x0223` (`VK 0xAC`) | Passthrough |
| Consumer (VK Translated) | **Play / Pause** | `MI_03&COL02` / `0x00CD` (`VK 0xB3`) | Passthrough |
| Consumer (VK Translated) | **Mute** | `MI_03&COL02` / `0x00E2` (`VK 0xAD`) | Passthrough |
| Consumer (VK Translated) | **Vol +** | `MI_03&COL02` / `0x00E9` (`VK 0xAF`) | Passthrough |
| Consumer (VK Translated) | **Vol -** | `MI_03&COL02` / `0x00EA` (`VK 0xAE`) | Passthrough |
| Keyboard | **Arrows ↑ / ↓ / ← / →** | `MI_02` / `VK 0x26, 0x28, 0x25, 0x27` | Passthrough |
| Keyboard | **PgUp / PgDn** | `MI_02` / `VK 0x21, 0x22` | Passthrough |
| Keyboard | **DEL / Backspace** | `MI_02` / `VK 0x08` & `VK 0x2E` | Passthrough |
| Keyboard | **Light / Menu** | `MI_02` / `VK 0x5D` (`AppsKey`) | Passthrough |
| Mouse | **OK (Gyro ON · Left Click)** | `MI_03&COL01` / Mouse Left | Passthrough |
| Mouse | **Back (Gyro ON · Right Click)** | `MI_03&COL01` / Mouse Right | Passthrough |

### Hardware-Unsupported Buttons (Explained in UI)

- **Power (IR)**: Infrared-only button; no signal reaches the USB/2.4G HID receiver.
- **Mouse Gyro Toggle**: Handled internally by remote firmware to switch air-mouse mode on/off without emitting a PC HID button event.
- **Backlight (Long-press Light)**: Controls the remote's internal LED backlight directly with no PC HID event.

---

## Supported Action Types

1. **Passthrough**: Forwards the native button input unmodified (0ms bypass).
2. **Key Shortcut**: Live shortcut recording plus manual selection (`F1`–`F24`, `Hangul`, `Hanja`, punctuation, `VK_0x...`).
3. **Mouse Action**: Left Click, Right Click, Middle Click, Back (XButton1), Forward (XButton2), Scroll Wheel Up, Scroll Wheel Down.
4. **Media Key**: Play / Pause, Previous Track, Next Track, Stop, Volume +, Volume -, Mute.
5. **Launch App**: Execute an application path or shell target with optional command-line arguments.
6. **Block (Ignore)**: Silently swallows the button press on target remote devices only.

---

## CLI Diagnostics & Build from Source

### Build & Test (Requires Rust MSVC Toolchain on Windows)

```powershell
cargo test
cargo build --release
```

Produces a single self-contained executable at `target\release\G10SRemapper.exe`.

### CLI Flags

```powershell
# Launch tray app + open GUI window
.\target\release\G10SRemapper.exe

# Start silently in the system tray
.\target\release\G10SRemapper.exe --minimized

# Enumerate Raw Input devices and inspect VID_1915&PID_1025 interfaces
.\target\release\G10SRemapper.exe --list-devices

# Run built-in self-diagnostics (config defaults, HTTP server, token auth, hot-reload, language API)
.\target\release\G10SRemapper.exe --self-test

# (Admin) Bind inbox WinUSB driver strictly to target USB MI_02 keyboard interface (no reboot)
.\target\release\G10SRemapper.exe --install-mi02-winusb

# (Admin) Restore target USB MI_02 interface back to Windows inbox HidUsb driver (no reboot)
.\target\release\G10SRemapper.exe --restore-mi02-hid
```

---

## Troubleshooting

- **Remote not detected**:
  - Run `.\target\release\G10SRemapper.exe --list-devices` to inspect connected USB/BLE `VID:PID` values and add them under **Profiles & Settings → Target Device VID/PID List**.
  - For BLE paths (e.g., `vid&01620a_pid&0407`), the lower 16-bit hex IDs are extracted automatically.
- **Shortcuts ignored in elevated apps (e.g., Task Manager)**:
  - Windows UIPI prevents standard-privilege processes from injecting input into elevated windows. Run `G10SRemapper.exe` as administrator if needed for elevated targets.
- **Need to disable all mappings immediately**:
  - Right-click the tray icon → **Pause Remapping**, or use **Revert to Passthrough** / **Reset All** in the GUI.
