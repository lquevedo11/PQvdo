//! What the player sees while something takes minutes before the game's own window is there (docs/PC_RENDER.md, "Pipelines before play"): what is being
//! done, how far it is, how long that takes, and a button to go on without waiting.
//!
//! It is a small window of its own, painted like a panel and with a thread of its own, so that it answers while the rest works. It stays until the
//! game's window is in front. If it went before that, Windows would hand the foreground to another program, and the game would begin behind that one.
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering::{Acquire, Release};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8};
use std::sync::mpsc::channel;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, ScreenToClient,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_RETURN, VK_SPACE};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::f1::i18n;
use super::page::{ACCENT, FAINT, How, INK, Page, QUIET, Shape, Side, TEXT};
use super::paint::{Canvas, paint};

/// What the player wants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Wish {
    Wait,
    /// To play now.
    GoOn,
    /// Not to play at all: the window was closed.
    End,
}

/// What stands in the window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Now {
    /// How far it is: all of it is one.
    part: f32,
    left: Option<Duration>,
    /// It is over, and the game is starting.
    begins: bool,
}

/// What the pointer can be over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Spot {
    None,
    Button,
    Close,
}

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static WISH: AtomicU8 = AtomicU8::new(Wish::Wait as u8);
/// What stands there, and since when it says how long it takes.
static NOW: Mutex<(Now, Option<Instant>)> = Mutex::new((Now { part: 0.0, left: None, begins: false }, None));
static OVER: AtomicU8 = AtomicU8::new(Spot::None as u8);
static DOWN: AtomicU8 = AtomicU8::new(Spot::None as u8);
/// It is to be painted anew, and has been told so.
static STALE: AtomicBool = AtomicBool::new(false);

/// Messages of ours: something in it is new; it is not needed any more.
const NEW: u32 = WM_APP + 1;
const GOES: u32 = WM_APP + 2;
/// Windows': the pointer went.
const WM_MOUSELEAVE: u32 = 0x02A3;

fn now() -> MutexGuard<'static, (Now, Option<Instant>)> {
    NOW.lock().unwrap_or_else(PoisonError::into_inner)
}

// ---- What others say to it ---------------------------------------------------------------------------------------------------------------

