<div align="center">

# G10SRemapper

**G10S Pro BT (2.4G / BLE) 리모컨을 위한 무드라이버 단일 EXE 버튼 리매퍼 & 다국어 GUI**

![Windows 10/11](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0A84FF?style=flat-square&logo=windows)
![Pure Rust](https://img.shields.io/badge/Pure%20Rust-0%20External%20Crates-EA580C?style=flat-square&logo=rust)
![Languages](https://img.shields.io/badge/Languages-10%20Supported-16A34A?style=flat-square)
![Version](https://img.shields.io/badge/Release-v0.8.1-2563EB?style=flat-square)

[English](README.md) · **한국어** · [최신 릴리스 다운로드 (v0.8.1)](https://github.com/BertranK/G10SRemapper/releases/latest)

<img src="docs/screenshots/gui-main-ko.png" alt="G10SRemapper v0.8.1 한국어 메인 GUI" width="960" />

</div>

---

## 핵심 특징

- **무드라이버 단일 포터블 EXE**: 별도 런타임·외부 크레이트 없이 `G10SRemapper.exe` 하나로 동작하며, 유휴 시 CPU `~0%` 및 미설정 버튼 `100%` 원본 유지(무지연 패스스루)
- **간단 / 고급 옵션 모드 전환**: 기본 화면은 핵심 리매핑 기능만 깔끔하게 보여주고, 필요할 때만 `고급 옵션` 스위치로 수동 키 지정·VID/PID·판정 시간·실시간 모니터 노출
- **`MI_02` WinUSB 1클릭 단독 격리**: 복합 USB 중 리모컨 키보드(`MI_02`)만 Windows 내장 `winusb.inf`로 분리해 일반 키보드 `0%` 영향 보장 (미적용 시 무드라이버 HID 자동 폴백)
- **1버튼 3트리거 + 우클릭 메뉴**: `짧게 1회 · 2연타 · 길게 누르기` 독립 매핑, 1:1 실물 리모컨 오버레이 UI 및 복사·붙여넣기·초기화 컨텍스트 메뉴 지원
- **상위 10개 언어 실시간 전환 (v0.8.1 기본값 `en`)**: 신규 실행 시 영어(`en`)로 시작하며, 상단 프로스트 다크 드롭다운(`English` · `한국어` · `日本語` · `简体中文` · `繁體中文` · `Español` · `Deutsch` · `Français` · `Português` · `Русский`)으로 GUI와 트레이 메뉴를 즉시 한국어 등으로 전환 (기존 `"language": "ko"` 설정 100% 유지)
- **고해상도 DPI & 실시간 모니터**: Per-Monitor V2 고해상도 아이콘, 격리된 Edge/Chrome `--app` 창, Raw Input 장치 현황 및 실시간 입력 이벤트 로그 제공

## 빠른 시작 (3단계)

1. **`G10SRemapper.exe` 실행** — 트레이 아이콘이 생성되고 독립 GUI 창이 열립니다. (한국어 전환: 우상단 언어 드롭다운 → `한국어` · 조용히 시작: `--minimized`)
2. **버튼 선택 및 액션 지정** — 리모컨 이미지 클릭(또는 `Ctrl+D` 버튼 감지) → 트리거/동작 선택 및 단축키 녹화(`Ctrl+R`)
3. **저장 및 즉시 적용 (`Ctrl+S`)** — 별도 재시작 없이 즉시 핫리로드되며, `%APPDATA%\G10SRemapper\config.json`에 저장됩니다.

## 화면 갤러리

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/screenshots/gui-lang-dropdown-ko.png" alt="10개 언어 프로스트 다크 드롭다운 (한국어)" width="100%" />
      <br /><sub><b>오르카 스타일 10개 언어 드롭다운</b> — 실시간 GUI·트레이 전환</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/screenshots/gui-editor-ko.png" alt="다중 트리거 및 단축키 녹화 에디터 (한국어)" width="100%" />
      <br /><sub><b>다중 트리거 에디터</b> — 2연타·롱프레스 및 MI_02 격리 안내</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/screenshots/gui-profiles-mi02-ko.png" alt="프로필 관리 및 MI_02 WinUSB 단독 격리 (한국어)" width="100%" />
      <br /><sub><b>프로필 복사 &amp; MI_02 WinUSB 격리</b> — 1클릭 복제 및 판정 시간</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/screenshots/gui-monitor-devices-ko.png" alt="실시간 HID 신호 모니터 및 장치 현황 (한국어)" width="100%" />
      <br /><sub><b>실시간 모니터 &amp; 장치 현황</b> — Raw Input 인터페이스 및 이벤트</sub>
    </td>
  </tr>
</table>

---

## 세부 레퍼런스 (접기/펼치기)

<details>
<summary><strong>1. 지원 10개 언어 목록 &amp; config.json 최소 설정 예시</strong></summary>

| 코드 | 언어 (Native) | 영문명 | 배지 | 지역 별칭 정규화 |
| :--- | :--- | :--- | :---: | :--- |
| `en` | English *(기본값)* | English | `EN` | `en`, `en-*` |
| `ko` | 한국어 | Korean | `KO` | `ko`, `ko-*` |
| `ja` | 日本語 | Japanese | `JA` | `ja`, `ja-*` |
| `zh-CN` | 简体中文 | Chinese (Simplified) | `简` | `zh`, `zh-cn`, `zh-hans*`, `zh-sg` |
| `zh-TW` | 繁體中文 | Chinese (Traditional) | `繁` | `zh-tw`, `zh-hk`, `zh-mo`, `zh-hant*` |
| `es` | Español | Spanish | `ES` | `es`, `es-*` |
| `de` | Deutsch | German | `DE` | `de`, `de-*` |
| `fr` | Français | French | `FR` | `fr`, `fr-*` |
| `pt-BR` | Português | Portuguese (Brazil) | `PT` | `pt`, `pt-br`, `pt-*` |
| `ru` | Русский | Russian | `RU` | `ru`, `ru-*` |

설정 파일 경로: `%APPDATA%\G10SRemapper\config.json` (v0.8.1 기본 생성 값은 `"language": "en"` / `"active_profile": "Default"` / `"G10S Pro BT (2.4G Adapter)"`이며, 기존 한국어 설정 `"language": "ko"` 및 `"기본"` / `"G10S Pro BT (2.4G 어댑터)"` 키도 변형 없이 100% 그대로 호환·유지됩니다)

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
<summary><strong>2. GUI 단축키 (11종) &amp; CLI 실행 옵션</strong></summary>

| 단축키 | 동작 | 비고 |
| :--- | :--- | :--- |
| `Ctrl+S` | 현재 버튼 액션 저장 및 즉시 적용 | 전역 |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | 버튼 리매핑 / 프로필 및 설정 / 모니터 탭 이동 | 녹화 중에는 키 입력 우선 |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | 다음 / 이전 탭 순환 | 녹화 중에는 키 입력 우선 |
| `Ctrl+D` | 리모컨 버튼 감지 토글 | 감지 중 `WM_KEYUP`/클릭 억제 |
| `Ctrl+R` | 키보드 단축키 녹화 시작 | 한/영·한자·기호 포함 |
| `Ctrl+T` / `Ctrl+Enter` | 현재 드래프트 액션 1회 테스트 실행 | 버튼 리매핑 탭 |
| `Ctrl+Backspace` | 선택 버튼을 즉시 원본 유지로 복구 | 텍스트 입력칸 제외 |
| `Ctrl+P` | 리매핑 일시 정지 / 재개 토글 | 전역 |
| `Ctrl+K` | 실시간 이벤트 로그 비우기 | 모니터 탭 |
| `Esc` | 감지 · 녹화 · 언어 드롭다운 취소/닫기 | 활성 시 우선 처리 |

```powershell
.\G10SRemapper.exe                      # 트레이 아이콘 + 독립 설정 창 열기
.\G10SRemapper.exe --minimized          # 설정 창 없이 트레이 아이콘만 시작
.\G10SRemapper.exe --list-devices       # 연결된 Raw Input 및 G10S/MI_02 상태 출력
.\G10SRemapper.exe --self-test          # 설정·내장 HTTP 서버·토큰·i18n 자가 진단
.\G10SRemapper.exe --install-mi02-winusb  # (관리자) MI_02 키보드만 WinUSB로 단독 격리
.\G10SRemapper.exe --restore-mi02-hid     # (관리자) MI_02 기본 HidUsb 드라이버로 복원
```

</details>

<details>
<summary><strong>3. 지원 하드웨어(18+3) · 소스 빌드 · 완전 제거 및 트러블슈팅</strong></summary>

- **지원 장치**: 기본 `VID_1915&PID_1025` (2.4G 어댑터) 및 사용자 추가 USB / BLE 리모컨 (`vid&01620a_pid&0407` 등 prefix에서 하위 16비트 자동 추출)
- **리매핑 가능 버튼 (18종)**:
  - **Consumer (`MI_03&COL02`)**: `마이크`, `OK (자이로 OFF)`, `뒤로가기 (짧게)`, `뒤로가기 (길게 · Home)`, `재생 / 일시정지`, `음소거`, `볼륨 +`, `볼륨 -`
  - **Keyboard (`MI_02`)**: `방향키 ↑ / ↓ / ← / →`, `PgUp`, `PgDn`, `DEL / Backspace`, `전구 / 메뉴`
  - **Mouse (`MI_03&COL01`)**: `OK (자이로 ON 좌클릭)`, `뒤로가기 (자이로 ON 우클릭)`
- **하드웨어 미지원 (3종)**: `전원 (IR)` · `마우스 토글` · `백라이트 (전구 길게 누르기)` — PC로 HID 이벤트를 보내지 않는 리모컨 내부/IR 동작 (클릭 시 사유 안내 표시)
- **지원 액션 (6종)**: 원본 유지 · 키보드 단축키(`F1`~`F24`, 한/영·한자) · 마우스(좌/우/중/X1/X2/휠) · 미디어 키 · 프로그램/명령 실행 · 입력 차단(무시)
- **소스 빌드 (Rust MSVC, 외부 크레이트 0개)**:
  ```powershell
  cargo test
  cargo build --release
  ```
- **자동 실행 & 깔끔한 제거**:
  - `Windows 시작 시 자동 실행` 활성화 시 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (`G10SRemapper`)에 `--minimized` 경로가 등록됩니다.
  - 완전 제거 시 자동 실행 체크 해제 → 트레이 **종료** → `%APPDATA%\G10SRemapper` 및 `%LOCALAPPDATA%\G10SRemapper` 폴더와 `G10SRemapper.exe`를 삭제하세요 (`MI_02 WinUSB` 격리를 켰다면 `--restore-mi02-hid`로 먼저 복원 권장).
- **관리자 창(작업 관리자/일부 게임) 입력 제한**: Windows UIPI 보안 정책에 의해 일반 권한 앱은 관리자 권한 창에 키를 주입할 수 없으므로 필요 시 관리자 권한으로 실행하세요.

</details>
