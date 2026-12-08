<div align="center">

# G10SRemapper

**Driverless Single-EXE Button Remapper & 10-Language GUI for G10S Pro BT (2.4G / BLE) Remotes**

![Windows 10/11](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0A84FF?style=flat-square&logo=windows)
![Pure Rust](https://img.shields.io/badge/Pure%20Rust-0%20External%20Crates-EA580C?style=flat-square&logo=rust)
![Languages](https://img.shields.io/badge/Languages-10%20Supported-16A34A?style=flat-square)
![Version](https://img.shields.io/badge/Release-v0.8.1-2563EB?style=flat-square)

**English** · [한국어](README.ko.md) · [Download Latest Release (v0.8.1)](https://github.com/BertranK/G10SRemapper/releases/latest)

<img src="docs/screenshots/gui-main-en.png" alt="G10SRemapper v0.8.1 English Main GUI" width="960" />

</div>

---

## Key Features

- **Driverless Single-EXE**: Runs from a standalone `G10SRemapper.exe` with zero external crates or runtimes, `~0%` idle CPU, and `100%` zero-latency passthrough by default
- **Simple / Advanced Options Toggle**: Keeps the default UI clean and uncluttered, revealing manual key binding, VID/PID targets, timing settings, and the live monitor only when `Advanced` is switched on
- **1-Click `MI_02` WinUSB Isolation**: Separates only the remote's keyboard interface (`MI_02`) onto Windows' inbox `winusb.inf` so your main keyboard has `0%` hook impact (auto-falls back to HID when disabled)
- **3 Triggers per Button + Context Menu**: Independent `Single Press · Double Press · Long Press` slots on a 1:1 visual remote overlay with right-click copy/paste/reset actions
- **Top-10 Languages Live Switching (`en` Default in v0.8.1)**: Starts in English (`en`) out of the box and switches GUI + tray menus live via the frosted-dark dropdown (`English` · `한국어` · `日本語` · `简体中文` · `繁體中文` · `Español` · `Deutsch` · `Français` · `Português` · `Русский`)
- **High-DPI Icons & Live Input Monitor**: Per-Monitor V2 icons, isolated `--app` window sizing, Raw Input interface inspector, and real-time event monitor

## Quick Start (3 Steps)

1. **Launch `G10SRemapper.exe`** — Creates the system tray icon and opens the standalone GUI window in English by default (start hidden with `--minimized`).
2. **Pick a Button & Action** — Click a button on the remote diagram (or press `Ctrl+D` to detect), select a trigger, and record a shortcut (`Ctrl+R`) or choose mouse/media/launch/block.
3. **Save & Apply (`Ctrl+S`)** — Hot-reloads immediately without restarting and persists to `%APPDATA%\G10SRemapper\config.json`.

## Screenshots

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/screenshots/gui-lang-dropdown-en.png" alt="Orca-Style 10-Language Frosted Dropdown (English)" width="100%" />
      <br /><sub><b>10-Language Frosted Dropdown</b> — Live GUI &amp; tray localization</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/screenshots/gui-editor-en.png" alt="Multi-Trigger Editor & Shortcut Recorder (English)" width="100%" />
      <br /><sub><b>Multi-Trigger Action Editor</b> — Double/Long slots &amp; MI_02 banner</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/screenshots/gui-profiles-mi02-en.png" alt="Profile Cloning & MI_02 WinUSB Isolation (English)" width="100%" />
      <br /><sub><b>Profiles &amp; MI_02 WinUSB Isolation</b> — 1-click clone &amp; timing</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/screenshots/gui-monitor-devices-en.png" alt="Connected Interfaces & Live HID Event Monitor (English)" width="100%" />
      <br /><sub><b>Live HID Monitor &amp; Devices</b> — Raw Input interfaces &amp; events</sub>
    </td>
  </tr>
</table>

---

## Reference Details (Expandable)

<details>
<summary><strong>1. Supported 10 Languages &amp; Minimal config.json Example</strong></summary>

| Code | Native Name | English Name | Badge | Accepted Region Aliases |
| :--- | :--- | :--- | :---: | :--- |
| `en` | English *(Default)* | English | `EN` | `en`, `en-*` |
| `ko` | 한국어 | Korean | `KO` | `ko`, `ko-*` |
| `ja` | 日本語 | Japanese | `JA` | `ja`, `ja-*` |
| `zh-CN` | 简体中文 | Chinese (Simplified) | `简` | `zh`, `zh-cn`, `zh-hans*`, `zh-sg` |
| `zh-TW` | 繁體中文 | Chinese (Traditional) | `繁` | `zh-tw`, `zh-hk`, `zh-mo`, `zh-hant*` |
| `es` | Español | Spanish | `ES` | `es`, `es-*` |
| `de` | Deutsch | German | `DE` | `de`, `de-*` |
| `fr` | Français | French | `FR` | `fr`, `fr-*` |
| `pt-BR` | Português | Portuguese (Brazil) | `PT` | `pt`, `pt-br`, `pt-*` |
| `ru` | Русский | Russian | `RU` | `ru`, `ru-*` |

Config location: `%APPDATA%\G10SRemapper\config.json` (missing or empty `"language"` defaults to `"en"` in v0.8.1; existing configs that specify `"language": "ko"` or legacy stored keys such as `"기본"` and `"G10S Pro BT (2.4G 어댑터)"` continue loading untouched and display localized labels automatically)

```json
{
  "version": 1,
  "language": "en",
  "advanced_mode": false,
  "active_profile": "Default",
  "double_press_ms": 280,
  "long_press_ms": 450,
  "target_devices": [
    { "vid_pid": "1915:1025", "label": "G10S Pro BT (2.4G Adapter)" }
  ],
  "profiles": [
    {
      "name": "Default",
      "mappings": {
        "consumer_mic": { "type": "shortcut", "modifiers": ["ctrl", "shift"], "key": "M" }
      },
      "double_press_mappings": {
        "key_menu": { "type": "shortcut", "modifiers": ["ctrl", "shift"], "key": "A" }
      },
      "long_press_mappings": {}
    }
  ]
}
```

</details>

<details>
<summary><strong>2. GUI Shortcuts (11) &amp; CLI Diagnostics</strong></summary>

| Shortcut | Action | Notes |
| :--- | :--- | :--- |
| `Ctrl+S` | Save & apply current button action | Global |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | Switch to Remap / Profiles / Monitor tab | Recorded verbatim during shortcut capture |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Cycle next / previous tab | Recorded verbatim during shortcut capture |
| `Ctrl+D` | Toggle Detect Remote Button mode | Suppresses leaked `WM_KEYUP` / click |
| `Ctrl+R` | Start Keyboard Shortcut recording | Supports `Hangul`/`Hanja` & symbols |
| `Ctrl+T` / `Ctrl+Enter` | Test current draft action once | Button Remapping tab |
| `Ctrl+Backspace` | Revert selected button to Passthrough | Preserved inside text inputs |
| `Ctrl+P` | Pause / Resume remapping | Global |
| `Ctrl+K` | Clear Live Input Monitor log | Monitor tab |
| `Esc` | Cancel Detect / Recording / close language menu | Takes priority when active |

```powershell
.\G10SRemapper.exe                      # Start tray app + open standalone GUI
.\G10SRemapper.exe --minimized          # Start minimized to tray icon only
.\G10SRemapper.exe --list-devices       # Print Raw Input devices & MI_02 status
.\G10SRemapper.exe --self-test          # Verify config, HTTP server, auth & i18n
.\G10SRemapper.exe --install-mi02-winusb  # (Admin) Isolate MI_02 onto inbox WinUSB
.\G10SRemapper.exe --restore-mi02-hid     # (Admin) Restore MI_02 to default HidUsb
```

</details>

<details>
<summary><strong>3. Supported Hardware (18+3) · Source Build · Clean Uninstall &amp; Troubleshooting</strong></summary>

- **Supported Hardware**: Default `VID_1915&PID_1025` (2.4G adapter) plus user-added USB or BLE devices (automatically extracts lower 16-bit hex from BLE IDs like `vid&01620a_pid&0407`)
- **Remappable Buttons (18)**:
  - **Consumer (`MI_03&COL02`)**: `Mic (2.4G / BLE)`, `OK (Gyro OFF)`, `Back (Short)`, `Back (Long · Home)`, `Play / Pause`, `Mute`, `Vol +`, `Vol -`
  - **Keyboard (`MI_02`)**: `Arrow Up / Down / Left / Right`, `PgUp`, `PgDn`, `DEL / Backspace`, `Light / Menu`
  - **Mouse (`MI_03&COL01`)**: `OK (Gyro ON · Left)`, `Back (Gyro ON · Right)`
- **Hardware-Unsupported (3)**: `Power (IR)` · `Mouse Gyro Toggle` · `Backlight (Long-press Light)` — internal/IR-only remote actions that send no PC HID report (clicking them explains why)
- **Action Types (6)**: Passthrough · Key Shortcut (`F1`–`F24`, `Hangul`/`Hanja`) · Mouse Action · Media Key · Launch App · Block (Ignore)
- **Build from Source (Rust MSVC, 0 external crates)**:
  ```powershell
  cargo test
  cargo build --release
  ```
- **Autostart & Clean Uninstall**:
  - Enabling **Start with Windows** manages `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (`G10SRemapper` with `--minimized`).
  - To uninstall cleanly: disable autostart → click **Exit** in the tray menu → delete `%APPDATA%\G10SRemapper`, `%LOCALAPPDATA%\G10SRemapper`, and `G10SRemapper.exe` (run `--restore-mi02-hid` first if you enabled `MI_02 WinUSB` isolation).
- **Elevated Windows (UIPI)**: Windows prevents non-elevated processes from injecting keys into elevated windows (e.g., Task Manager, certain games); run `G10SRemapper.exe` as administrator if needed.

</details>
