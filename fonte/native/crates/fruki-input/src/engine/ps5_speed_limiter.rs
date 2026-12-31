//! Restore the PS5 driving branch. Use the game's route-based throttle while
//! preserving the driver's brake. The R2 notch runs in a different routine.
//!
//! Adapted from StuartVoid/dualsense-ps5-compatibility v1.3.0 (`src/limiter.rs`),
//! ported from Chris346logo/dualsense-ps5-parity 1.3 (GPL-3.0-or-later).
//! Modified for the base on 2026-12-26 to use its engine bindings and HID connection state.

use super::{Call, at};
use crate::options::{self, ControllerOption};
use crate::{haptics, playstation};

engine! {
    KILL_SWITCH() -> u8 = 0x4FA_7490;
    SLOT_18(u32) -> usize = 0x505_72A0;
    SET_FLAG(usize, u32, u8) = 0x1A7_B4D0;
    UPDATE(usize) = 0x2E1_6180;
    DRIVER_CHECK(usize, u8) -> u8 = 0x4FE_3840;
    VEHICLE_CHECK(u32, u8) -> u8 = 0x4EB_36C0;
}

const SITE: usize = 0x381_FEE6;
const CALL: [u8; 5] = [0xE8, 0xA5, 0x75, 0x78, 0x01];
// mov rcx,rdi; mov [rsi+114h],ebp. Skip this timestamp while the game rearms.
const STAMP: [u8; 9] = [0x48, 0x89, 0xF9, 0x89, 0xAE, 0x14, 0x01, 0x00, 0x00];
const UPDATE_SITE: usize = SITE + CALL.len() + STAMP.len();
const AFTER_PEDALS: usize = 0x381_FF77;
const RESUME: [u8; 5] = [0xC4, 0xC1, 0x7A, 0x10, 0x37];

fn image_fits(size: usize) -> bool {
    let entries = [KILL_SWITCH.rva, SLOT_18.rva, SET_FLAG.rva, UPDATE.rva, DRIVER_CHECK.rva, VEHICLE_CHECK.rva];
    UPDATE_SITE + CALL.len() <= size
        && AFTER_PEDALS + RESUME.len() <= size
        && entries.iter().all(|&rva| rva < size)
}

#[test]
fn image_must_include_the_last_engine_entry() {
    assert!(!image_fits(SLOT_18.rva));
    assert!(image_fits(SLOT_18.rva + 1));
}

/// Called after the engine base is set, before any game code runs.
pub(crate) unsafe fn install(base: usize, size: usize) -> Result<(), String> {
    if base == 0 || at(0) != base || !image_fits(size) {
        return Err("unexpected game image".into());
    }
    // SAFETY: the supported image contains both resume sites.
    // vmovss xmm6, [r15] starts the target-speed cap after pedal blending.
    let resume = unsafe { std::slice::from_raw_parts(at(AFTER_PEDALS) as *const u8, RESUME.len()) };
    let code =
        unsafe { std::slice::from_raw_parts(at(SITE + CALL.len()) as *const u8, STAMP.len() + CALL.len()) };
    if !code.starts_with(&STAMP)
        || resume != RESUME
        || !fruki_loader::callhook::is_call_to(
            &code[STAMP.len()..],
            at(UPDATE_SITE),
            at(UPDATE.rva),
        )
    {
        return Err("unexpected driving code".into());
    }
    // SAFETY: startup only. The loader also checks the original call before replacing it.
    unsafe { fruki_loader::call_site(at(SITE), &CALL, stub as *const () as usize) }
        .map_err(|e| e.to_string())
}

// The stub copies these registers in field order. R15, R14 and RBX point
// to the gas, brake and brake output slots. XMM7 and XMM6 hold pedal values.
#[repr(C)]
struct Frame {
    gas: *mut f32,
    brake: *const f32,
    out: *mut f32,
    throttle: f32,
    braking: f32,
}