/// Shows it. Whether it is there: without it all goes on the same, only nobody sees it.
pub(crate) fn open() -> bool {
    *now() = Default::default();
    WISH.store(Wish::Wait as u8, Release);
    let (tell, there) = channel();
    let lives = move || {
        let window = make();
        let _ = tell.send(window.is_some());
        if window.is_some() {
            // SAFETY: messages for this thread's window, with room for one.
            unsafe {
                let mut message: MSG = std::mem::zeroed();
                while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
        }
    };
    std::thread::Builder::new().name("pc-waiting".into()).spawn(lives).is_ok() && there.recv() == Ok(true)
}

/// This part of it is done (all is one), and the rest takes so long.
pub(crate) fn at(part: f32, left: Option<Duration>) {
    /// (Or it would jump to and fro between two numbers.)
    const STAYS: Duration = Duration::from_secs(3);
    let mut n = now();
    let (was, since) = *n;
    let left = if was.left.is_none() || since.is_none_or(|s| s.elapsed() >= STAYS) { left } else { was.left };
    let is = Now { part: part.clamp(0.0, 1.0), left, ..was };
    if is != was {
        *n = (is, if left == was.left { since } else { Some(Instant::now()) });
        drop(n);
        anew();
    }
}

pub(crate) fn wish() -> Wish {
    match WISH.load(Acquire) {
        1 => Wish::GoOn,
        2 => Wish::End,
        _ => Wish::Wait,
    }
}

/// There is nothing to wait for any more but the game's own window.
pub(crate) fn begins() {
    now().0.begins = true;
    anew();
}

/// The game's window is in front.
pub(crate) fn over() {
    post(GOES);
}

fn post(message: u32) {
    let window = WINDOW.load(Acquire);
    if window != 0 {
        // SAFETY: a message with nothing in it, for a window of ours. (If that has gone, Windows says no.)
        unsafe { PostMessageW(window as HWND, message, 0, 0) };
    }
}

fn anew() {
    if !STALE.swap(true, Release) {
        post(NEW);
    }
}

// ---- What stands in it -------------------------------------------------------------------------------------------------------------------

/// Its size, in the height of its text; how far everything is from its edges; and where one can press.
const SIZE_OF: [f32; 2] = [36.0, 18.0];
const MARGIN: f32 = 2.2;
/// (The first button: 36 lines of 1080 high.)
const BUTTON: [[f32; 2]; 2] = [[SIZE_OF[0] - MARGIN - 11.5, 13.95], [11.5, 2.25]];
const CLOSE: [[f32; 2]; 2] = [[SIZE_OF[0] - MARGIN - 1.55, 0.8], [2.3, 2.3]];

/// Which build this is: what a player is asked for first when something goes wrong here.
const VERSION: &str = match option_env!("FRUKI_MOTOR_BUILD_ID") {
    Some(id) => id,
    None => "dev",
};

/// The height of its text on a screen that shows everything as large as it is.
const EM: f32 = 16.0;

/// Deep black that runs down into the night's blue, as the launcher's own window of this has it: the mark and whose it is, what is
/// being done and why, how far it is on a thin bar, how long the rest takes, and the first button to go on without waiting. Its words are
/// the ones the launcher's window has (`preload.*`), in the player's language.
fn page(now: &Now, over: Spot) -> Page {
    const ROOM: f32 = SIZE_OF[0] - 2.0 * MARGIN;
    // (Once the game starts there is nothing to press: the window is only as high as what is left to say.)
    let mut page = Page::window([SIZE_OF[0], if now.begins { 14.6 } else { SIZE_OF[1] }]);
    page.signed([MARGIN, 1.25]);
    page.words([MARGIN + ROOM / 2.0, 1.25], [ROOM / 2.0 - 2.0, 1.38], VERSION, How::of(QUIET).em(0.8).at(Side::Right));
    if over == Spot::Close {
        page.shape(CLOSE[0], CLOSE[1], Shape::Round(9.0, TEXT, 0.15));
    }
    page.words(CLOSE[0], CLOSE[1], "\u{d7}", How::of(if over == Spot::Close { TEXT } else { QUIET }).em(1.35).at(Side::Middle));
    page.shape([MARGIN, 3.75], [ROOM, 0.1], Shape::Line);
    page.words([MARGIN, 4.6], [ROOM, 2.4], i18n::text("preload.title"), How::of(TEXT).em(1.6).bold());
    page.words([MARGIN, 7.25], [ROOM, 2.7], i18n::text("preload.description"), How::of(QUIET).wrap());
    let part = if now.begins { 1.0 } else { now.part };
    page.shape([MARGIN, 10.5], [ROOM, 0.6], Shape::Progress(part));
    if now.begins {
        page.words([MARGIN, 11.45], [ROOM, 1.5], i18n::text("profiles.launching"), How::of(TEXT).bold());
        return page;
    }
    page.words([MARGIN, 11.45], [ROOM / 2.0, 1.5], format!("{} %", (part * 100.0) as u32), How::of(TEXT).bold());
    page.words([MARGIN + ROOM / 2.0, 11.45], [ROOM / 2.0, 1.5], how_long(now.left), How::of(QUIET).at(Side::Right));
    let [[x, y], [w, h]] = BUTTON;
    if over == Spot::Button {
        // (The pointer is over it: a ring of the accent around it.)
        page.shape([x - 0.19, y - 0.19], [w + 0.38, h + 0.38], Shape::Round(9.0, ACCENT, 1.0));
    }
    page.shape(BUTTON[0], BUTTON[1], Shape::First);
    page.words([x + 0.8, y], [w - 1.6, h], i18n::text("preload.play_now"), How::of(INK).bold().at(Side::Middle));
    page.words([MARGIN, y - 0.45], [ROOM - w - 1.6, 3.15], i18n::text("preload.play_now_description"), How::of(FAINT).em(0.82).wrap());
    page
}

/// How long the rest takes, as it was worked out; nothing while that is not known.
fn how_long(left: Option<Duration>) -> String {
    match left.map(|l| l.as_secs().div_ceil(60)) {
        None => String::new(),
        Some(0 | 1) => i18n::text("preload.progress.minute_left").into(),
        Some(minutes) => i18n::format("preload.progress.minutes_left", &[&minutes]),
    }
}

/// What of it a place in the window belongs to.
fn spot(at: [f32; 2], em: f32, begins: bool) -> Spot {
    let on = |[[x, y], [w, h]]: [[f32; 2]; 2]| at[0] >= x * em && at[0] < (x + w) * em && at[1] >= y * em && at[1] < (y + h) * em;
    if on(CLOSE) {
        Spot::Close
    } else if on(BUTTON) && !begins {
        Spot::Button
    } else {
        Spot::None
    }
}

// ---- The window --------------------------------------------------------------------------------------------------------------------------

pub(super) fn em(window: HWND) -> f32 {
    // SAFETY: a plain question.
    EM * unsafe { GetDpiForWindow(window) }.max(96) as f32 / 96.0
}

fn make() -> Option<HWND> {
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    // (Nothing looks for the window by its class. Its name is the game's own window's, which comes after it.)
    let (class, name) = (wide("fruki-waiting"), wide("FRUKI"));
    // SAFETY: plain creations, with texts that have an end; the window belongs to this thread.
    unsafe {
        let module = GetModuleHandleW(null());
        let of = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedure),
            hInstance: module,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        // (It may be there from the last time.)
        RegisterClassExW(&of);
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut screen: MONITORINFO = std::mem::zeroed();
        screen.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut screen);
        let r = crate::system::screens::first().map_or(screen.rcWork, |s| s.free);
        let (more, style) = (WS_EX_LAYERED | WS_EX_APPWINDOW, WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX);
        // (How large everything is shown is the screen's: the window is there first, and then as large as that makes it.)
        let window = CreateWindowExW(more, class.as_ptr(), name.as_ptr(), style, r.left, r.top, 1, 1, null_mut(), null_mut(), module, null());
        if window.is_null() {
            return None;
        }
        let size = SIZE_OF.map(|n| (n * em(window)).ceil() as i32);
        let at = [(r.left + r.right - size[0]) / 2, (r.top + r.bottom - size[1]) / 2];
        // (A test's window keeps out of the way of whoever works at this PC: left of the first screen, and not in front.)
        let at = if cfg!(test) { [-960 - size[0] / 2, at[1]] } else { at };
        SetWindowPos(window, null_mut(), at[0], at[1], 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        WINDOW.store(window as isize, Release);
        crate::system::iconed(window);
        show(window);
        ShowWindow(window, if cfg!(test) { SW_SHOWNOACTIVATE } else { SW_SHOW });
        if !cfg!(test) {
            SetForegroundWindow(window);
        }
        Some(window)
    }
}

