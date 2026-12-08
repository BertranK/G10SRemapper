//! 더블프레스(2연타) 및 소프트웨어 롱프레스(길게 누르기) 다중 트리거 상태 머신
//! 및 유휴 CPU 0% 백그라운드 타이머 스레드.

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::actions::{Action, RawCodeLabel, WorkerMsg};
use crate::buttons::ButtonId;
use crate::correlator::HookMouseButton;
use crate::state::AppState;

/// 버튼 입력 트리거 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TriggerKind {
    Single,
    Double,
    Long,
}

impl TriggerKind {
    pub fn as_str(self) -> &'static str {
        match self {
            TriggerKind::Single => "single",
            TriggerKind::Double => "double",
            TriggerKind::Long => "long",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "single" | "tap" | "press" => Some(TriggerKind::Single),
            "double" | "double_press" | "2x" => Some(TriggerKind::Double),
            "long" | "long_press" | "hold" => Some(TriggerKind::Long),
            _ => None,
        }
    }

    #[allow(dead_code)]
    pub fn monitor_tag_ko(self) -> &'static str {
        match self {
            TriggerKind::Single => "[1회]",
            TriggerKind::Double => "[2연타]",
            TriggerKind::Long => "[길게]",
        }
    }

    pub fn monitor_tag_en(self) -> &'static str {
        match self {
            TriggerKind::Single => "[Single]",
            TriggerKind::Double => "[Double]",
            TriggerKind::Long => "[Long]",
        }
    }
}

/// 단일 버튼에 설정된 트리거별 액션 묶음.
/// `Passthrough`는 항상 `None`으로 정규화한다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ButtonTriggers {
    pub single: Option<Action>,
    pub double: Option<Action>,
    pub long: Option<Action>,
}

impl ButtonTriggers {
    #[inline]
    pub fn has_any(&self) -> bool {
        self.single.is_some() || self.double.is_some() || self.long.is_some()
    }

    #[inline]
    pub fn has_multi(&self) -> bool {
        self.double.is_some() || self.long.is_some()
    }

    #[allow(dead_code)]
    pub fn get(&self, trigger: TriggerKind) -> Option<&Action> {
        match trigger {
            TriggerKind::Single => self.single.as_ref(),
            TriggerKind::Double => self.double.as_ref(),
            TriggerKind::Long => self.long.as_ref(),
        }
    }
}

/// 전역 다중 트리거 판정 시간 설정(ms).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimingConfig {
    pub double_press_ms: u32,
    pub long_press_ms: u32,
}

impl TimingConfig {
    #[inline]
    pub fn double_press_duration(self) -> Duration {
        Duration::from_millis(self.double_press_ms as u64)
    }

    #[inline]
    pub fn long_press_duration(self) -> Duration {
        Duration::from_millis(self.long_press_ms as u64)
    }
}

/// `single == Passthrough`인 상태에서 `double`/`long` 타임아웃 후 원본 입력을 재전송하는 방법.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeReplay {
    /// 미번역 HID Consumer (0x00CF, 0x0041) — Windows 기본 동작 없음.
    ConsumerRaw,
    /// Keyboard(MI_02) 및 VK 번역 Consumer — `MAGIC_EXTRA` + `KEYEVENTF_EXTENDEDKEY` 포함 재주입.
    Key(u16),
    /// Mouse(MI_03&COL01) — `MAGIC_EXTRA` 포함 좌/우클릭 재주입.
    Mouse(HookMouseButton),
}

#[derive(Debug, Clone)]
pub struct TriggerInput {
    pub channel: &'static str,
    pub raw_code: RawCodeLabel,
    pub native_replay: NativeReplay,
}

#[derive(Debug, Clone)]
pub enum TriggerOutput {
    Execute {
        button: ButtonId,
        trigger: TriggerKind,
        action: Action,
        input: TriggerInput,
    },
    ReplayNativePassthrough {
        button: ButtonId,
        trigger: TriggerKind,
        input: TriggerInput,
    },
}

#[derive(Debug, Clone)]
enum ButtonState {
    FirstDown {
        input: TriggerInput,
        triggers: ButtonTriggers,
        long_deadline: Option<Instant>,
        double_duration: Duration,
    },
    WaitSecondDown {
        input: TriggerInput,
        triggers: ButtonTriggers,
        double_deadline: Instant,
    },
    ConsumedHeld,
}

