use super::*;

use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};

use crate::pad::{A, B, MENU};

/// There is one library for the whole program: one test at a time.
fn alone() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The library, as a mod asks for it.
fn asked() -> usize {
    let mut object = std::ptr::null();
    assert_eq!(create(&mut object), OK);
    object as usize
}

fn reading(object: usize, slot: usize, reference: usize, kind: u32) -> Result<usize, i32> {
    let mut out = 5_usize;
    // SAFETY: the library's object, with the forms its methods have.
    let answer = unsafe {
        if slot == slot::CURRENT {
            method::<extern "system" fn(usize, u32, usize, *mut usize) -> i32>(object, slot)(object, kind, 0, &mut out)
        } else {
            method::<extern "system" fn(usize, usize, u32, usize, *mut usize) -> i32>(object, slot)(object, reference, kind, 0, &mut out)
        }
    };
    if answer == OK { Ok(out) } else { assert_eq!(out, 0); Err(answer) }
}

fn pad_in(reading: usize) -> Option<PadState> {
    let mut pad = PadState::REST;
    // SAFETY: a reading that is held.
    unsafe { method::<extern "system" fn(usize, *mut PadState) -> bool>(reading, slot::PAD)(reading, &mut pad) }.then_some(pad)
}

fn let_go(reading: usize) {
    // SAFETY: a reading that is held, once.
    unsafe { method::<extern "system" fn(usize) -> u32>(reading, slot::RELEASE)(reading) };
}

fn pressed(buttons: u32) -> PadState {
    PadState { buttons, left_trigger: 0.25, left_y: -1.0, ..PadState::REST }
}

fn typed(keys: &[u8]) -> Keys {
    keys.iter().copied().collect()
}

#[test]
fn the_game_gets_what_it_gave_when_nobody_changes_it() {
    let _alone = alone();
    let object = asked();
    assert_eq!(create(std::ptr::null_mut()), INVALID);
    for (pad, keys) in [(pressed(A | MENU), typed(b"W ")), (PadState::REST, Keys::default()), (pressed(B), typed(&[0xA0, 0x26]))] {
        assert_eq!(through(pad, keys), Some((pad, keys)));
        // A mod reads the same.
        let now = reading(object, slot::CURRENT, 0, GAMEPAD_KIND).unwrap();
        assert_eq!(pad_in(now), Some(pad));
        let_go(now);
    }
}

#[test]
fn a_mod_can_ask_for_the_readings_before_and_after() {
    let _alone = alone();
    let object = asked();
    for buttons in [A, B, MENU] {
        show(pressed(buttons), None);
    }
    // (The same again is no new reading.)
    show(pressed(MENU), None);
    let last = reading(object, slot::CURRENT, 0, GAMEPAD_KIND).unwrap();
    let before = reading(object, 6, last, GAMEPAD_KIND).unwrap();
    assert_eq!((pad_in(last).unwrap().buttons, pad_in(before).unwrap().buttons), (MENU, B));
    let after = reading(object, 5, before, GAMEPAD_KIND).unwrap();
    assert_eq!(after, last);
    assert_eq!(reading(object, 5, last, GAMEPAD_KIND), Err(NO_READING));
    assert_eq!(reading(object, 5, 0, GAMEPAD_KIND), Err(INVALID));
    // One that is held stays whole however many come after it, but nothing is beside it any more.
    for i in 0..2 * KEPT as u32 {
        show(pressed(if i % 2 == 0 { A } else { B }), None);
    }
    assert_eq!(pad_in(before).unwrap().buttons, B);
    assert_eq!(reading(object, 5, before, GAMEPAD_KIND), Err(TOO_OLD));
    [last, before, after].into_iter().for_each(let_go);
}

#[test]
fn a_reading_ends_with_its_last_hold() {
    let _alone = alone();
    let object = asked();
    show(pressed(A), None);
    let now = reading(object, slot::CURRENT, 0, GAMEPAD_KIND).unwrap();
    // SAFETY: a reading that is held; the count is asked for by a hold more, which is given back.
    let count = || unsafe {
        method::<extern "system" fn(usize) -> u32>(now, 1)(now);
        method::<extern "system" fn(usize) -> u32>(now, slot::RELEASE)(now)
    };
    assert_eq!(count(), 2, "the library's and ours");
    for _ in 0..3 {
        through(pressed(A), Keys::default());
    }
    assert_eq!(count(), 2, "what the game asks for is given back");
    let_go(now);
}