// Windows x64: shadow space, Frame and eight bytes for stack alignment.
#[unsafe(naked)]
extern "system" fn stub() {
    core::arch::naked_asm!(
        "sub rsp, 0x48",
        "mov [rsp + 0x20], r15",
        "mov [rsp + 0x28], r14",
        "mov [rsp + 0x30], rbx",
        "movss [rsp + 0x38], xmm7",
        "movss [rsp + 0x3c], xmm6",
        "mov rcx, rsi",
        "mov rdx, rdi",
        "lea r8, [rsp + 0x20]",
        "call {drive}",
        "add rsp, 0x48",
        "test rax, rax",
        "jnz 2f",
        "ret",
        "2:",
        "add rsp, 8",
        "mov rcx, rdi",
        "jmp rax",
        drive = sym drive,
    )
}

// Releasing R2 alone must not restart the re-arm timer. As on PS5, either
// a brake press or kickdown overrides the limiter. Both comparisons reject NaN.
fn soft_pull(throttle: f32, braking: f32) -> bool {
    throttle < 0.88 && braking <= 0.0
}

fn requested(throttle: f32, braking: f32) -> bool {
    // The input prompt can still show the keyboard during a light R2 pull.
    haptics::dualsense_connected()
        && crate::pad::playstation_in_use()
        && soft_pull(throttle, braking)
        // Off until it is chosen: a light pull would otherwise hold every car to the limit.
        && options::chosen(ControllerOption::AdaptiveSpeedLimiter) == Some(1.0)
        && playstation::enabled()
}

/// Where the stub resumes the driving routine for this frame.
/// - Ineligible (0) returns to the Xbox timestamp write, update and pedal blend.
/// - Rearming (`UPDATE_SITE`) skips the write and runs the Xbox update and blend.
/// - Active (`AFTER_PEDALS`) runs the update and PS5 pedal handling here, then
///   resumes at the game's target-speed cap.
unsafe extern "system" fn drive(state: usize, controls: usize, frame: &Frame) -> usize {
    // SAFETY: build b99f876b keeps the driving state in RSI and controls in RDI.
    // The stub supplies the driving routine's live pedal slots for this call.
    unsafe {
        // When this lookup reports an active system, PS5 also requires two
        // globals to differ. Neither has a known Xbox counterpart, so keep
        // the Xbox behavior of calling the lookup and ignoring its result.
        KILL_SWITCH.get()();
        if !requested(frame.throttle, frame.braking) || *((state + 0x28) as *const u8) != 0 {
            return 0;
        }
        let driving = *((state + 8) as *const usize);
        if driving == 0 || *((driving + 0x14D) as *const u8) != 1 {
            return 0;
        }
        let vehicle = *((driving + 8) as *const usize) & !0xF;
        if vehicle == 0 {
            return 0;
        }
        let slot = SLOT_18.get()(*((vehicle + 0x9C) as *const u32));
        if slot != 0 && *((slot + 0x12) as *const u8) & 0x10 != 0 {
            return 0;
        }
        // The game clears the stamp 1750 ms after the last ineligible frame.
        // Writing it again on every soft pull would restart the wait forever.
        let resume = resume_site(*((state + 0x114) as *const u32));
        if resume == AFTER_PEDALS {
            SET_FLAG.get()(controls, 0x20, 1);
            UPDATE.get()(controls);
            output(state, controls, frame);
        }
        at(resume)
    }
}

fn resume_site(stamp: u32) -> usize {
    if stamp == 0 { AFTER_PEDALS } else { UPDATE_SITE }
}

fn gas_output(throttle: f32, pedal: f32, bounded: bool) -> f32 {
    if bounded && throttle < pedal { throttle } else { pedal }
}

// SAFETY: called from drive with the driving routine's live objects after UPDATE.
unsafe fn output(state: usize, controls: usize, frame: &Frame) {
    // SAFETY: build b99f876b uses these fields and slots in the block we skip.
    unsafe {
        if *((controls + 0x44) as *const u8) != 1 {
            return;
        }
        let pedal = *((controls + 0x38) as *const f32);
        let flags = *((controls + 0x204) as *const u32);
        let bounded = flags & 0x20004 == 0 && {
            let driving = *((state + 8) as *const usize);
            let vehicle = *((driving + 8) as *const usize) & !0xF;
            DRIVER_CHECK.get()(vehicle, 0) == 0
                || VEHICLE_CHECK.get()(*((vehicle + 0x9C) as *const u32), 0) != 0
        };
        *frame.gas = gas_output(frame.throttle, pedal, bounded);
        // The PS5 output block keeps the driver's brake. The Xbox blend
        // would add the speed controller's brake (controls + 0x3C) when
        // the road limit drops.
        *frame.out = *frame.brake;
    }
}

