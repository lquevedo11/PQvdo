use super::*;

/// One picture as a PNG file, over a grey that stands for the game.
fn png(path: &Path, output: [u32; 2], pane: &crate::panels::Pane) {
    let [w, h] = output;
    let mut rows = Vec::new();
    for y in 0..h {
        rows.push(0u8);
        for x in 0..w {
            let (px, py) = (x.wrapping_sub(pane.at[0]), y.wrapping_sub(pane.at[1]));
            let texel = if px < pane.size[0] && py < pane.size[1] { pane.texels[(py * pane.size[0] + px) as usize] } else { 0 };
            let under = 96 * (255 - (texel >> 24)) / 255;
            rows.extend([16, 8, 0].map(|at| ((texel >> at & 255) + under).min(255) as u8));
        }
    }
    let crc = |bytes: &[u8]| {
        !bytes.iter().fold(!0u32, |c, &b| (0..8).fold(c ^ u32::from(b), |c, _| if c & 1 != 0 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 }))
    };
    let (a, b) = rows.iter().fold((1u32, 0u32), |(a, b), &v| ((a + u32::from(v)) % 65521, (b + (a + u32::from(v)) % 65521) % 65521));
    let mut packed = vec![0x78, 1];
    let last = rows.chunks(65535).count() - 1;
    for (i, part) in rows.chunks(65535).enumerate() {
        packed.push(u8::from(i == last));
        packed.extend((part.len() as u16).to_le_bytes());
        packed.extend((!(part.len() as u16)).to_le_bytes());
        packed.extend(part);
    }
    packed.extend((b << 16 | a).to_be_bytes());
    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    let head = [&w.to_be_bytes()[..], &h.to_be_bytes(), &[8, 2, 0, 0, 0]].concat();
    for (kind, data) in [(b"IHDR", head), (b"IDAT", packed), (b"IEND", Vec::new())] {
        let chunk = [&kind[..], &data].concat();
        file.extend((data.len() as u32).to_be_bytes());
        file.extend(&chunk);
        file.extend(crc(&chunk).to_be_bytes());
    }
    std::fs::write(path, file).unwrap();
}

/// The menu as it stands, painted for `output`, as `name`.png in `to`: the part of the output it is on and a little around it, over
/// squares of two greys that stand for the game (what lets it through is seen). `through`: all that lets it through in one loud colour.
fn shot(to: &Path, name: &str, output: [u32; 2], through: bool) {
    look::show(state().as_ref().unwrap());
    let pane = overlay::painted((output[0], output[1])).expect("the menu can be painted");
    let (x0, y0) = (pane.at[0].saturating_sub(24), pane.at[1].saturating_sub(24));
    let (x1, y1) = ((pane.at[0] + pane.size[0] + 24).min(output[0]), (pane.at[1] + pane.size[1] + 24).min(output[1]));
    let mut rgb = Vec::with_capacity(((x1 - x0) * (y1 - y0) * 3) as usize);
    for y in y0..y1 {
        for x in x0..x1 {
            let (px, py) = (x.wrapping_sub(pane.at[0]), y.wrapping_sub(pane.at[1]));
            let texel = if px < pane.size[0] && py < pane.size[1] { pane.texels[(py * pane.size[0] + px) as usize] } else { 0 };
            let texel = if through && px < pane.size[0] && py < pane.size[1] && texel >> 24 != 255 { 0xffff_00ff } else { texel };
            let game: [u32; 3] = if (x / 48 + y / 48) % 2 == 0 { [104, 124, 140] } else { [176, 156, 124] };
            let seen = 255 - (texel >> 24);
            rgb.extend([16, 8, 0].iter().zip(game).map(|(at, under)| ((texel >> at & 255) + under * seen / 255).min(255) as u8));
        }
    }
    std::fs::write(to.join(format!("{name}.png")), crate::render::pictures::png([x1 - x0, y1 - y0], &rgb)).unwrap();
}