#[test]
fn the_devices_say_what_they_are() {
    let _alone = alone();
    let object = asked();
    show(pressed(A), Some(typed(b"W")));
    for (kind, index) in [(GAMEPAD_KIND, PAD), (KEYBOARD_KIND, KEYBOARD)] {
        let now = reading(object, slot::CURRENT, 0, kind).unwrap();
        let mut device = std::ptr::null::<Device>();
        // SAFETY: a reading that is held and its device, with the forms their methods have.
        unsafe {
            assert_eq!(method::<extern "system" fn(usize) -> u32>(now, 3)(now), kind);
            method::<extern "system" fn(usize, *mut *const Device)>(now, 6)(now, &mut device);
            assert_eq!(index_of(device), Some(index));
            assert_eq!(method::<extern "system" fn(usize) -> u32>(device as usize, 4)(device as usize), CONNECTED);
            let info = method::<extern "system" fn(usize) -> *const Info>(device as usize, 3)(device as usize);
            assert_eq!((*info).supported_input, kind);
            let mut same = std::ptr::null::<Device>();
            let by_name: extern "system" fn(usize, *const [u8; 32], *mut *const Device) -> i32 = method(object, 16);
            assert_eq!(by_name(object, &(*info).id, &mut same), OK);
            assert_eq!(same, device);
        }
        let_go(now);
    }
}

static HEARD: Mutex<Vec<(u64, usize, u32, u32)>> = Mutex::new(Vec::new());

unsafe extern "system" fn hears(token: u64, context: *mut c_void, device: *const Device, _: u64, is: u32, was: u32) {
    // (It asks the library back, as mods do.)
    let_go(reading(ours(), slot::CURRENT, 0, GAMEPAD_KIND).unwrap());
    HEARD.lock().unwrap().push((token, context as usize + index_of(device).unwrap(), is, was));
}

#[test]
fn a_mod_hears_of_the_devices_at_once_or_with_the_next_frame() {
    let _alone = alone();
    let object = asked();
    show(PadState::REST, None);
    let register = |kinds: u32, enumerate: u32| {
        let mut token = 0;
        assert_eq!(on_device(object, std::ptr::null(), kinds, CONNECTED, enumerate, 100 as *mut c_void, Some(hears), &mut token), OK);
        token
    };
    let heard = || std::mem::take(&mut *HEARD.lock().unwrap());
    let at_once = register(GAMEPAD_KIND | KEYBOARD_KIND, 1);
    assert_eq!(heard(), [(at_once, 100 + PAD, CONNECTED, 0), (at_once, 100 + KEYBOARD, CONNECTED, 0)]);
    register(GAMEPAD_KIND, 0);
    let (later, gone) = (register(GAMEPAD_KIND, LATER), register(GAMEPAD_KIND, LATER));
    assert!(unregister(object, gone, 0));
    assert_eq!(heard(), []);
    show(PadState::REST, None);
    assert_eq!(heard(), [(later, 100 + PAD, CONNECTED, 0)]);
    show(PadState::REST, None);
    assert_eq!(heard(), []);
}

/// Puts `function` into the table at `entry`, as a mod does, and gives back what was there.
fn put(entry: *const *const (), function: *const ()) -> *const () {
    // SAFETY: an entry of a table of ours, made writable first; nobody else is at it.
    unsafe {
        let (entry, mut before) = (entry.cast_mut(), 0);
        assert_ne!(VirtualProtect(entry.cast(), size_of::<usize>(), PAGE_READWRITE, &mut before), 0);
        let was = entry.read_volatile();
        entry.write_volatile(function);
        was
    }
}

/// A mod's menu that A works: the game does not get it, and what no pad reads neither.
extern "system" fn without_a(this: *const Reading, out: *mut PadState) -> bool {
    // SAFETY: a reading of ours, and the caller's place.
    unsafe {
        let there = pad_state(this, out);
        (*out).buttons &= !A;
        ((*out).right_x, (*out).left_trigger) = (f32::NAN, 7.0);
        there
    }
}

#[test]
fn what_a_mod_takes_from_the_pad_does_not_reach_the_game() {
    let _alone = alone();
    asked();
    let was = put(&READING.0[slot::PAD], without_a as *const ());
    let through = through(pressed(A | B), typed(b"W"));
    put(&READING.0[slot::PAD], was);
    assert_eq!(through, Some((PadState { left_trigger: 1.0, ..pressed(B) }, typed(b"W"))));
}

/// A mod's own library: it reads ours, turns A into B, and has a key of its own.
mod theirs {
    use super::*;

    #[repr(C)]
    pub(super) struct Theirs(*const [usize; 25]);
    // SAFETY: an address that does not change.
    unsafe impl Send for Theirs {}
    // SAFETY: as above.
    unsafe impl Sync for Theirs {}

    static TABLE: LazyLock<[usize; 25]> = LazyLock::new(|| {
        let mut table = [0; 25];
        table[slot::RELEASE] = released as *const () as usize;
        table[slot::CURRENT] = current as *const () as usize;
        table[slot::KEY_COUNT] = one as *const () as usize;
        table[slot::KEYS] = key as *const () as usize;
        table[slot::PAD] = pad as *const () as usize;
        table
    });
    static OBJECT: LazyLock<Theirs> = LazyLock::new(|| Theirs(&*TABLE));
    pub(super) static HOLDS: AtomicUsize = AtomicUsize::new(0);