/// 결정적 단위 테스트가 가능한 순수 다중 트리거 상태 머신.
#[derive(Debug, Default)]
pub struct TriggerMachine {
    states: HashMap<ButtonId, ButtonState>,
}

impl TriggerMachine {
    pub fn new() -> Self {
        TriggerMachine {
            states: HashMap::new(),
        }
    }

    pub fn cancel_all(&mut self) {
        self.states.clear();
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        let mut earliest: Option<Instant> = None;
        for st in self.states.values() {
            let dl = match st {
                ButtonState::FirstDown { long_deadline, .. } => *long_deadline,
                ButtonState::WaitSecondDown {
                    double_deadline, ..
                } => Some(*double_deadline),
                ButtonState::ConsumedHeld => None,
            };
            if let Some(t) = dl {
                earliest = Some(match earliest {
                    Some(prev) if prev <= t => prev,
                    _ => t,
                });
            }
        }
        earliest
    }

    pub fn on_down(
        &mut self,
        button: ButtonId,
        input: TriggerInput,
        triggers: &ButtonTriggers,
        timing: TimingConfig,
        now: Instant,
    ) -> Vec<TriggerOutput> {
        let mut outputs = Vec::new();

        match self.states.get(&button) {
            // 누른 상태에서의 OS 키 반복(auto-repeat)은 무시한다.
            Some(ButtonState::FirstDown { .. }) | Some(ButtonState::ConsumedHeld) => {
                return outputs;
            }
            Some(ButtonState::WaitSecondDown {
                double_deadline, ..
            }) => {
                if now < *double_deadline {
                    let Some(ButtonState::WaitSecondDown {
                        triggers: prev_triggers,
                        ..
                    }) = self.states.remove(&button)
                    else {
                        return outputs;
                    };
                    self.states.insert(button, ButtonState::ConsumedHeld);
                    if let Some(double_act) = prev_triggers.double.or_else(|| triggers.double.clone())
                    {
                        outputs.push(TriggerOutput::Execute {
                            button,
                            trigger: TriggerKind::Double,
                            action: double_act,
                            input,
                        });
                    }
                    return outputs;
                } else {
                    // 타이머 스레드가 깨어나기 직전에 마감 시각이 이미 지났다면 직전 1회 입력을 먼저 확정한다.
                    if let Some(ButtonState::WaitSecondDown {
                        input: prev_input,
                        triggers: prev_triggers,
                        ..
                    }) = self.states.remove(&button)
                    {
                        outputs.push(Self::single_fallback_output(
                            button,
                            prev_input,
                            prev_triggers.single,
                        ));
                    }
                }
            }
            None => {}
        }

        if !triggers.has_any() {
            return outputs;
        }

        // 더블/롱프레스가 모두 비활성화된 버튼은 0ms 무지연 패스트패스(타이머 미등록 + 키 반복 유지).
        if !triggers.has_multi() {
            if let Some(single_act) = triggers.single.clone() {
                outputs.push(TriggerOutput::Execute {
                    button,
                    trigger: TriggerKind::Single,
                    action: single_act,
                    input,
                });
            }
            return outputs;
        }

        let long_deadline = triggers
            .long
            .as_ref()
            .map(|_| now + timing.long_press_duration());
        self.states.insert(
            button,
            ButtonState::FirstDown {
                input,
                triggers: triggers.clone(),
                long_deadline,
                double_duration: timing.double_press_duration(),
            },
        );
        outputs
    }

    pub fn on_up(&mut self, button: ButtonId, now: Instant) -> Vec<TriggerOutput> {
        let mut outputs = Vec::new();
        let Some(state) = self.states.remove(&button) else {
            return outputs;
        };

        match state {
            ButtonState::ConsumedHeld => {
                // 이미 Double 또는 Long이 실행된 홀드의 해제 -> Idle 복귀
            }
            ButtonState::WaitSecondDown { .. } => {
                // 2연타 대기 중 중복 UP 이벤트는 상태를 복원해 유지(멱등성 보장)
                self.states.insert(button, state);
            }
            ButtonState::FirstDown {
                input,
                triggers,
                long_deadline,
                double_duration,
            } => {
                if let Some(dl) = long_deadline {
                    if now >= dl {
                        if let Some(long_act) = triggers.long {
                            outputs.push(TriggerOutput::Execute {
                                button,
                                trigger: TriggerKind::Long,
                                action: long_act,
                                input,
                            });
                            return outputs;
                        }
                    }
                }

                if triggers.double.is_some() {
                    self.states.insert(
                        button,
                        ButtonState::WaitSecondDown {
                            input,
                            triggers,
                            double_deadline: now + double_duration,
                        },
                    );
                } else {
                    outputs.push(Self::single_fallback_output(
                        button,
                        input,
                        triggers.single,
                    ));
                }
            }
        }

        outputs
    }