/// Pictures of the menu in all it can look like, into `to` (`FRUKI_MOTOR_TEST_MENU_SHOTS`; part of the test below, where the menu is open).
/// `FRUKI_MOTOR_TEST_MENU_ONLY` names the parts wanted, with commas between them (none: all).
fn shots(to: &Path, panels: &mut crate::panels::Panels) {
    use crate::panels::Event;
    const HD: [u32; 2] = [1920, 1080];
    const UHD: [u32; 2] = [3840, 2160];
    std::fs::create_dir_all(to).unwrap();
    let press = |what| {
        input_with_state(what, 0, &[]);
        input_with_state(0, 0, &[]);
    };
    let key = |vk: u8| {
        input_with_state(0, 0, &[vk]);
        input_with_state(0, 0, &[]);
    };
    let kept = |key: &str, value: Option<&str>| {
        menu::set_value(state().as_mut().unwrap(), key, value);
    };
    let page = || look::page_now(state().as_ref().unwrap());
    let speak = |tag: &str| {
        let language = state().as_ref().unwrap().opts.iter().position(|o| o.def.key == "language").unwrap();
        let choice = SETTINGS[language].choices.iter().position(|c| c.text == tag);
        assert!(choice.is_some(), "{tag}");
        menu::change(state().as_mut().unwrap(), language, choice);
    };
    // Every tab of a view, from the first and back at it: `name`-tabNN at each of `outputs`.
    let tabs = |name: &str, outputs: &[[u32; 2]]| {
        let first = page();
        for n in 0..24 {
            for output in outputs {
                shot(to, &format!("{name}-tab{n:02}-{}", output[1]), *output, false);
            }
            press(NEXT_PAGE);
            if page() == first {
                break;
            }
        }
    };
    // (A part begins with the menu open, whatever the one before it left.)
    let only = |what: &str| {
        if !menu_open() {
            press(TOGGLE);
        }
        std::env::var("FRUKI_MOTOR_TEST_MENU_ONLY").map_or(true, |said| said.split(',').any(|part| part == what))
    };

    if only("tabs") {
        for tag in ["en", "es"] {
            speak(tag);
            tabs(tag, &[HD, UHD]);
        }
        speak("en");
    }
    if only("expert") {
        look::toggle_expert(state().as_mut().unwrap());
        for tag in ["es", "de", "ru"] {
            speak(tag);
            tabs(&format!("{tag}-expert"), &[HD]);
        }
        speak("en");
        tabs("expert", &[HD]);
        // A long list, scrolled, and a row whose value is being chosen.
        press(NEXT_PAGE);
        for _ in 0..14 {
            press(DOWN);
        }
        shot(to, "expert-scrolled-1080", HD, false);
        shot(to, "expert-scrolled-2160", UHD, false);
        press(CONFIRM);
        shot(to, "expert-choosing-1080", HD, false);
        press(BACK);
        // The bar under the list: the keys on it, and a menu of it open.
        for _ in 0..40 {
            press(UP);
            if state().as_ref().unwrap().menu.look.bar.is_some() {
                break;
            }
        }
        shot(to, "expert-bar-1080", HD, false);
        press(LEFT);
        press(LEFT);
        press(LEFT);
        press(CONFIRM);
        shot(to, "expert-bar-menu-1080", HD, false);
        press(BACK);
        press(UP);
        // (The keys are on the list again before the view changes under them.)
        state().as_mut().unwrap().menu.look.bar = None;
        look::toggle_expert(state().as_mut().unwrap());
    }
    if only("simple") {
        // The simple view: a row whose value is being chosen, the footer with the keys on it and its menu, and the question.
        press(NEXT_PAGE);
        for _ in 0..4 {
            press(DOWN);
        }
        shot(to, "en-row-1080", HD, false);
        press(CONFIRM);
        shot(to, "en-choosing-1080", HD, false);
        shot(to, "en-choosing-2160", UHD, false);
        if state().as_ref().unwrap().menu.look.choosing.is_some() {
            press(BACK);
        }
        // (Up from the list's head is the switch, and up from that the footer.)
        for _ in 0..40 {
            press(UP);
            if matches!(state().as_ref().unwrap().menu.look.shortcut, Some(overlay::dmenu::Hit::Bar(_))) {
                break;
            }
        }
        shot(to, "en-footer-save-1080", HD, false);
        press(LEFT);
        shot(to, "en-footer-1080", HD, false);
        press(RIGHT);
        press(RIGHT);
        press(CONFIRM);
        shot(to, "en-footer-menu-1080", HD, false);
        press(BACK);
        press(DOWN);
        press(RESET_ALL);
        shot(to, "en-question-1080", HD, false);
        press(BACK);
        press(PREV_PAGE);
        // The search, with words in it.
        let mut hears = |event| panels.turn(Some(event), std::time::Instant::now());
        hears(Event::Key { vk: 0xBF, down: true });
        hears(Event::Key { vk: 0xBF, down: false });
        hears(Event::Text("shadow".into()));
        shot(to, "en-search-1080", HD, false);
        hears(Event::Key { vk: 0x1B, down: true });
        hears(Event::Key { vk: 0x1B, down: false });
    }
    if only("tools") {
        // The tools, which are a page of their own: each of their tabs (the last is About, with the credits).
        for tag in ["en", "es"] {
            speak(tag);
            key(0x54);
            for n in 0..5 {
                shot(to, &format!("{tag}-tools-tab{n:02}-1080"), HD, false);
                if n == 4 {
                    shot(to, &format!("{tag}-about-2160"), UHD, false);
                }
                press(NEXT_PAGE);
            }
            key(0x54);
        }
        speak("en");
    }
    if only("layout") {
        press(NEXT_PAGE);
        // The column at either edge, and the box in the middle; on every output.
        for (layout, name) in [(Some("left"), "left"), (Some("right"), "right")] {
            kept("menu_layout", layout);
            for output in [HD, UHD, [2560, 1440]] {
                shot(to, &format!("dock-{name}-{}", output[1]), output, false);
            }
        }
        kept("menu_layout", Some("left"));
        speak("es");
        shot(to, "dock-left-es-1080", HD, false);
        press(NEXT_PAGE);
        shot(to, "dock-left-es-tab02-1080", HD, false);
        press(PREV_PAGE);
        speak("en");
        kept("menu_layout", None);
        for output in [[1280, 720], [2560, 1440], [3440, 1440]] {
            shot(to, &format!("size-{}x{}", output[0], output[1]), output, false);
        }
        // Moved from the middle: into the lower left corner of the picture.
        let (x, y) = overlay::menu_position();
        overlay::set_menu_position(0, 100);
        shot(to, "moved-1080", HD, false);
        let pane = overlay::painted((HD[0], HD[1])).unwrap();
        assert_eq!((pane.at[0], pane.at[1] + pane.size[1]), (0, HD[1]));
        overlay::set_menu_position(x, y);
        // The five sizes of the text.
        for size in ["xsmall", "small", "medium", "large", "xlarge"] {
            kept("text", Some(size));
            shot(to, &format!("text-{size}-1080"), HD, false);
        }
        kept("text", Some("xlarge"));
        shot(to, "text-xlarge-2160", UHD, false);
        kept("menu_layout", Some("left"));
        shot(to, "text-xlarge-dock-1080", HD, false);
        kept("menu_layout", None);
        kept("text", None);
        // How much of the game its ground lets through: nothing, the default, nearly all; and what lets it through, in one colour.
        let before = menu::see(state().as_ref().unwrap());
        for see in [0, 20, 80] {
            menu::set_see(state().as_mut().unwrap(), see);
            shot(to, &format!("see-{see:02}-1080"), HD, false);
            shot(to, &format!("see-{see:02}-1080-through"), HD, true);
        }
        menu::set_see(state().as_mut().unwrap(), 80);
        press(PREV_PAGE);
        shot(to, "see-80-quick-1080-through", HD, true);
        press(NEXT_PAGE);
        menu::set_see(state().as_mut().unwrap(), before);
        press(PREV_PAGE);
    }
    if only("languages") {
        for tag in ["de", "ru", "zh-CN", "pl", "pt-BR"] {
            speak(tag);
            shot(to, &format!("{tag}-tab00-1080"), HD, false);
            press(NEXT_PAGE);
            shot(to, &format!("{tag}-tab01-1080"), HD, false);
            press(NEXT_PAGE);
            shot(to, &format!("{tag}-tab02-1080"), HD, false);
            press(PREV_PAGE);
            press(PREV_PAGE);
        }
        speak("de");
        kept("menu_layout", Some("left"));
        shot(to, "de-dock-1080", HD, false);
        kept("menu_layout", None);
        key(0x54);
        shot(to, "de-tools-1080", HD, false);
        key(0x54);
        speak("en");
    }
    look::show(state().as_ref().unwrap());
}