/// Paints it, and makes it as large as that is.
fn show(window: HWND) {
    STALE.store(false, Release);
    let is = now().0;
    let over = [Spot::None, Spot::Button, Spot::Close][usize::from(OVER.load(Acquire).min(2))];
    put(window, &page(&is, over), em(window));
}

/// Paints a page into a layered window of this thread.
pub(super) fn put(window: HWND, page: &Page, em: f32) {
    let painted = paint(page, em);
    let there = painted.and_then(|(size, texels)| {
        let mut canvas = Canvas::new(size.map(|n| n as usize))?;
        canvas.texels().copy_from_slice(&texels);
        Ok((size, canvas))
    });
    let Ok((size, canvas)) = there else { return };
    let size = SIZE { cx: size[0] as i32, cy: size[1] as i32 };
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    // SAFETY: a window of this thread and a picture as large as is said.
    unsafe { UpdateLayeredWindow(window, null_mut(), null(), &size, canvas.dc(), &POINT { x: 0, y: 0 }, 0, &blend, ULW_ALPHA) };
}

/// The pointer is over something else.
fn over_is(window: HWND, spot: Spot) {
    if OVER.swap(spot as u8, Release) != spot as u8 {
        show(window);
    }
}

fn wants(what: Wish) {
    WISH.store(what as u8, Release);
}

extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    const STILL_DOWN: isize = 1 << 30;
    let place = |lparam: LPARAM| POINT { x: i32::from(lparam as i16), y: i32::from((lparam >> 16) as i16) };
    let on = |at: POINT| spot([at.x as f32, at.y as f32], em(window), now().0.begins);
    match message {
        NEW => show(window),
        // SAFETY: this thread's window.
        GOES => _ = unsafe { DestroyWindow(window) },
        WM_DESTROY => {
            WINDOW.store(0, Release);
            // SAFETY: a plain call: this thread is done.
            unsafe { PostQuitMessage(0) };
        }
        WM_CLOSE => {
            wants(Wish::End);
            // (What is begun comes to its end first; nobody has to look at that.)
            // SAFETY: this thread's window.
            unsafe { ShowWindow(window, SW_HIDE) };
        }
        // Everywhere but where one can press it is held like by its title.
        WM_NCHITTEST => {
            let mut at = place(lparam);
            // SAFETY: a plain conversion.
            unsafe { ScreenToClient(window, &mut at) };
            return if on(at) == Spot::None { HTCAPTION } else { HTCLIENT } as LRESULT;
        }
        WM_MOUSEMOVE => {
            let mut leaves = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 };
            // SAFETY: a plain request.
            unsafe { TrackMouseEvent(&mut leaves) };
            over_is(window, on(place(lparam)));
        }
        WM_MOUSELEAVE => over_is(window, Spot::None),
        WM_LBUTTONDOWN => DOWN.store(on(place(lparam)) as u8, Release),
        WM_LBUTTONUP => {
            let was = DOWN.swap(Spot::None as u8, Release);
            match on(place(lparam)) {
                Spot::Button if was == Spot::Button as u8 => wants(Wish::GoOn),
                // SAFETY: a message for this thread's window.
                Spot::Close if was == Spot::Close as u8 => _ = unsafe { PostMessageW(window, WM_CLOSE, 0, 0) },
                _ => {}
            }
        }
        WM_KEYDOWN if lparam & STILL_DOWN == 0 && [VK_RETURN, VK_SPACE].contains(&(wparam as u16)) && !now().0.begins => wants(Wish::GoOn),
        WM_DPICHANGED if lparam != 0 => {
            // SAFETY: Windows sends the place it proposes along.
            let r = unsafe { *(lparam as *const RECT) };
            // SAFETY: this thread's window.
            unsafe { SetWindowPos(window, null_mut(), r.left, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
            show(window);
        }
        // SAFETY: as Windows gave them.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_how_far_it_is_and_how_long_it_takes() {
        // (The words are the languages' files': read here as English has them, whatever this PC speaks.)
        let words = |now: &Now| i18n::in_english(|| page(now, Spot::None).text().join("|"));
        let is = Now { part: 0.439, left: Some(Duration::from_secs(341)), begins: false };
        let text = words(&is);
        for part in ["FRUKI", "43 %", "about 6 min left", "Play now"] {
            assert!(text.contains(part), "{part}: {text}");
        }
        assert!(!text.contains("preload."), "{text}");
        let long = |s| i18n::in_english(|| how_long(Some(Duration::from_secs(s))));
        assert_eq!([long(0), long(59), long(60), long(61)], ["about a minute left", "about a minute left", "about a minute left", "about 2 min left"]);
        assert_eq!(how_long(None), "", "nothing is said of it before it is known");
        // Nothing to press when the game starts, and everything is done.
        let text = words(&Now { begins: true, ..is });
        assert!(text.contains("Launching game") && !text.contains("Play now") && !text.contains('%'), "{text}");
        assert!(words(&Now::default()).contains("0 %"));
        // Whose window it is, and of which version, at any time.
        for now in [Now::default(), Now { begins: true, ..is }] {
            assert!(page(&now, Spot::None).text().contains(&VERSION));
        }
        // The bar is as far as the work is, and full once the game starts.
        let bar = |now: &Now| page(now, Spot::None).marks.iter().find_map(|m| if let super::super::page::Mark::Shape { shape: Shape::Progress(part), .. } = m { Some(*part) } else { None });
        assert_eq!((bar(&is), bar(&Now { begins: true, ..is })), (Some(0.439), Some(1.0)));
    }

    #[test]
    fn one_can_press_the_button_and_the_cross() {
        let at = |x: f32, y: f32| spot([x * 20.0, y * 20.0], 20.0, false);
        assert_eq!((at(28.0, 15.0), at(28.0, 13.0), at(5.0, 15.0), at(33.4, 1.9), at(20.0, 3.0)), (Spot::Button, Spot::None, Spot::None, Spot::Close, Spot::None));
        assert_eq!(spot([560.0, 300.0], 20.0, true), Spot::None);
    }

    /// (With `FRUKI_MOTOR_TEST_PICTURES` the window's picture is written there, to be looked at: half done and once the game starts, with the
    /// pointer over nothing and over the button, as on a screen that shows everything as large as it is and on one that shows it twice as
    /// large.)
    #[test]
    fn it_is_painted_in_the_look() {
        let half = Now { part: 0.439, left: Some(Duration::from_secs(341)), begins: false };
        let ([w, h], texels) = paint(&page(&half, Spot::None), EM).unwrap();
        let at = |x: f32, y: f32| texels[((y * EM) as u32 * w + (x * EM) as u32) as usize];
        assert_eq!([w, h], SIZE_OF.map(|n| (n * EM).ceil() as u32));
        assert!(texels[0] == 0 && at(18.0, 9.0) >> 24 == 255, "it covers what is under it, but for its round corners");
        // The first button is green with dark words; under the pointer nothing of it moves.
        let [[x, y], [bw, bh]] = BUTTON;
        assert!([0, 8].iter().all(|shift| at(x + 0.6, y + bh / 2.0) >> shift & 255 > 170), "{:08x}", at(x + 0.6, y + bh / 2.0));
        let over = paint(&page(&half, Spot::Button), EM).unwrap().1;
        assert_eq!(over[((y + bh / 2.0) * EM) as usize * w as usize + ((x + bw / 2.0) * EM) as usize], at(x + bw / 2.0, y + bh / 2.0));
        assert_ne!(over, texels);
        // It is painted before anything is known too (how long it takes is not said then), and lower once the game starts.
        let first = paint(&page(&Now::default(), Spot::None), EM).unwrap().0;
        let last = paint(&page(&Now { begins: true, ..half }, Spot::None), EM).unwrap().0;
        assert!(first == [w, h] && last[0] == w && last[1] < h);
        super::super::paint::tests::pictured(|language, lines, em| {
            let em = em * EM / 16.875;
            let starts = Now { begins: true, ..half };
            for (name, now, over) in [("mitad", half, Spot::None), ("mitad-sobre", half, Spot::Button), ("empieza", starts, Spot::None), ("empieza-cerrar", starts, Spot::Close)] {
                let (size, texels) = paint(&page(&now, over), em).unwrap();
                super::super::paint::tests::picture(&format!("waiting-{name}-{language}-{lines}"), size, &texels, 24);
            }
        });
    }

    /// The window itself, as Windows has it: what is pressed on it is heard, and it goes when it is told to. (It keeps out of the way:
    /// see [`make`].)
    #[test]
    fn the_window_hears_what_is_pressed_and_goes_when_it_is_told_to() {
        assert!(open());
        let window = WINDOW.load(Acquire) as HWND;
        assert!(!window.is_null() && wish() == Wish::Wait);
        at(0.43, Some(Duration::from_secs(341)));
        let em = em(window);
        let middle = |[[x, y], [w, h]]: [[f32; 2]; 2]| (((y + h / 2.0) * em) as isize) << 16 | ((x + w / 2.0) * em) as isize;
        // SAFETY: messages for a window of this process; they are answered before this goes on.
        let send = |message, wparam, lparam| unsafe { SendMessageW(window, message, wparam, lparam) };
        // Pressed beside the button and let go on it: that is nothing.
        send(WM_LBUTTONDOWN, 0, 0);
        send(WM_LBUTTONUP, 0, middle(BUTTON));
        assert_eq!(wish(), Wish::Wait);
        send(WM_LBUTTONDOWN, 0, middle(BUTTON));
        send(WM_LBUTTONUP, 0, middle(BUTTON));
        assert_eq!(wish(), Wish::GoOn);
        wants(Wish::Wait);
        // A key that was down before the window came is not for it.
        send(WM_KEYDOWN, usize::from(VK_RETURN), 1 << 30);
        assert_eq!(wish(), Wish::Wait);
        send(WM_CLOSE, 0, 0);
        assert_eq!(wish(), Wish::End);
        // SAFETY: plain questions.
        let there = || unsafe { IsWindow(window) } != 0;
        assert!(there());
        begins();
        over();
        let began = Instant::now();
        while there() && began.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!there() && WINDOW.load(Acquire) == 0);
        // (Nobody is there to hear it.)
        at(0.5, None);
        over();
    }
}
