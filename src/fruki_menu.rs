//! Original FRUKI overlay model. Native keyboard/controller adapters map
//! physical inputs into these normalized actions. No system-wide input hook.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FrukiPanel {
    #[default]
    Closed,
    Quick,
    Advanced,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrukiHotkey {
    F9,
    F10,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrukiAction {
    Up,
    Down,
    PreviousTab,
    NextTab,
    Confirm,
    Back,
    AdjustLeft,
    AdjustRight,
    ToggleDetails,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrukiMenuIntent {
    Activate {
        tab: usize,
        row: usize,
    },
    Adjust {
        tab: usize,
        row: usize,
        increase: bool,
    },
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrukiMenuOutcome {
    pub consumed: bool,
    pub intent: Option<FrukiMenuIntent>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrukiMenu {
    panel: FrukiPanel,
    tab: usize,
    row: usize,
    drawer_open: bool,
}
impl FrukiMenu {
    pub fn panel(&self) -> FrukiPanel {
        self.panel
    }
    /// Auxiliary panel on the outside right of the main overlay.
    pub fn drawer_is_open(&self) -> bool {
        self.drawer_open
    }
    pub fn toggle_drawer(&mut self) {
        if self.panel == FrukiPanel::Advanced {
            self.drawer_open = !self.drawer_open;
        }
    }
    pub fn focus(&self) -> (usize, usize) {
        (self.tab, self.row)
    }
    pub fn key_down(&mut self, key: FrukiHotkey, repeat: bool) {
        if repeat {
            return;
        }
        let new = match key {
            FrukiHotkey::F9 => FrukiPanel::Quick,
            FrukiHotkey::F10 => FrukiPanel::Advanced,
        };
        if self.panel == new {
            self.close()
        } else {
            self.panel = new;
            self.drawer_open = false;
            self.tab = 0;
            self.row = 0;
        }
    }
    pub fn close(&mut self) {
        self.panel = FrukiPanel::Closed;
        self.drawer_open = false;
        self.tab = 0;
        self.row = 0;
    }
    /// `rows_by_tab` lists only controls the current backend truly exposes.
    /// Closed menu does not consume navigation; open menu consumes all of it.
    /// Confirm/adjust emit intent only, not a fictitious setting change.
    pub fn navigate(
        &mut self,
        action: FrukiAction,
        repeat: bool,
        rows_by_tab: &[usize],
    ) -> FrukiMenuOutcome {
        if self.panel == FrukiPanel::Closed {
            return FrukiMenuOutcome::default();
        }
        let mut out = FrukiMenuOutcome {
            consumed: true,
            intent: None,
        };
        if action == FrukiAction::ToggleDetails {
            if !repeat {
                self.toggle_drawer();
            }
            return out;
        }
        if action == FrukiAction::Back {
            if !repeat {
                if self.drawer_open {
                    self.drawer_open = false;
                } else {
                    self.close();
                }
            }
            return out;
        }
        if rows_by_tab.is_empty() {
            self.tab = 0;
            self.row = 0;
            return out;
        }
        self.tab = self.tab.min(rows_by_tab.len() - 1);
        self.row = self.row.min(rows_by_tab[self.tab].saturating_sub(1));
        match action {
            FrukiAction::PreviousTab => {
                self.tab = if self.tab == 0 {
                    rows_by_tab.len() - 1
                } else {
                    self.tab - 1
                };
                self.row = 0
            }
            FrukiAction::NextTab => {
                self.tab = (self.tab + 1) % rows_by_tab.len();
                self.row = 0
            }
            FrukiAction::Up => {
                let n = rows_by_tab[self.tab];
                if n > 0 {
                    self.row = if self.row == 0 { n - 1 } else { self.row - 1 }
                }
            }
            FrukiAction::Down => {
                let n = rows_by_tab[self.tab];
                if n > 0 {
                    self.row = (self.row + 1) % n
                }
            }
            FrukiAction::Confirm => {
                if !repeat && rows_by_tab[self.tab] > 0 {
                    out.intent = Some(FrukiMenuIntent::Activate {
                        tab: self.tab,
                        row: self.row,
                    })
                }
            }
            FrukiAction::AdjustLeft | FrukiAction::AdjustRight => {
                if rows_by_tab[self.tab] > 0 {
                    out.intent = Some(FrukiMenuIntent::Adjust {
                        tab: self.tab,
                        row: self.row,
                        increase: action == FrukiAction::AdjustRight,
                    })
                }
            }
            FrukiAction::Back | FrukiAction::ToggleDetails => unreachable!(),
        }
        out
    }
}

/// Physical semantic positions, not Xbox/PlayStation marketing names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum FrukiButton {
    South,
    East,
    West,
    North,
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
    Lb,
    Rb,
    Lt,
    Rt,
    LeftStick,
    RightStick,
    Menu,
    View,
    Touchpad,
}
impl FrukiButton {
    pub fn mask(self) -> u32 {
        1u32 << (self as u8)
    }
}
const BUTTON_MASK: u32 = (1 << 17) - 1;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrukiBinding(u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrukiBindError {
    InvalidMask,
    Conflicts,
}
impl FrukiBinding {
    pub fn new(buttons: u32) -> Result<Self, FrukiBindError> {
        if buttons & !BUTTON_MASK != 0 || !(1..=2).contains(&buttons.count_ones()) {
            Err(FrukiBindError::InvalidMask)
        } else {
            Ok(Self(buttons))
        }
    }
    pub fn mask(self) -> u32 {
        self.0
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Capture {
    WaitRelease(FrukiHotkey),
    Listen(FrukiHotkey, u32),
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrukiControllerEvent {
    pub consumed: bool,
    pub hotkey: Option<FrukiHotkey>,
    pub captured: Option<(FrukiHotkey, FrukiBinding)>,
    pub error: Option<FrukiBindError>,
}
#[derive(Debug, Default)]
pub struct FrukiControllerBindings {
    quick: Option<FrukiBinding>,
    advanced: Option<FrukiBinding>,
    last: u32,
    capture: Option<Capture>,
    suppress_until_release: bool,
}
impl FrukiControllerBindings {
    pub fn get(&self, key: FrukiHotkey) -> Option<FrukiBinding> {
        match key {
            FrukiHotkey::F9 => self.quick,
            FrukiHotkey::F10 => self.advanced,
        }
    }
    pub fn bind(
        &mut self,
        key: FrukiHotkey,
        binding: Option<FrukiBinding>,
    ) -> Result<(), FrukiBindError> {
        let other = match key {
            FrukiHotkey::F9 => self.advanced,
            FrukiHotkey::F10 => self.quick,
        };
        if let (Some(a), Some(b)) = (binding, other) {
            // A subset binding would fire on the first button of a chord.
            if a.mask() & b.mask() == a.mask() || a.mask() & b.mask() == b.mask() {
                return Err(FrukiBindError::Conflicts);
            }
        }
        match key {
            FrukiHotkey::F9 => self.quick = binding,
            FrukiHotkey::F10 => self.advanced = binding,
        }
        Ok(())
    }
    /// Wait until the button used to select remapping has been released. Capture
    /// one button or chord, finalize on release, and do not toggle on that release.
    pub fn begin_capture(&mut self, key: FrukiHotkey) {
        self.capture = Some(Capture::WaitRelease(key))
    }
    pub fn cancel_capture(&mut self) {
        self.capture = None;
        self.suppress_until_release = self.last != 0;
    }
    pub fn observe(&mut self, buttons: u32) -> FrukiControllerEvent {
        let mut out = FrukiControllerEvent::default();
        let old = self.last;
        self.last = buttons;
        if let Some(c) = self.capture {
            out.consumed = true;
            match c {
                Capture::WaitRelease(key) => {
                    if buttons == 0 {
                        self.capture = Some(Capture::Listen(key, 0))
                    }
                }
                Capture::Listen(key, seen) => {
                    if buttons != 0 {
                        let seen = seen | buttons;
                        if FrukiBinding::new(seen).is_err() {
                            out.error = Some(FrukiBindError::InvalidMask);
                            self.capture = Some(Capture::WaitRelease(key))
                        } else {
                            self.capture = Some(Capture::Listen(key, seen))
                        }
                    } else if seen != 0 {
                        match FrukiBinding::new(seen).and_then(|b| {
                            self.bind(key, Some(b))?;
                            Ok(b)
                        }) {
                            Ok(b) => out.captured = Some((key, b)),
                            Err(e) => out.error = Some(e),
                        };
                        self.capture = None
                    }
                }
            };
            return out;
        }
        if self.suppress_until_release {
            out.consumed = true;
            if buttons == 0 {
                self.suppress_until_release = false;
            }
            return out;
        }
        if buttons != old {
            for key in [FrukiHotkey::F9, FrukiHotkey::F10] {
                if self.get(key).is_some_and(|b| b.mask() == buttons) {
                    out.hotkey = Some(key);
                    out.consumed = true;
                    self.suppress_until_release = true;
                    break;
                }
            }
        }
        out
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn f9_f10_exclusive_no_repeat() {
        let mut m = FrukiMenu::default();
        m.key_down(FrukiHotkey::F9, false);
        assert_eq!(m.panel(), FrukiPanel::Quick);
        m.key_down(FrukiHotkey::F9, true);
        assert_eq!(m.panel(), FrukiPanel::Quick);
        m.key_down(FrukiHotkey::F10, false);
        assert_eq!(m.panel(), FrukiPanel::Advanced);
        m.key_down(FrukiHotkey::F10, false);
        assert_eq!(m.panel(), FrukiPanel::Closed);
    }
    #[test]
    fn controller_navigation_consumes_only_open_menu() {
        let mut m = FrukiMenu::default();
        assert!(!m.navigate(FrukiAction::Down, false, &[2, 3]).consumed);
        m.key_down(FrukiHotkey::F10, false);
        assert!(m.navigate(FrukiAction::Down, false, &[2, 3]).consumed);
        assert_eq!(m.focus(), (0, 1));
        assert_eq!(
            m.navigate(FrukiAction::Confirm, false, &[2, 3]).intent,
            Some(FrukiMenuIntent::Activate { tab: 0, row: 1 })
        );
        assert_eq!(m.navigate(FrukiAction::Confirm, true, &[2, 3]).intent, None);
        m.navigate(FrukiAction::NextTab, false, &[2, 3]);
        assert_eq!(m.focus(), (1, 0));
        m.navigate(FrukiAction::Back, false, &[2, 3]);
        assert_eq!(m.panel(), FrukiPanel::Closed);
    }
    #[test]
    fn capture_waits_release_and_handles_chord_once() {
        let mut b = FrukiControllerBindings::default();
        let a = FrukiButton::South.mask();
        let chord = FrukiButton::Lb.mask() | FrukiButton::Rb.mask();
        b.begin_capture(FrukiHotkey::F10);
        assert!(b.observe(a).consumed);
        assert!(b.observe(0).consumed);
        assert_eq!(b.observe(chord).hotkey, None);
        assert_eq!(
            b.observe(0).captured,
            Some((FrukiHotkey::F10, FrukiBinding::new(chord).unwrap()))
        );
        assert_eq!(b.observe(chord).hotkey, Some(FrukiHotkey::F10));
        assert_eq!(b.observe(chord).hotkey, None);
    }
    #[test]
    fn conflicting_and_invalid_bindings_rejected() {
        let mut b = FrukiControllerBindings::default();
        let x = FrukiBinding::new(FrukiButton::Menu.mask()).unwrap();
        b.bind(FrukiHotkey::F9, Some(x)).unwrap();
        assert_eq!(
            b.bind(FrukiHotkey::F10, Some(x)),
            Err(FrukiBindError::Conflicts)
        );
        assert_eq!(FrukiBinding::new(0), Err(FrukiBindError::InvalidMask));
        assert_eq!(
            FrukiBinding::new(u32::MAX),
            Err(FrukiBindError::InvalidMask)
        );
    }
    #[test]
    fn activation_consumes_hold_and_release_and_subset_is_rejected() {
        let mut b = FrukiControllerBindings::default();
        let a = FrukiButton::Menu.mask();
        let chord = a | FrukiButton::View.mask();
        b.bind(FrukiHotkey::F9, Some(FrukiBinding::new(a).unwrap()))
            .unwrap();
        assert_eq!(
            b.bind(FrukiHotkey::F10, Some(FrukiBinding::new(chord).unwrap())),
            Err(FrukiBindError::Conflicts)
        );
        assert!(b.observe(a).consumed);
        assert!(b.observe(a).consumed);
        assert!(b.observe(0).consumed);
        assert!(!b.observe(0).consumed);
    }
    #[test]
    fn drawer_tracks_focus_and_back_closes_only_drawer_first() {
        let mut m = FrukiMenu::default();
        m.toggle_drawer();
        assert!(!m.drawer_is_open());
        m.key_down(FrukiHotkey::F10, false);
        m.navigate(FrukiAction::ToggleDetails, false, &[3]);
        assert!(m.drawer_is_open());
        m.navigate(FrukiAction::Down, false, &[3]);
        assert_eq!(m.focus(), (0, 1));
        assert!(m.drawer_is_open());
        m.navigate(FrukiAction::Back, false, &[3]);
        assert!(!m.drawer_is_open());
        assert_eq!(m.panel(), FrukiPanel::Advanced);
        m.navigate(FrukiAction::Back, false, &[3]);
        assert_eq!(m.panel(), FrukiPanel::Closed);
    }
}