#[test]
fn fast_simulation_respects_the_exact_startup_override() {
    let i = extra::start("fast_sim").expect("Fast Simulation in F1");
    let row = &extra::STARTS[i];
    assert!(base::ready::start(row.key) && !extra::live_row(row.key));
    assert_eq!(row.first, Some("FRUKI_MOTOR_FAST_SIM"));
    assert_eq!(row.values, &[("0", "menu.choice.off"), ("1", "menu.choice.on")]);
    for kept in [0, 1] {
        assert_eq!(extra::shown_of(row, None, kept), kept);
        for value in ["1", "0", "true", " 1", "1 "] {
            assert_eq!(extra::shown_of(row, Some(value), kept), usize::from(value == "1"));
        }
    }
}

#[test]
fn fast_simulation_round_trip() {
    const VAR: &str = "FRUKI_MOTOR_FAST_SIM";
    const CHILD: &str = "FAST_SIM_TEST_START";
    let i = extra::start("fast_sim").expect("Fast Simulation in F1");
    let state = |path| State { file: file::File::parse(""), path, opts: Vec::new(), menu: menu::Menu::default(), live: true };
    // Run the real startup reader in a fresh process, away from other tests' environment.
    if let Ok(expected) = std::env::var(CHILD) {
        let outside = std::env::var_os(VAR).is_some();
        base::begin::rows(Path::new("settings.ini"));
        assert_eq!(std::env::var(VAR).ok().as_deref().unwrap_or("0"), expected);
        assert_eq!(extra::fixed(i), outside);
        assert_eq!(set_by_rows().contains(&VAR), !outside && expected == "1");
        let mut s = state(PathBuf::from("settings.ini"));
        let started = usize::from(expected == "1");
        assert_eq!(extra::shown(&s, i), started);
        assert!(!extra::fast_sim_pending(&s, i));
        if !outside {
            extra::pick(&mut s, i, 1 - started);
            assert!(extra::fast_sim_pending(&s, i));
            assert_eq!(std::env::var(VAR).ok().as_deref().unwrap_or("0"), expected);
            extra::pick(&mut s, i, started);
            assert!(!extra::fast_sim_pending(&s, i));
        }
        return;
    }

    let dir = std::env::temp_dir().join(format!("fruki-fast-sim-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let mut s = state(dir.join("settings.ini"));
    let launch = |outside: Option<&str>, expected: &str| {
        let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
        cmd.current_dir(&dir).args(["--exact", "panels::f1::tests::fast_simulation_round_trip"]);
        cmd.env_remove(VAR).env(CHILD, expected);
        if let Some(value) = outside {
            cmd.env(VAR, value);
        }
        let output = cmd.output().unwrap();
        let result = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && result.contains("1 passed"), "{result}");
    };
    // A file predating the option. Keep the controls choice local to the fixture.
    std::fs::write(menu_path(&s.path), "controls = mnk\n").unwrap();
    assert_eq!(extra::current(&s, i), 0);
    launch(None, "0");
    launch(Some("1"), "1");
    for to in [1, 0, 1, 0] {
        extra::pick(&mut s, i, to);
        assert_eq!(extra::current(&s, i), to);
        assert_eq!(menu_value(&s.path, "fast_sim").as_deref(), (to == 1).then_some("1"));
        assert_eq!(menu_value(&s.path, "controls").as_deref(), Some("mnk"));
        launch(None, if to == 1 { "1" } else { "0" });
        if to == 1 {
            launch(Some("0"), "0");
        }
    }
    std::fs::remove_file(menu_path(&s.path)).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn the_pacing_row_shows_what_the_variable_makes_the_program_do() {
    let row = &extra::STARTS[extra::start("fg_backend").unwrap()];
    let shows = |variable, kept| row.values[extra::shown_of(row, variable, kept)].0;
    assert_eq!(["ngx", "fruki", "sl", "Streamline"].map(|v| shows(Some(v), 0)), ["fruki", "fruki", "streamline", "streamline"]);
    // Whatever else is said there leaves it to the program, also over what is kept.
    assert_eq!(["auto", "x"].map(|v| shows(Some(v), 2)), ["auto", "auto"]);
    assert_eq!([0, 1, 2].map(|kept| shows(None, kept)), ["auto", "fruki", "streamline"]);
}

#[test]
fn the_unlocker_s_row_is_automatic_until_somebody_says_otherwise() {
    let row = &extra::STARTS[extra::start("mfg_unlocker").unwrap()];
    let shows = |variable, kept| row.values[extra::shown_of(row, variable, kept)].0;
    assert_eq!([None, Some("auto"), Some("0"), Some("off"), Some("1"), Some(" true ")].map(|v| shows(v, 0)), ["auto", "auto", "0", "0", "1", "1"]);
}

/// A file of 3.1.1 has 0 where nobody chose anything.
#[test]
fn an_older_file_s_unlocker_is_automatic_and_today_s_off_stays_off() {
    let i = extra::start("mfg_unlocker").unwrap();
    let planned = |value: &str| {
        let text = format!("[fruki-settings]\nformat = fruki-settings\nversion = 1\n[menu]\nmfg_unlocker = {value}\n");
        share::plan(&share::parse(&text).unwrap()).starts
    };
    let at = |value: &str| vec![(i, extra::STARTS[i].values.iter().position(|v| v.0 == value).unwrap())];
    assert_eq!([planned("0"), planned("1"), planned("off")], [at("auto"), at("1"), at("0")]);
    for (value, _) in extra::STARTS[i].values {
        assert_eq!(planned(share::file_token("mfg_unlocker", value)), at(value));
    }
}

/// Nothing chosen is DLSS here, and nothing else.
#[test]
fn who_generates_frames_is_in_the_simple_view() {
    use super::look::simple;
    assert!(simple("frame_generator") && simple("frame_generation") && simple("frame_warp") && !simple("fsr4_int8"));
}

#[test]
fn the_help_names_only_what_makes_pictures_here() {
    for key in ["upscaler", "frame_generation", "frame_generator"] {
        let def = SETTINGS.iter().find(|def| def.key == key).unwrap();
        for text in [menu::setting_about(def), def.about] {
            assert!(text.contains("DLSS") && text.contains("MVFG") == (key != "upscaler") && !text.contains("DittoSR"), "{key}: {text}");
        }
    }
}

#[test]
fn reflections_promise_no_share_of_rays_and_ray_reconstruction_says_whom_it_costs_much() {
    let all = i18n::languages().count();
    let promises: Vec<_> = i18n::in_every("setting.reflection_quality.about.native").collect();
    assert_eq!((promises.len(), promises.iter().filter(|text| text.contains("Reconstruction")).count()), (all, 0));
    let of = |key: &str| SETTINGS.iter().find(|def| def.key == key).unwrap();
    assert!(!of("reflection_quality").about.contains("Reconstruction") && !menu::setting_about(of("reflection_quality")).contains("Reconstruction"));
    // (No milliseconds: none that we measured, and those in NVIDIA's guide were not read surely.)
    let priced = i18n::in_every("look.start.ray_reconstruction.about").filter(|text| ["20", "30", "40", "50", "4K"].iter().all(|word| text.contains(word)) && !text.contains("3070"));
    assert_eq!(priced.count(), all);
}

#[test]
fn the_frame_generator_by_itself_is_named() {
    i18n::initialize(Some("en"));
    let opt = |key| Opt { def: SETTINGS.iter().find(|def| def.key == key).unwrap(), wanted: None, running: None, title: None, env: None, ready: true };
    let text = opt("frame_generator").display_text(None).to_lowercase();
    assert!(text.contains("dlss") && !text.contains("fsr"), "{text}");
    // The one that is on trial says so.
    let mvfg = opt("frame_generator").def.choices.iter().position(|c| c.text == "mvfg");
    assert_eq!(opt("frame_generator").display_text(mvfg), "MVFG (experimental)");
    assert!(opt("upscaler").display_text(None).to_lowercase().contains("fsr"));
    assert_eq!(opt("frame_generation").def.target.layer_default(), Some("off"));
    // The limit nobody chose is ours, and not the game's own; the text says both in every language.
    let both = i18n::in_every("setting.frame_rate.about.native").filter(|text| text.contains("60") && text.contains("30"));
    assert_eq!(both.count(), i18n::languages().count());
    assert_eq!(opt("frame_rate").display_text(None), "default (60)");
}

/// (Part of the test below: the menu is open.)
fn words_of_an_input_method_reach_the_search(panels: &mut crate::panels::Panels) {
    use crate::panels::Event;
    let option = |key: &str| state().as_ref().unwrap().opts.iter().position(|o| o.def.key == key).unwrap();
    let language = option("language");
    let speak = |tag| {
        let choice = SETTINGS[language].choices.iter().position(|c| c.text == tag);
        menu::change(state().as_mut().unwrap(), language, choice);
        assert_eq!(i18n::language(), tag);
    };
    let mut hears = |event| panels.turn(Some(event), std::time::Instant::now());
    let words = |text: &str| Event::Text(text.into());
    let box_has = || look::searched(state().as_ref().unwrap());
    let found = || look::found(state().as_ref().unwrap());

    speak("zh-CN");
    let name = menu::setting_label(&SETTINGS[option("crowd_density")]).to_owned();
    assert!(!name.is_ascii(), "{name}");
    // Nobody asked for words: the window's input method stays away, and what comes all the same goes nowhere.
    hears(words(&name));
    assert_eq!((box_has(), takes_text()), (None, false));
    hears(Event::Key { vk: 0xBF, down: true });
    hears(Event::Key { vk: 0xBF, down: false });
    assert_eq!((box_has().as_deref(), takes_text()), (Some(""), true));
    // Word by word, as they are finished; a wide space is a space.
    let (first, rest) = name.split_at(name.chars().next().unwrap().len_utf8());
    hears(words(first));
    assert!(found().contains(&name), "{:?}", found());
    hears(words(rest));
    hears(words("\u{3000}"));
    assert_eq!(box_has(), Some(format!("{} ", name.to_lowercase())));
    assert!(found().contains(&name) && found().len() < 6, "{:?}", found());
    // What was typed before the method was done with it comes as plain letters, and finds the English names.
    for _ in 0..32 {
        hears(Event::Key { vk: 0x08, down: true });
        hears(Event::Key { vk: 0x08, down: false });
    }
    assert_eq!(box_has().as_deref(), Some(""));
    hears(words("Crowd"));
    assert!(box_has().as_deref() == Some("crowd") && found().contains(&name), "{:?}", found());
    hears(Event::Key { vk: 0x1B, down: true });
    hears(Event::Key { vk: 0x1B, down: false });
    assert!(box_has().is_none() && !takes_text() && menu_open());
    // Whoever finds the language by its name in his own keeps the row as he goes through the others, whatever else the word finds.
    for (tag, word) in [("ru", "язык"), ("de", "sprache"), ("zh-CN", "语言"), ("en", "e"), ("de", "русский")] {
        speak(tag);
        hears(Event::Key { vk: 0xBF, down: true });
        hears(Event::Key { vk: 0xBF, down: false });
        hears(words(word));
        look::pick_found(state().as_mut().unwrap(), "language");
        for other in ["pt-BR", "it", "zh-TW", "en", "ru"] {
            speak(other);
            let now = look::picked_found(state().as_ref().unwrap());
            assert_eq!(now.as_deref(), Some(menu::setting_label(&SETTINGS[language])), "{word} in {other}: {:?}", found());
        }
        hears(Event::Key { vk: 0x1B, down: true });
        hears(Event::Key { vk: 0x1B, down: false });
    }
    speak("en");
}

/// (Part of the test below: the menu is open.)
fn the_search_leads_to_the_benchmark(panels: &mut crate::panels::Panels) {
    use crate::panels::Event;
    let mut press = |vk| {
        for down in [true, false] {
            panels.turn(Some(Event::Key { vk, down }), std::time::Instant::now());
        }
    };
    let advisor = || look::tools_open(state().as_ref().unwrap());
    press(0xBF);
    for letter in *b"BENCHMARK" {
        press(letter);
    }
    let found = look::found(state().as_ref().unwrap());
    assert_eq!(found, [i18n::text("look.benchmark.label").to_owned()]);
    assert!(!advisor());
    // Its page is there, and the search box has none of its keys.
    press(0x0D);
    assert!(advisor() && look::searched(state().as_ref().unwrap()).is_none() && !takes_text());
    press(0x1B);
    assert!(!advisor() && menu_open());
}

/// (Part of the test below: the menu is open.) In the middle and at a side.
fn the_logs_zip_is_in_the_simple_footer(output: [u32; 2], pictures: Option<&Path>) {
    use overlay::dmenu::{BarSpot, Hit, hit_at};
    for place in ["middle", "left"] {
        menu::set_value(state().as_mut().unwrap(), "menu_layout", Some(place));
        menu::show(state().as_ref().unwrap());
        let pane = overlay::painted((output[0], output[1])).unwrap();
        if let Some(to) = pictures {
            png(&to.join(format!("footer-{place}.png")), output, &pane);
        }
        let all: Vec<Hit> = (0..pane.size[1]).step_by(6).flat_map(|y| (0..pane.size[0]).step_by(12).map(move |x| (x, y))).filter_map(|(x, y)| hit_at((pane.at[0] + x, pane.at[1] + y))).collect();
        for button in [Hit::Bar(BarSpot::Zip), Hit::More, Hit::Bar(BarSpot::Close), Hit::Bar(BarSpot::Save), Hit::Bar(BarSpot::SaveMore)] {
            assert!(all.contains(&button), "{place}: {button:?}");
        }
    }
    menu::set_value(state().as_mut().unwrap(), "menu_layout", None);
    menu::show(state().as_ref().unwrap());
    overlay::painted((output[0], output[1])).unwrap();
}

/// (Part of the test below: the menu is open.)
fn the_mouse_reaches_the_lines_of_a_list(output: [u32; 2]) {
    use overlay::dmenu::{Hit, hit_at};
    let note = || state().as_ref().unwrap().menu.note.clone();
    let picked = || tools::list_view(state().as_ref().unwrap()).map(|list| list.picked);
    // Where line `n` is: found in the picture, under a heading of its own.
    let line = |n: usize| {
        let pane = overlay::painted((output[0], output[1])).unwrap();
        let points = (0..pane.size[1]).step_by(6).flat_map(|y| (0..pane.size[0]).step_by(40).map(move |x| (x, y)));
        points.map(|(x, y)| (pane.at[0] + x, pane.at[1] + y)).filter_map(hit_at).find(|hit| matches!(hit, Hit::Row { row, .. } if *row == n + 1)).unwrap_or_else(|| panic!("line {n} is nowhere"))
    };
    let click = |n| {
        let hit = line(n);
        look::click(state().as_mut().unwrap(), hit);
    };
    let again = i18n::text("look.import_save.again");
    tools::open_import_of(&["one.zip", "two.zip"]);
    // The first click picks and asks; on another line it asks again.
    click(1);
    assert_eq!((picked(), note().as_deref()), (Some(1), Some(again)));
    click(0);
    assert_eq!((picked(), note().as_deref()), (Some(0), Some(again)));
    // Add-ons the game is not told of are said here, by the name of their row, until it is on.
    let row = extra::start("dlc_owned").unwrap();
    let says = || tools::list_view(state().as_ref().unwrap()).unwrap().about.contains(i18n::text("look.start.dlc_owned.label"));
    assert_eq!(extra::current(state().as_ref().unwrap(), row), 0);
    assert!(says());
    extra::set(state().as_mut().unwrap(), row, 1);
    assert!(!says());
    extra::set(state().as_mut().unwrap(), row, 0);
    // BACK, behind the saves.
    click(2);
    assert_eq!(picked(), None);
    // Without a save the line that says so does nothing.
    tools::open_import_of(&[]);
    click(0);
    assert_eq!(picked(), Some(1));
    click(1);
    assert_eq!(picked(), None);
    // Another tab leaves the list.
    tools::open_import_of(&["one.zip"]);
    look::click(state().as_mut().unwrap(), Hit::Tab(0));
    assert_eq!(picked(), None);
}

/// (Part of the test below: the menu is open.) "Reset all" with both files as they were beside them, and none while another program has one of them.
fn everything_is_reset_and_kept(file: &Path) {
    use std::os::windows::fs::OpenOptionsExt;
    let files = [file.to_owned(), menu_path(file)];
    let read = || files.clone().map(|path| std::fs::read_to_string(path).unwrap());
    let copies = || files.clone().map(|path| std::fs::read_to_string(path.with_extension("ini.before-reset")).ok());
    let reset = || {
        tools::reset_all(state().as_mut().unwrap());
        state().as_ref().unwrap().menu.note.clone().unwrap()
    };
    let says = |keys: &[&str]| keys.iter().map(|key| i18n::text(key)).collect::<Vec<_>>().join(" ");
    let mine = read();
    assert!(mine[0].contains("crowd_density = 0%"), "{}", mine[0]);
    for path in &files {
        let _other = std::fs::OpenOptions::new().read(true).share_mode(1).open(path).unwrap();
        assert_eq!((reset(), read(), copies()), (says(&["look.file_refused"]), mine.clone(), [None, None]));
    }
    assert_eq!(reset(), says(&["look.reset_all.kept"]));
    assert_eq!(copies(), mine.clone().map(Some));
    assert!(read()[0].contains("crowd_density = default"), "{}", read()[0]);
    assert_eq!((reset(), copies()), (says(&["look.reset_all.done"]), mine.map(Some)));
    // The menu's file is not written over with one row alone while it cannot be read.
    let before = read();
    state().as_mut().unwrap().menu.values = None;
    let other = std::fs::OpenOptions::new().read(true).share_mode(0).open(&files[1]).unwrap();
    menu::set_value(state().as_mut().unwrap(), "see", Some("20"));
    drop(other);
    assert!(read() == before && state().as_ref().unwrap().menu.values.is_none());
}

/// (The menu and its settings are there once in a program, so all of it is one test.)
#[test]
fn the_menu_opens_changes_what_it_shows_and_closes() {
    let folder = std::env::temp_dir().join(format!("hustler-menu-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    // (`FRUKI_MOTOR_TEST_LANGUAGE`: for pictures of it in another.)
    let language = std::env::var("FRUKI_MOTOR_TEST_LANGUAGE").unwrap_or("en".into());
    std::fs::write(folder.join("menu_style.ini"), format!("language = {language}\n")).unwrap();
    let file = folder.join("settings.ini");
    crate::settings::load(file.clone());
    load(file.clone());
    let output = [2560, 1440];
    let press = |what| {
        input_with_state(what, 0, &[]);
        input_with_state(0, 0, &[])
    };
    assert!(!input_with_state(0, 0, &[]) && overlay::painted((output[0], output[1])).is_none());
    assert!(press(TOGGLE) && menu_open());

    tools::list_clicks();

    let pictures = std::env::var_os("FRUKI_MOTOR_TEST_PICTURES").map(PathBuf::from);
    for page in 0..12 {
        let pane = overlay::painted((output[0], output[1])).expect("the menu can be painted");
        assert!(pane.texels.iter().any(|t| t >> 24 == 255) && pane.at[0] + pane.size[0] <= output[0] && pane.at[1] + pane.size[1] <= output[1]);
        if let Some(to) = &pictures {
            png(&to.join(format!("menu-{page:02}.png")), output, &pane);
            // (Where it is asked for, also with all that lets the game through in one loud colour: what is and what is not is seen at once.)
            if std::env::var_os("FRUKI_MOTOR_TEST_SEEN_THROUGH").is_some() {
                let texels = pane.texels.iter().map(|&t| if t >> 24 == 255 { t } else { 0xffff_00ff }).collect();
                png(&to.join(format!("menu-{page:02}-through.png")), output, &crate::panels::Pane { at: pane.at, size: pane.size, texels });
            }
        }
        press(NEXT_PAGE);
    }

    the_logs_zip_is_in_the_simple_footer(output, pictures.as_deref());

    // A key that goes down and up at once counts once, however long nobody looks.
    let mut panels = crate::panels::Panels::default();
    words_of_an_input_method_reach_the_search(&mut panels);
    the_search_leads_to_the_benchmark(&mut panels);
    the_mouse_reaches_the_lines_of_a_list(output);
    let mut key = |vk, down| panels.turn(Some(crate::panels::Event::Key { vk, down }), std::time::Instant::now());
    let page = || look::page_now(state().as_ref().unwrap());
    let before = page();
    key(0x22, true);
    key(0x22, false);
    assert_eq!(page(), before + 1);
    key(0x21, true);
    key(0x21, false);
    assert_eq!(page(), before);

    // What is chosen in it is in the settings, and in their file.
    let option = |key: &str| state().as_ref().unwrap().opts.iter().position(|o| o.def.key == key).unwrap();
    let kept = || std::fs::read_to_string(&file).unwrap();
    let crowd = option("crowd_density");
    menu::change(state().as_mut().unwrap(), crowd, Some(0));
    let word = SETTINGS[crowd].choices[0].text;
    assert!(kept().contains(&format!("crowd_density = {word}")), "{}", kept());
    let row = extra::start("vignette").unwrap();
    let before = extra::current(state().as_ref().unwrap(), row);
    extra::set(state().as_mut().unwrap(), row, 1 - before);
    assert_eq!(extra::current(state().as_ref().unwrap(), row), 1 - before);
    // Alt+Enter is the window's row: the row says what is on the screen, and the file has it for the next start.
    let row = extra::start("display_mode").unwrap();
    for (whole, shown, line) in [(false, 0, "display_mode = windowed"), (true, 1, "display_mode = borderless")] {
        crate::settings::window_covers(whole);
        assert_eq!(extra::current(state().as_ref().unwrap(), row), shown);
        // (A thread of its own writes it.)
        let there = || std::fs::read_to_string(&file).unwrap_or_default().contains(line);
        let waited = |_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            there()
        };
        assert!(there() || (0..500).any(waited), "{}", kept());
    }
    // The pause menu's "Quit game" opens it with closing the game chosen; opened again it is as ever.
    for quits in [true, false] {
        menu::close(state().as_mut().unwrap());
        if quits {
            asks_to_quit();
        }
        menu::open_now(state().as_mut().unwrap());
        assert_eq!(look::quit_is_chosen(state().as_ref().unwrap()), quits);
    }
    // F7 and the game's own prompt switch the view: the row says so when the menu is opened after that.
    let view = option("first_person");
    for (shown, line) in [(Some(1), "first_person = on"), (Some(0), "first_person = off")] {
        menu::close(state().as_mut().unwrap());
        crate::settings::change_first_person();
        menu::open_now(state().as_mut().unwrap());
        assert_eq!(state().as_ref().unwrap().opts[view].wanted, shown);
        let waited = |_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            kept().contains(line)
        };
        assert!(kept().contains(line) || (0..500).any(waited), "{}", kept());
    }
    // Raw reflections do nothing without Ray Reconstruction, so they take it with them; off, they leave it.
    let [rr, raw] = ["ray_reconstruction", "rr_raw"].map(|key| extra::start(key).unwrap());
    let both = || [rr, raw].map(|row| extra::current(state().as_ref().unwrap(), row));
    assert_eq!(both(), [0, 0]);
    extra::pick(state().as_mut().unwrap(), raw, 1);
    assert_eq!(both(), [1, 1]);
    assert!(kept().contains("ray_reconstruction = on") && kept().contains("rr_raw = on"), "{}", kept());
    extra::pick(state().as_mut().unwrap(), raw, 0);
    assert_eq!(both(), [1, 0]);
    extra::pick(state().as_mut().unwrap(), rr, 0);
    assert_eq!(both(), [0, 0]);
    for (page, row, why) in look::dim_rows(state().as_ref().unwrap()) {
        println!("dim: {page} / {row}: {why}");
    }
    // The words for a changed view: there by themselves, gone at once and at the next start if the player wants none, and there again.
    let words = || [true, false].map(crate::settings::words_for_the_view);
    let notice = extra::start("view_notice").unwrap();
    assert!(base::ready::not_ready(state().as_ref().unwrap(), look::Item::Start(notice)).is_none());
    let menus = || std::fs::read_to_string(folder.join("menu_style.ini")).unwrap();
    for (key, picks) in [("ultrawide", ["enabled", "disabled"]), ("ultrawide_scale", ["80", "120"])] {
        let i = extra::start(key).unwrap();
        assert!(base::ready::start(key));
        for (j, value) in picks.into_iter().enumerate() {
            extra::set(state().as_mut().unwrap(), i, j + 1);
            assert_eq!(menu_value(&file, key).as_deref(), Some(value));
        }
        extra::set(state().as_mut().unwrap(), i, 0);
        assert_eq!(menu_value(&file, key), None);
        assert_eq!(menu_value(&file, "language").as_deref(), Some("en"));
    }
    base::begin::rows(&file);
    assert_eq!(words(), [Some("First person"), Some("Third person")]);
    extra::set(state().as_mut().unwrap(), notice, 1);
    assert!(words() == [None; 2] && menus().contains("view_notice = 0"), "{}", menus());
    crate::settings::say_the_view(true);
    base::begin::rows(&file);
    assert_eq!(words(), [None; 2]);
    extra::set(state().as_mut().unwrap(), notice, 0);
    assert!(words()[0].is_some());
    base::begin::rows(&file);
    assert!(words()[0].is_some());
    // The window that says the picture waits for shaders stays away if the player wants that, now and at the next start.
    let told = extra::start("building_notice").unwrap();
    assert!(base::ready::not_ready(state().as_ref().unwrap(), look::Item::Start(told)).is_none() && crate::panels::building::tells());
    extra::set(state().as_mut().unwrap(), told, 1);
    assert!(!crate::panels::building::tells() && menus().contains("building_notice = 0"), "{}", menus());
    crate::panels::building::tell(true);
    base::begin::rows(&file);
    assert!(!crate::panels::building::tells());
    extra::set(state().as_mut().unwrap(), told, 0);
    base::begin::rows(&file);
    assert!(crate::panels::building::tells());
    // F7 changes the view unless the player wants it left alone, now and at the next start.
    let switch = extra::start("view_key").unwrap();
    assert!(base::ready::not_ready(state().as_ref().unwrap(), look::Item::Start(switch)).is_none() && crate::settings::f7_counts());
    extra::set(state().as_mut().unwrap(), switch, 1);
    assert!(!crate::settings::f7_counts() && menus().contains("view_key = 0"), "{}", menus());
    crate::settings::let_f7(true);
    base::begin::rows(&file);
    assert!(!crate::settings::f7_counts());
    extra::set(state().as_mut().unwrap(), switch, 0);
    base::begin::rows(&file);
    assert!(crate::settings::f7_counts());
    // F1 to F4 are left to mods if the player wants that, now and at the next start.
    let switch = extra::start("mod_keys").unwrap();
    let ours = || crate::panels::PANEL_KEYS.load(std::sync::atomic::Ordering::Relaxed);
    assert!(base::ready::not_ready(state().as_ref().unwrap(), look::Item::Start(switch)).is_none() && ours());
    extra::set(state().as_mut().unwrap(), switch, 1);
    assert!(!ours() && menus().contains("mod_keys = 0"), "{}", menus());
    crate::panels::let_panel_keys(true);
    base::begin::rows(&file);
    assert!(!ours());
    extra::set(state().as_mut().unwrap(), switch, 0);
    base::begin::rows(&file);
    assert!(ours());
    // The sound of a game that is not in front.
    let quiet = extra::start("quiet_behind").unwrap();
    assert!(base::ready::not_ready(state().as_ref().unwrap(), look::Item::Start(quiet)).is_none());
    extra::set(state().as_mut().unwrap(), quiet, 1);
    assert!(menus().contains("quiet_behind = 1"), "{}", menus());
    extra::set(state().as_mut().unwrap(), quiet, 0);
    // And F10 alone.
    let switch = extra::start("f10_key").unwrap();
    let opens = || crate::panels::F10_OPENS.load(std::sync::atomic::Ordering::Relaxed);
    assert!(base::ready::not_ready(state().as_ref().unwrap(), look::Item::Start(switch)).is_none() && opens());
    extra::set(state().as_mut().unwrap(), switch, 1);
    assert!(!opens() && menus().contains("f10_key = 0"), "{}", menus());
    crate::panels::let_f10(true);
    base::begin::rows(&file);
    assert!(!opens());
    extra::set(state().as_mut().unwrap(), switch, 0);
    base::begin::rows(&file);
    assert!(opens());
    // Fast Simulation: off, until the player wants it; what the engine's mends look at is there at the next start.
    let switch = extra::start("fast_sim").unwrap();
    assert!(base::ready::not_ready(state().as_ref().unwrap(), look::Item::Start(switch)).is_none());
    let given = || std::env::var("FRUKI_MOTOR_FAST_SIM").unwrap_or_default();
    assert_ne!(given(), "1");
    extra::set(state().as_mut().unwrap(), switch, 1);
    assert!(menus().contains("fast_sim = 1"), "{}", menus());
    base::begin::rows(&file);
    assert_eq!(given(), "1");
    // (A start from the menu begins without what the rows have set, and reads the file again.)
    extra::set(state().as_mut().unwrap(), switch, 0);
    assert!(!menus().contains("fast_sim = 1") && crate::panels::set_by_rows().contains(&"FRUKI_MOTOR_FAST_SIM"), "{}", menus());
    // The language of its texts is chosen in it, and kept.
    let language = option("language");
    let german = SETTINGS[language].choices.iter().position(|c| c.text == "de");
    menu::change(state().as_mut().unwrap(), language, german);
    assert_eq!(i18n::language(), "de");
    // (The pause menu's entries and what is said of achievements speak it too.)
    let entry = crate::achievements::text("achievements.pause_quit_entry");
    let label = crate::achievements::pause::quit_label();
    assert_eq!((entry.as_str(), label.as_str()), ("Spiel beenden", "Spiel beenden"));
    assert!(std::fs::read_to_string(folder.join("menu_style.ini")).unwrap().contains("language = de"));
    let english = SETTINGS[language].choices.iter().position(|c| c.text == "en");
    menu::change(state().as_mut().unwrap(), language, english);
    assert_ne!(crate::achievements::text("achievements.pause_quit_entry"), "Spiel beenden");
    assert_ne!(crate::achievements::pause::quit_label(), "Spiel beenden");
    // The trainer's rows are the trainer's.
    let trainer = crate::trainer::action_index("invincible_vehicle").unwrap();
    assert!(base::ready::not_ready(state().as_ref().unwrap(), look::Item::Trainer(trainer)).is_none());
    trainer::set(&file, trainer, true);
    assert!(crate::trainer::is_on(trainer));
    trainer::set(&file, trainer, false);
    everything_is_reset_and_kept(&file);

    assert!(!press(TOGGLE) && !menu_open() && overlay::painted((output[0], output[1])).is_none());
    // (That the menu is closed is known to the window too.)
    key(0x21, false);
    assert!(!crate::panels::open());
    // (Where they are asked for, pictures of all it can look like: opened once more for them.)
    if let Some(to) = std::env::var_os("FRUKI_MOTOR_TEST_MENU_SHOTS") {
        press(TOGGLE);
        shots(Path::new(&to), &mut panels);
        for _ in 0..4 {
            if menu_open() {
                press(TOGGLE);
            }
        }
        // (The window's mark of an open menu goes at the next step, as above: left on, it would fail the tests after this one.)
        panels.turn(Some(crate::panels::Event::Key { vk: 0x21, down: false }), std::time::Instant::now());
        assert!(!menu_open() && !crate::panels::open());
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_small_card_starts_as_the_smaller_console_unless_the_player_chose() {
    let of = |kept: Option<&str>, mib: u64| console_of(kept.map(str::to_owned), mib << 20);
    // (8 GB as Windows says it, a little less, and 6.)
    for small in [8192, 7957, 6144] {
        assert_eq!(of(None, small).as_deref(), Some("series-s"));
        assert_eq!(of(Some("series-x"), small).as_deref(), Some("series-x"));
    }
    assert_eq!(of(None, 10240), None);
    assert_eq!(of(None, 0), None);
    assert_eq!(of(Some("series-s"), 24576).as_deref(), Some("series-s"));
}

#[test]
fn the_memory_limit_has_a_step_just_below_every_card() {
    let crate::rows::Does::Now(steps) = crate::rows::ROWS.iter().find(|r| r.key == "card_budget").unwrap().does else { panic!("no steps") };
    let shown = extra::STARTS.iter().find(|s| s.key == "card_budget").unwrap();
    assert_eq!(shown.values.iter().map(|v| v.0).collect::<Vec<_>>(), steps, "the menu shows others");
    let steps: Vec<u32> = steps[1..].iter().map(|s| s.parse().unwrap()).collect();
    assert!(steps.is_sorted());
    for (card, below) in [(6, 1), (8, 1), (10, 1), (12, 1), (16, 2), (20, 2), (24, 2)] {
        assert!(steps.contains(&((card - below) * 1024)), "{card} GB");
    }
}

/// Nothing here reads `FRUKI_MOTOR_CONTROLS`: a launcher from before that still sets it must not lock the rows.
#[test]
fn a_launcher_from_before_leaves_the_input_mode_to_the_menu() {
    let i = extra::start("controls").unwrap();
    assert_eq!(extra::STARTS[i].first, None);
    assert!(!extra::fixed(i));
}

#[test]
fn the_shader_heaps_row_goes_through_its_sizes() {
    let through = |back: bool, from: Option<u32>| {
        let mut at = vec![extra::next_heap(from, back)];
        for _ in 0..4 {
            at.push(extra::next_heap(at.last().copied(), back));
        }
        at
    };
    assert_eq!(through(false, None), [768, 1024, 2048, 2048, 2048]);
    assert_eq!(through(true, Some(2048)), [1024, 768, 512, 512, 512]);
    // (A size of the player's own, from another program.)
    assert_eq!((extra::next_heap(Some(1536), false), extra::next_heap(Some(1536), true)), (2048, 1024));
    assert_eq!((extra::next_heap(Some(4096), false), extra::next_heap(Some(4096), true)), (2048, 2048));
}