    pub fn poll_expired(&mut self, now: Instant) -> Vec<TriggerOutput> {
        let mut expired_long = Vec::new();
        let mut expired_double = Vec::new();

        for (&btn, st) in &self.states {
            match st {
                ButtonState::FirstDown {
                    long_deadline: Some(dl),
                    ..
                } if now >= *dl => expired_long.push(btn),
                ButtonState::WaitSecondDown {
                    double_deadline, ..
                } if now >= *double_deadline => expired_double.push(btn),
                _ => {}
            }
        }

        let mut outputs = Vec::new();

        for btn in expired_long {
            if let Some(ButtonState::FirstDown {
                input, triggers, ..
            }) = self.states.remove(&btn)
            {
                self.states.insert(btn, ButtonState::ConsumedHeld);
                if let Some(long_act) = triggers.long {
                    outputs.push(TriggerOutput::Execute {
                        button: btn,
                        trigger: TriggerKind::Long,
                        action: long_act,
                        input,
                    });
                }
            }
        }

        for btn in expired_double {
            if let Some(ButtonState::WaitSecondDown {
                input, triggers, ..
            }) = self.states.remove(&btn)
            {
                outputs.push(Self::single_fallback_output(btn, input, triggers.single));
            }
        }

        outputs
    }

    fn single_fallback_output(
        button: ButtonId,
        input: TriggerInput,
        single: Option<Action>,
    ) -> TriggerOutput {
        match single {
            Some(action) => TriggerOutput::Execute {
                button,
                trigger: TriggerKind::Single,
                action,
                input,
            },
            None => TriggerOutput::ReplayNativePassthrough {
                button,
                trigger: TriggerKind::Single,
                input,
            },
        }
    }
}

struct TriggerEngineInner {
    machine: TriggerMachine,
    shutdown: bool,
}

/// 스레드 안전한 다중 트리거 런타임 + Condvar 기반 0% 유휴 타이머 동기화기.
pub struct TriggerEngine {
    inner: Mutex<TriggerEngineInner>,
    cvar: Condvar,
}

impl Default for TriggerEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TriggerEngine {
    pub fn new() -> Self {
        TriggerEngine {
            inner: Mutex::new(TriggerEngineInner {
                machine: TriggerMachine::new(),
                shutdown: false,
            }),
            cvar: Condvar::new(),
        }
    }

    pub fn handle_down(
        &self,
        button: ButtonId,
        input: TriggerInput,
        triggers: &ButtonTriggers,
        timing: TimingConfig,
    ) -> Vec<TriggerOutput> {
        let mut guard = self.inner.lock().unwrap();
        let outputs = guard
            .machine
            .on_down(button, input, triggers, timing, Instant::now());
        if guard.machine.next_deadline().is_some() {
            self.cvar.notify_all();
        }
        outputs
    }

    pub fn handle_up(&self, button: ButtonId) -> Vec<TriggerOutput> {
        let mut guard = self.inner.lock().unwrap();
        let outputs = guard.machine.on_up(button, Instant::now());
        if guard.machine.next_deadline().is_some() {
            self.cvar.notify_all();
        }
        outputs
    }

    pub fn cancel_all(&self) {
        let mut guard = self.inner.lock().unwrap();
        guard.machine.cancel_all();
        self.cvar.notify_all();
    }

    pub fn request_shutdown(&self) {
        let mut guard = self.inner.lock().unwrap();
        guard.shutdown = true;
        guard.machine.cancel_all();
        self.cvar.notify_all();
    }
}