#[test]
fn lower_road_limit_reduces_gas_without_adding_brake() {
    let mut controls = [0u32; 0x208 / 4];
    controls[0x204 / 4] = 4; // Direct pedal output, no vehicle lookup.
    let (mut gas, mut out) = (0.7, -1.0);
    for (ready, target, automatic, brake, expected) in [
        (1, 0.6f32, 0.0f32, 0.0, (0.6, 0.0)),
        (1, 0.0, 0.8, 0.0, (0.0, 0.0)),
        (1, 0.0, 0.8, 0.2, (0.0, 0.2)),
        (0, 0.5, 0.0, 0.0, (0.0, 0.2)), // No output, keep both previous slots.
    ] {
        let frame = Frame {
            gas: &raw mut gas,
            brake: &raw const brake,
            out: &raw mut out,
            throttle: 0.7,
            braking: 0.0,
        };
        controls[0x44 / 4] = ready;
        controls[0x38 / 4] = target.to_bits();
        controls[0x3C / 4] = automatic.to_bits();
        // SAFETY: the aligned buffer covers all fields read on this path.
        unsafe { output(0, controls.as_ptr() as usize, &frame) };
        assert_eq!((gas, out), expected);
    }
}

#[test]
fn bounded_gas_respects_both_the_driver_and_the_road_limit() {
    assert_eq!(gas_output(0.4, 0.7, true), 0.4);
    assert_eq!(gas_output(0.4, 0.2, true), 0.2);
    assert_eq!(gas_output(0.4, 0.7, false), 0.7);
}

#[test]
fn disabled_adaptive_triggers_override_the_limiter() {
    let this = concat!(module_path!(), "::disabled_adaptive_triggers_override_the_limiter");
    if !crate::alone(this, &[("FRUKI_MOTOR_DS_TRIGGERS", &"0")]) {
        return;
    }
    haptics::dualsense_open(true);
    assert!(crate::dualsense::say("ds_speed_limiter", "1"));
    assert!(!requested(0.2, 0.0));
}

#[test]
fn light_pull_follows_the_open_dualsense() {
    let this = concat!(module_path!(), "::light_pull_follows_the_open_dualsense");
    if !crate::alone(this, &[("FRUKI_MOTOR_DS_TRIGGERS", &"1")]) {
        return;
    }
    use crate::pad::{LastInput, note_input};
    note_input(LastInput::PlayStationPad);
    assert!(!requested(0.2, 0.0));
    haptics::dualsense_open(true);
    assert!(!requested(0.2, 0.0), "off until it is chosen");
    assert!(crate::dualsense::say("ds_speed_limiter", "1"));
    assert!(requested(0.2, 0.0));
    note_input(LastInput::KeyboardMouse);
    assert!(requested(0.0, 0.0));
    assert!(requested(0.2, 0.0));
    note_input(LastInput::PlayStationPad);
    assert!(crate::dualsense::say("ds_speed_limiter", "0"));
    assert!(!requested(0.2, 0.0));
    assert!(crate::dualsense::say("ds_speed_limiter", "1"));
    assert!(requested(0.2, 0.0));
    note_input(LastInput::Pad);
    assert!(!requested(0.2, 0.0));
    note_input(LastInput::KeyboardMouse);
    assert!(!requested(0.2, 0.0));
    note_input(LastInput::PlayStationPad);
    assert!(requested(0.2, 0.0));
    haptics::dualsense_open(false);
    assert!(!requested(0.2, 0.0));
}

#[test]
fn kickdown_and_braking_override_until_the_game_clears_the_stamp() {
    assert!(soft_pull(0.0, 0.0));
    assert!(soft_pull(0.70, 0.0));
    assert!(soft_pull(0.879, 0.0));
    assert!(!soft_pull(0.88, 0.0));
    assert!(!soft_pull(0.70, 0.01));
    assert!(!soft_pull(f32::NAN, 0.0));
    assert!(!soft_pull(0.7, f32::NAN));

    // Reapplying R2 must skip the stamp write even while waiting.
    assert_eq!(resume_site(4200), UPDATE_SITE);
    assert_eq!(resume_site(0), AFTER_PEDALS);
}