    pub(super) extern "system" fn create(out: *mut usize) -> i32 {
        assert_eq!(asked(), ours());
        // SAFETY: the caller's place.
        unsafe { out.write(&raw const *OBJECT as usize) };
        OK
    }
    extern "system" fn current(this: usize, _: u32, _: usize, out: *mut usize) -> i32 {
        HOLDS.fetch_add(1, Relaxed);
        // SAFETY: the caller's place.
        unsafe { out.write(this) };
        OK
    }
    extern "system" fn released(_: usize) -> u32 {
        HOLDS.fetch_sub(1, Relaxed) as u32
    }
    extern "system" fn pad(_: usize, out: *mut PadState) -> bool {
        let now = reading(ours(), slot::CURRENT, 0, GAMEPAD_KIND).unwrap();
        let read = pad_in(now).unwrap();
        let_go(now);
        // SAFETY: the caller's place.
        unsafe { out.write(PadState { buttons: if read.buttons & A != 0 { B } else { 0 }, ..read }) };
        true
    }
    extern "system" fn one(_: usize) -> u32 {
        1
    }
    extern "system" fn key(_: usize, count: u32, out: *mut KeyState) -> u32 {
        assert_eq!(count, 1);
        // SAFETY: the caller's room for one.
        unsafe { out.write(KeyState { virtual_key: b'M', ..Default::default() }) };
        1
    }
}

#[test]
fn a_mods_own_library_is_the_one_the_game_gets() {
    let _alone = alone();
    let mut slot = Box::new(0x8000_0000_0000_0001_usize);
    begin(&raw const *slot as usize);
    asked();
    let (pad, keys) = (pressed(A), typed(b"W"));
    // Not bound yet, and bound to ours.
    assert_eq!(through(pad, keys), Some((pad, keys)));
    *slot = create as *const () as usize;
    assert_eq!(through(pad, keys), Some((pad, keys)));
    // SAFETY: the slot, which the code above reads as a word that may change.
    unsafe { (&raw mut *slot).write_volatile(theirs::create as *const () as usize) };
    let there = through(pad, keys);
    assert_eq!(there, Some((pressed(B), typed(b"M"))));
    assert_eq!(theirs::HOLDS.load(Relaxed), 0);
    begin(0);
    THEIRS.store(0, Relaxed);
}

extern "system" fn gives_nothing(_: *mut usize) -> i32 {
    NOT_MADE
}

#[test]
fn a_mods_library_that_gives_nothing_leaves_the_game_ours() {
    let _alone = alone();
    let slot = Box::new(gives_nothing as *const () as usize);
    begin(&raw const *slot as usize);
    asked();
    let (pad, keys) = (pressed(A), typed(b"W"));
    for _ in 0..2 {
        assert_eq!(through(pad, keys), Some((pad, keys)));
    }
    begin(0);
    THEIRS.store(0, Relaxed);
}

#[test]
fn only_who_has_both_places_brings_controls() {
    let _alone = alone();
    let (camera, update) = (crate::mouselook::camera(), crate::native_actions::update());
    // A program that has only those two places.
    let size = camera.0.max(update.0) + 64;
    let mut program = vec![0_u8; size];
    let mut found = |changed: [bool; 2]| {
        for ((place, entry), changed) in [camera, update].into_iter().zip(changed) {
            program[place..place + entry.len()].copy_from_slice(entry);
            if changed {
                program[place] = 0xE9;
            }
        }
        // SAFETY: memory with those places in it.
        unsafe { look_for_controls(program.as_ptr() as usize) };
        CONTROLS.swap(false, Relaxed)
    };
    assert_eq!([[false; 2], [true, false], [false, true], [true; 2]].map(&mut found), [false, false, false, true]);
}

/// (After tikD1337's pull request 1239.)
#[test]
fn controls_of_somebody_else_win_over_all_of_ours() {
    if crate::alone(
        concat!(module_path!(), "::controls_of_somebody_else_win_over_all_of_ours"),
        &[("FRUKI_MOTOR_PC_CONTROLS", &" ExTeRnAl "), ("FRUKI_MOTOR_MNK", &"1"), ("FRUKI_MOTOR_NO_PADS", &"0")],
    ) {
        assert!(controls_are_a_mods() && !crate::truekeys::on() && !crate::mnk::enabled());
        assert!(crate::mnk::aim_settings().is_none() && !crate::pads::left_out());
    }
    assert!(![None, Some(""), Some("fruki"), Some("truekeys"), Some("unknown")].into_iter().any(is_external));
}