pub fn dispatch_trigger_outputs(worker_tx: &Sender<WorkerMsg>, outputs: Vec<TriggerOutput>) {
    for out in outputs {
        match out {
            TriggerOutput::Execute {
                button,
                trigger,
                action,
                input,
            } => {
                let _ = worker_tx.send(WorkerMsg::ExecuteAndLog {
                    button,
                    trigger,
                    channel: input.channel,
                    raw_code: input.raw_code,
                    action,
                });
            }
            TriggerOutput::ReplayNativePassthrough {
                button,
                trigger,
                input,
            } => {
                let _ = worker_tx.send(WorkerMsg::ReplayNativeAndLog {
                    button,
                    trigger,
                    channel: input.channel,
                    raw_code: input.raw_code,
                    replay: input.native_replay,
                });
            }
        }
    }
}

pub struct TriggerTimerHandle {
    state: Arc<AppState>,
    join: Option<thread::JoinHandle<()>>,
}

impl TriggerTimerHandle {
    pub fn stop(mut self) {
        self.state.trigger_engine.request_shutdown();
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

pub fn spawn_trigger_timer_thread(state: Arc<AppState>) -> Result<TriggerTimerHandle, String> {
    let state_thread = Arc::clone(&state);
    let join = thread::Builder::new()
        .name("g10s-trigger-timer".to_string())
        .spawn(move || {
            let mut guard = state_thread.trigger_engine.inner.lock().unwrap();
            loop {
                if guard.shutdown || state_thread.shutdown.load(Ordering::Acquire) {
                    break;
                }
                match guard.machine.next_deadline() {
                    None => {
                        // 대기 중인 타이머가 없을 때는 무한 대기해 유휴 CPU 0.00% 유지
                        guard = state_thread.trigger_engine.cvar.wait(guard).unwrap();
                    }
                    Some(dl) => {
                        let now = Instant::now();
                        if now >= dl {
                            let outputs = guard.machine.poll_expired(now);
                            drop(guard);
                            dispatch_trigger_outputs(&state_thread.worker_tx, outputs);
                            guard = state_thread.trigger_engine.inner.lock().unwrap();
                        } else {
                            let rem = dl.saturating_duration_since(now);
                            let (next_g, _) = state_thread
                                .trigger_engine
                                .cvar
                                .wait_timeout(guard, rem)
                                .unwrap();
                            guard = next_g;
                        }
                    }
                }
            }
        })
        .map_err(|e| format!("Failed to spawn multi-trigger timer thread: {}", e))?;

    Ok(TriggerTimerHandle {
        state,
        join: Some(join),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::Modifier;
    use crate::config::Config;
    use std::sync::mpsc;

    fn sample_timing() -> TimingConfig {
        TimingConfig {
            double_press_ms: 280,
            long_press_ms: 450,
        }
    }

    fn key_input(vk: u16) -> TriggerInput {
        TriggerInput {
            channel: "Keyboard (MI_02)",
            raw_code: RawCodeLabel::Vk(vk),
            native_replay: NativeReplay::Key(vk),
        }
    }

    fn shortcut_ctrl_e() -> Action {
        Action::Shortcut {
            modifiers: vec![Modifier::Ctrl],
            key: "E".to_string(),
        }
    }

    fn shortcut_enter() -> Action {
        Action::Shortcut {
            modifiers: vec![],
            key: "Enter".to_string(),
        }
    }

    #[test]
    fn fast_path_single_only_executes_immediately_with_zero_timer() {
        let mut m = TriggerMachine::new();
        let t0 = Instant::now();
        let triggers = ButtonTriggers {
            single: Some(shortcut_ctrl_e()),
            double: None,
            long: None,
        };

        let out = m.on_down(
            ButtonId::KeyMenu,
            key_input(0x5D),
            &triggers,
            sample_timing(),
            t0,
        );
        assert_eq!(out.len(), 1);
        assert!(matches!(
            &out[0],
            TriggerOutput::Execute {
                button: ButtonId::KeyMenu,
                trigger: TriggerKind::Single,
                action,
                ..
            } if *action == shortcut_ctrl_e()
        ));
        assert!(m.next_deadline().is_none());

        // 단일 매핑에서는 기존과 동일하게 repeat DOWN 시에도 0ms 재실행 유지
        let out_rep = m.on_down(
            ButtonId::KeyMenu,
            key_input(0x5D),
            &triggers,
            sample_timing(),
            t0 + Duration::from_millis(80),
        );
        assert_eq!(out_rep.len(), 1);
        assert!(m.on_up(ButtonId::KeyMenu, t0 + Duration::from_millis(90)).is_empty());
        assert!(m.next_deadline().is_none());
    }

    #[test]
    fn double_press_succeeds_immediately_on_second_down_and_ignores_trailing_up() {
        let mut m = TriggerMachine::new();
        let t0 = Instant::now();
        let triggers = ButtonTriggers {
            single: Some(shortcut_ctrl_e()),
            double: Some(shortcut_enter()),
            long: None,
        };

        // 1타 DOWN -> 대기
        assert!(m
            .on_down(
                ButtonId::KeyMenu,
                key_input(0x5D),
                &triggers,
                sample_timing(),
                t0
            )
            .is_empty());
        // 1타 UP -> double_press_ms 대기 시작
        assert!(m
            .on_up(ButtonId::KeyMenu, t0 + Duration::from_millis(45))
            .is_empty());
        assert_eq!(
            m.next_deadline(),
            Some(t0 + Duration::from_millis(45 + 280))
        );

        // 280ms 이내 2타 DOWN -> 즉시 2연타 실행
        let out = m.on_down(
            ButtonId::KeyMenu,
            key_input(0x5D),
            &triggers,
            sample_timing(),
            t0 + Duration::from_millis(180),
        );
        assert_eq!(out.len(), 1);
        assert!(matches!(
            &out[0],
            TriggerOutput::Execute {
                button: ButtonId::KeyMenu,
                trigger: TriggerKind::Double,
                action,
                ..
            } if *action == shortcut_enter()
        ));
        assert!(m.next_deadline().is_none());

        // 2타 홀드 중 OS 반복 DOWN 및 후속 UP은 모두 조용히 소비
        assert!(m
            .on_down(
                ButtonId::KeyMenu,
                key_input(0x5D),
                &triggers,
                sample_timing(),
                t0 + Duration::from_millis(230)
            )
            .is_empty());
        assert!(m
            .on_up(ButtonId::KeyMenu, t0 + Duration::from_millis(260))
            .is_empty());
    }

    #[test]
    fn double_press_timeout_falls_back_to_single_or_native_replay() {
        let mut m = TriggerMachine::new();
        let t0 = Instant::now();

        // Case 1: 전구/메뉴 1회=Ctrl+E, 2연타=Enter -> 타임아웃 시 Ctrl+E
        let triggers_with_single = ButtonTriggers {
            single: Some(shortcut_ctrl_e()),
            double: Some(shortcut_enter()),
            long: None,
        };
        assert!(m
            .on_down(
                ButtonId::KeyMenu,
                key_input(0x5D),
                &triggers_with_single,
                sample_timing(),
                t0
            )
            .is_empty());
        assert!(m
            .on_up(ButtonId::KeyMenu, t0 + Duration::from_millis(50))
            .is_empty());
        assert!(m
            .poll_expired(t0 + Duration::from_millis(329))
            .is_empty());
        let out1 = m.poll_expired(t0 + Duration::from_millis(330));
        assert_eq!(out1.len(), 1);
        assert!(matches!(
            &out1[0],
            TriggerOutput::Execute {
                button: ButtonId::KeyMenu,
                trigger: TriggerKind::Single,
                action,
                ..
            } if *action == shortcut_ctrl_e()
        ));

        // Case 2: single == Passthrough(None), double == Enter -> 타임아웃 시 원본 재전송
        let triggers_passthrough_single = ButtonTriggers {
            single: None,
            double: Some(shortcut_enter()),
            long: None,
        };
        let t1 = t0 + Duration::from_secs(2);
        assert!(m
            .on_down(
                ButtonId::KeyMenu,
                key_input(0x5D),
                &triggers_passthrough_single,
                sample_timing(),
                t1
            )
            .is_empty());
        assert!(m
            .on_up(ButtonId::KeyMenu, t1 + Duration::from_millis(40))
            .is_empty());
        let out2 = m.poll_expired(t1 + Duration::from_millis(320));
        assert_eq!(out2.len(), 1);
        assert!(matches!(
            &out2[0],
            TriggerOutput::ReplayNativePassthrough {
                button: ButtonId::KeyMenu,
                trigger: TriggerKind::Single,
                input,
            } if input.native_replay == NativeReplay::Key(0x5D)
        ));
    }

    #[test]
    fn software_long_press_fires_while_held_and_ignores_subsequent_up() {
        let mut m = TriggerMachine::new();
        let t0 = Instant::now();
        let long_act = Action::Block;
        let triggers = ButtonTriggers {
            single: Some(shortcut_ctrl_e()),
            double: None,
            long: Some(long_act.clone()),
        };

        // 1) 길게 누름: 450ms 만료 시 홀드 도중 즉시 Long 발동
        assert!(m
            .on_down(
                ButtonId::ConsumerOk,
                TriggerInput {
                    channel: "Consumer (미번역)",
                    raw_code: RawCodeLabel::Static("0x0041"),
                    native_replay: NativeReplay::ConsumerRaw,
                },
                &triggers,
                sample_timing(),
                t0
            )
            .is_empty());
        assert_eq!(m.next_deadline(), Some(t0 + Duration::from_millis(450)));

        // 홀드 중 OS 반복 DOWN은 무시되어야 함
        assert!(m
            .on_down(
                ButtonId::ConsumerOk,
                TriggerInput {
                    channel: "Consumer (미번역)",
                    raw_code: RawCodeLabel::Static("0x0041"),
                    native_replay: NativeReplay::ConsumerRaw,
                },
                &triggers,
                sample_timing(),
                t0 + Duration::from_millis(200)
            )
            .is_empty());
        assert_eq!(m.next_deadline(), Some(t0 + Duration::from_millis(450)));

        let out_long = m.poll_expired(t0 + Duration::from_millis(450));
        assert_eq!(out_long.len(), 1);
        assert!(matches!(
            &out_long[0],
            TriggerOutput::Execute {
                button: ButtonId::ConsumerOk,
                trigger: TriggerKind::Long,
                action,
                ..
            } if *action == long_act
        ));
        assert!(m.next_deadline().is_none());

        // 이후 실제 버튼 UP은 조용히 소비 (Single 재발동 금지)
        assert!(m
            .on_up(ButtonId::ConsumerOk, t0 + Duration::from_millis(620))
            .is_empty());

        // 2) 450ms 전에 짧게 떼면 즉시 Single 실행 (double 미설정 시 지연 0ms)
        let t1 = t0 + Duration::from_secs(2);
        assert!(m
            .on_down(
                ButtonId::ConsumerOk,
                TriggerInput {
                    channel: "Consumer (미번역)",
                    raw_code: RawCodeLabel::Static("0x0041"),
                    native_replay: NativeReplay::ConsumerRaw,
                },
                &triggers,
                sample_timing(),
                t1
            )
            .is_empty());
        let out_short = m.on_up(ButtonId::ConsumerOk, t1 + Duration::from_millis(120));
        assert_eq!(out_short.len(), 1);
        assert!(matches!(
            &out_short[0],
            TriggerOutput::Execute {
                button: ButtonId::ConsumerOk,
                trigger: TriggerKind::Single,
                ..
            }
        ));
        assert!(m.next_deadline().is_none());
    }

    #[test]
    fn combined_single_double_long_branches_cleanly() {
        let mut m = TriggerMachine::new();
        let t0 = Instant::now();
        let long_act = Action::Media {
            action: crate::actions::MediaAction::Mute,
        };
        let triggers = ButtonTriggers {
            single: None,
            double: Some(shortcut_enter()),
            long: Some(long_act.clone()),
        };

        // 시나리오 A: 짧게 누름 + 대기 후 2연타 미발생 -> 원본 재전송
        m.on_down(
            ButtonId::MouseRight,
            TriggerInput {
                channel: "Mouse",
                raw_code: RawCodeLabel::Static("Right Click"),
                native_replay: NativeReplay::Mouse(HookMouseButton::Right),
            },
            &triggers,
            sample_timing(),
            t0,
        );
        assert!(m
            .on_up(ButtonId::MouseRight, t0 + Duration::from_millis(80))
            .is_empty());
        let out_a = m.poll_expired(t0 + Duration::from_millis(80 + 280));
        assert_eq!(out_a.len(), 1);
        assert!(matches!(
            &out_a[0],
            TriggerOutput::ReplayNativePassthrough {
                button: ButtonId::MouseRight,
                trigger: TriggerKind::Single,
                input,
            } if input.native_replay == NativeReplay::Mouse(HookMouseButton::Right)
        ));

        // 시나리오 B: 짧게 1타 + 280ms 이내 2타 -> 즉시 Double
        let t1 = t0 + Duration::from_secs(2);
        m.on_down(
            ButtonId::MouseRight,
            TriggerInput {
                channel: "Mouse",
                raw_code: RawCodeLabel::Static("Right Click"),
                native_replay: NativeReplay::Mouse(HookMouseButton::Right),
            },
            &triggers,
            sample_timing(),
            t1,
        );
        m.on_up(ButtonId::MouseRight, t1 + Duration::from_millis(60));
        let out_b = m.on_down(
            ButtonId::MouseRight,
            TriggerInput {
                channel: "Mouse",
                raw_code: RawCodeLabel::Static("Right Click"),
                native_replay: NativeReplay::Mouse(HookMouseButton::Right),
            },
            &triggers,
            sample_timing(),
            t1 + Duration::from_millis(200),
        );
        assert_eq!(out_b.len(), 1);
        assert!(matches!(
            &out_b[0],
            TriggerOutput::Execute {
                trigger: TriggerKind::Double,
                ..
            }
        ));
        assert!(m
            .on_up(ButtonId::MouseRight, t1 + Duration::from_millis(250))
            .is_empty());

        // 시나리오 C: 450ms 홀드 -> 즉시 Long
        let t2 = t0 + Duration::from_secs(4);
        m.on_down(
            ButtonId::MouseRight,
            TriggerInput {
                channel: "Mouse",
                raw_code: RawCodeLabel::Static("Right Click"),
                native_replay: NativeReplay::Mouse(HookMouseButton::Right),
            },
            &triggers,
            sample_timing(),
            t2,
        );
        let out_c = m.poll_expired(t2 + Duration::from_millis(450));
        assert_eq!(out_c.len(), 1);
        assert!(matches!(
            &out_c[0],
            TriggerOutput::Execute {
                trigger: TriggerKind::Long,
                action,
                ..
            } if *action == long_act
        ));
        assert!(m
            .on_up(ButtonId::MouseRight, t2 + Duration::from_millis(700))
            .is_empty());
    }

    #[test]
    fn cancel_all_clears_pending_timers_safely() {
        let mut m = TriggerMachine::new();
        let t0 = Instant::now();
        let triggers = ButtonTriggers {
            single: Some(shortcut_ctrl_e()),
            double: Some(shortcut_enter()),
            long: Some(Action::Block),
        };

        m.on_down(
            ButtonId::KeyMenu,
            key_input(0x5D),
            &triggers,
            sample_timing(),
            t0,
        );
        assert!(m.next_deadline().is_some());
        m.cancel_all();
        assert!(m.next_deadline().is_none());
        assert!(m.poll_expired(t0 + Duration::from_secs(5)).is_empty());
        assert!(m.on_up(ButtonId::KeyMenu, t0 + Duration::from_secs(5)).is_empty());

        // WaitSecondDown 중 취소도 동일하게 클리어
        let t1 = t0 + Duration::from_secs(6);
        m.on_down(
            ButtonId::KeyMenu,
            key_input(0x5D),
            &triggers,
            sample_timing(),
            t1,
        );
        m.on_up(ButtonId::KeyMenu, t1 + Duration::from_millis(40));
        assert!(m.next_deadline().is_some());
        m.cancel_all();
        assert!(m.next_deadline().is_none());
        assert!(m.poll_expired(t1 + Duration::from_secs(5)).is_empty());
    }

    #[test]
    fn timer_thread_wakes_and_dispatches_single_fallback_and_stops_cleanly() {
        let (tx, rx) = mpsc::channel();
        let state = Arc::new(AppState::new(Config::default(), None, "t".to_string(), tx));
        let timer = spawn_trigger_timer_thread(Arc::clone(&state)).unwrap();

        let triggers = ButtonTriggers {
            single: Some(shortcut_ctrl_e()),
            double: Some(shortcut_enter()),
            long: None,
        };
        let timing = TimingConfig {
            double_press_ms: 25,
            long_press_ms: 250,
        };

        assert!(state
            .trigger_engine
            .handle_down(ButtonId::KeyMenu, key_input(0x5D), &triggers, timing)
            .is_empty());
        assert!(state.trigger_engine.handle_up(ButtonId::KeyMenu).is_empty());

        let msg = rx.recv_timeout(Duration::from_millis(600)).unwrap();
        assert!(matches!(
            msg,
            WorkerMsg::ExecuteAndLog {
                button: ButtonId::KeyMenu,
                trigger: TriggerKind::Single,
                action,
                ..
            } if action == shortcut_ctrl_e()
        ));

        timer.stop();
    }
}
