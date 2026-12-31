//! What the panels say in the player's language where the program's own words are English in the code. A text of the languages' files
//! (`locales/`) is used where one says the same; the others are here, in Spanish. In any other language those stay English: they want keys in
//! the files.
use std::borrow::Cow;
use std::fmt::Display;

use super::words_pt::PORTUGUESE;
use fruki_core::i18n;

/// English as the code has it; the key of the same text in the languages' files, if there is one; Spanish, if that key does not have it.
type Word = (&'static str, &'static str, &'static str);

/// `text` in the language shown; what is not known here stays as it is.
pub(super) fn say(text: &str) -> Cow<'_, str> {
    let language = i18n::language();
    if language == "en" {
        return Cow::Borrowed(text);
    }
    let Some(&(_, key, spanish)) = WORDS.iter().flat_map(|part| part.iter()).find(|word| word.0 == text) else { return Cow::Borrowed(text) };
    match (language, key) {
        ("es", _) if !spanish.is_empty() => Cow::Borrowed(spanish),
        ("pt-BR", "") => Cow::Borrowed(PORTUGUESE.iter().find(|word| word.0 == text).map_or(text, |word| word.1)),
        (_, "") => Cow::Borrowed(text),
        _ => Cow::Owned(capital(i18n::text(key))),
    }
}

/// [`say`] with values in it, each `{}` one of them in turn.
pub(super) fn with(text: &str, values: &[&dyn Display]) -> String {
    let said = say(text);
    let mut parts = said.split("{}");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for (i, part) in parts.enumerate() {
        out += &values.get(i).map(ToString::to_string).unwrap_or_default();
        out += part;
    }
    out
}

/// What the renderer says of frame generation (`render/generate.rs`, `streamline.rs`), a value where `{}` is, and the same text's key in the
/// languages' files. The first that fits counts.
const STATES: &[(&str, &str)] = &[
    ("{}. Streamline is not used in this start: {}", "look.fg_state.aside"),
    ("{}. DLSS was chosen and makes none here: {}", "look.fg_state.instead"),
    ("No frame generation: {} refuses pictures of this size (the log says how)", "look.fg_state.refuses"),
    ("No frame generation: {}", "look.fg_state.none"),
    ("Frame generation: {}x asked for, {}x shown by Streamline", "look.fg_state.fewer"),
    ("Frame generation: {}x by {}. For more, turn on the MFG unlocker and restart", "look.fg_state.unlock"),
    ("Frame generation: {}x by {}, the most it makes here", "look.fg_state.most"),
    ("Frame generation: {}x by {}. More than 2x counts from the next start on", "look.fg_state.more_next_start"),
    ("Frame generation: {}x by {}. More than 2x failed here, and the log says how", "look.fg_state.more_failed"),
    ("Frame generation: {}x by {}. For more, turn VSync (Sync interval) off, or the MFG unlocker on, and restart", "look.fg_state.more_vsync"),
    ("Frame generation: {}x by {}. More than 2x needs Frame generation pacing on auto or Fruki, from the next start on", "look.fg_state.more_pacing"),
    ("Frame generation: {}x by {}", "look.fg_state.makes"),
    ("Frame generation: {}x, by Streamline", "look.fg_state.streamline"),
    ("{}'s counts from the next start on", "look.fg_state.next_start"),
    ("it needs DLSS or FSR as the upscaler: the game's own does not say what is needed of a frame", "look.fg_state.needs_upscaler"),
    ("it needs an RTX 40 or 50, and nothing is missing here. FSR's frame generation runs on this card", "look.fg_state.needs_card"),
    (
        "Hardware-accelerated GPU scheduling is off in Windows, and Streamline needs it. Turn it on in Windows' Settings > System > Display > Graphics and restart the PC",
        "look.fg_state.gpu_scheduling",
    ),
    (
        "AMD's file {} is missing in {}. Close the game and download AMD's files in Fruki's launcher: Graphics > DLSS and FSR files > AMD FSR",
        "look.fg_state.needs_amd_part",
    ),
    ("Intel's files are missing. Choose Save and restart now in this menu, and FRUKI fetches them", "look.fg_state.needs_intel"),
    ("AMD's library has no frame generation for this card", "look.fg_state.no_amd"),
    ("AMD's files are missing. Close the game and download them in Fruki's launcher: Graphics > DLSS and FSR files > AMD FSR", "look.fg_state.needs_amd"),
];

/// [`say`] of what the renderer says of frame generation: its reasons are said in the language, too.
pub(super) fn state(text: &str) -> String {
    for (name, why) in [("DLSS: ", "; FSR: "), ("FSR: ", ""), ("XeSS: ", ""), ("MVFG: ", ""), ("Streamline: ", "")] {
        let Some(rest) = text.strip_prefix(name) else { continue };
        return match rest.split_once(why).filter(|_| !why.is_empty()) {
            Some((dlss, fsr)) => format!("{name}{}{why}{}", state(dlss), state(fsr)),
            None => format!("{name}{}", state(rest)),
        };
    }
    let Some((values, key)) = STATES.iter().find_map(|&(english, key)| Some((values(text, english)?, key))) else { return say(text).into_owned() };
    let values: Vec<String> = values.into_iter().map(state).collect();
    i18n::format(key, &values.iter().map(|value| value as &dyn Display).collect::<Vec<_>>())
}

/// What `text` has where `english` has `{}`; none: it is another text.
fn values<'a>(text: &'a str, english: &str) -> Option<Vec<&'a str>> {
    let (first, others) = english.split_once("{}").map_or((english, None), |(first, others)| (first, Some(others)));
    let mut rest = text.strip_prefix(first)?;
    let Some(others) = others else { return rest.is_empty().then(Vec::new) };
    let mut parts: Vec<&str> = others.split("{}").collect();
    let last = parts.pop()?;
    let mut found = Vec::new();
    for part in parts {
        let (value, after) = rest.split_once(part)?;
        found.push(value);
        rest = after;
    }
    found.push(rest.strip_suffix(last)?);
    Some(found)
}

/// It with a capital at its beginning, and no other letter changed.
pub(super) fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

const WORDS: [&[Word]; 5] = [FIGURES, LIMITS, MENU, TOOLS, NEURAL];

/// The figures (F3).
const FIGURES: &[Word] = &[
    ("Frame", "perf.frame", ""),
    ("With frame gen", "perf.frame_gen", "Con fotogramas generados"),
    ("Frame gen", "perf.frame_gen", ""),
    ("1% low", "perf.1pct_low", ""),
    ("0.1% low", "perf.01pct_low", ""),
    ("Longest", "perf.longest", "El más largo"),
    ("Console", "perf.console", ""),
    ("Build", "perf.build", ""),
    ("Scene", "perf.scene", ""),
    ("Output", "perf.output", ""),
    ("Window", "perf.window", ""),
    ("Upscaler", "perf.upscaler", ""),
    ("Title's own", "perf.upscaler.own", ""),
    (", no RR", "", ", sin RR"),
    ("waits", "", "en espera"),
    ("(restart)", "", "(reiniciar)"),
    ("(filtered)", "", "(filtrado)"),
    ("On", "perf.on", ""),
    ("Off", "perf.off", ""),
    ("On + boost", "perf.reflex.boost", ""),
    ("Rests (XeSS)", "", "En pausa (XeSS)"),
    ("Ray tracing", "perf.ray_tracing", ""),
    ("Hardware (DXR)", "perf.ray_tracing.hardware", ""),
    ("Waits for GPU", "perf.gpu_wait", ""),
    ("Reflex waits", "", "Espera de Reflex"),
    ("Draws", "perf.draws", ""),
    ("Dropped", "perf.dropped", ""),
    ("PCIe lanes", "", "Líneas PCIe"),
    ("GPU temp", "perf.gpu_temp", ""),
    ("Game RAM", "perf.game_ram", ""),
    ("Commit", "perf.commit", "Memoria reservada"),
    ("RAM cache", "", "Caché en RAM"),
    ("Cache saved", "", "Ahorrado por la caché"),
    ("restores", "", "recuperadas"),
    ("errors", "", "errores"),
    ("Cache kept", "", "Guardado en la caché"),
    ("captured", "", "guardadas"),
    ("expired", "", "caducadas"),
    ("late", "", "tarde"),
    ("Shared", "perf.shared", ""),
    ("Moved out", "", "Fuera de la VRAM"),
    ("CPU game", "perf.game_cpu", ""),
    ("CPU PC", "perf.system_cpu", ""),
    ("Free RAM", "perf.free_ram", ""),
    ("RAM + page file left", "perf.commit_left", "RAM + paginación libre"),
    ("Ready", "perf.ready", ""),
    ("queued", "", "en cola"),
    ("Pipelines", "perf.pipelines", ""),
    ("This panel", "perf.panel_cost", ""),
    ("µs a frame", "", "µs por fotograma"),
    ("Held up", "", "Retenido"),
    ("Held up, all threads", "", "Retenido, todos los hilos"),
    ("Waits for programs", "", "Espera a programas"),
    ("Waits for textures", "", "Espera a texturas"),
    ("Textures made", "", "Texturas creadas"),
    ("Memory mappings", "perf.phase.tiles_send", ""),
    ("Heaps made", "", "Montones creados"),
    ("Buffers followed", "", "Búferes seguidos"),
    ("Pages", "", "Páginas"),
    ("Lists sent", "", "Listas enviadas"),
    ("Present", "perf.phase.present", ""),
    ("Windows' memory", "", "Memoria de Windows"),
    ("Log lines", "", "Líneas de registro"),
    ("Textures' books", "", "Registro de texturas"),
    ("Files' textures", "", "Texturas de archivos"),
    ("Kept for later", "", "Guardado para luego"),
    ("Drawn textures", "", "Texturas dibujadas"),
    ("Buffers", "", "Búferes"),
    ("Heaps' free space", "perf.heaps_free", ""),
    ("Named by no pool", "perf.unnamed_vram", "Sin clasificar"),
    ("threads", "", "hilos"),
    ("sticks", "", "módulos"),
    ("waiting", "", "en espera"),
    ("Card memory", "", "Memoria de la tarjeta"),
    ("Full: lower textures", "", "Llena: baja las texturas"),
];

/// What limits the frames (F2).
const LIMITS: &[Word] = &[
    ("What limits the frames", "", "Qué limita los FPS"),
    ("Not known yet", "", "Aún no se sabe"),
    ("Windows has only {} GB of memory left to give", "", "A Windows solo le quedan {} GB de memoria por dar"),
    ("Close other programs, or make room for the page file", "", "Cierra otros programas o deja sitio para el archivo de paginación"),
    ("Pipelines are being made ({})", "", "Se están creando pipelines ({})"),
    ("It passes by itself", "", "Se resuelve solo"),
    ("The screen's rate: {} real frames a second", "", "La frecuencia de la pantalla: {} fotogramas reales por segundo"),
    (
        "A lower frame generation, or \"Stay under the screen's rate\" off",
        "",
        "Menos generación de fotogramas, o desactiva el límite por la frecuencia de la pantalla",
    ),
    ("The limit of {} frames a second", "", "El límite de {} fotogramas por segundo"),
    ("Set a higher limit", "", "Pon un límite más alto"),
    ("The graphics card, busy {}%", "", "La tarjeta gráfica, ocupada al {}%"),
    ("A lower render size or upscaler mode, or less ray tracing", "", "Menos resolución de render, un modo de escalado más bajo o menos trazado de rayos"),
    (
        "The graphics card, busy {}%: Reflex holds each frame back {} ms for it",
        "",
        "La tarjeta gráfica, ocupada al {}%: Reflex retiene cada fotograma {} ms por ella",
    ),
    ("The graphics card and the processor: the card is busy {}%", "", "La tarjeta gráfica y el procesador: la tarjeta está ocupada al {}%"),
    ("A lower render size helps a little, frame generation more", "", "Bajar la resolución de render ayuda un poco; la generación de fotogramas, más"),
    ("The processor: the card is busy only {}%", "", "El procesador: la tarjeta solo está ocupada al {}%"),
    (
        "Frame generation, or fewer programs beside the game; a lower render size will not help",
        "",
        "Generación de fotogramas o menos programas abiertos junto al juego; bajar la resolución de render no ayudará",
    ),
    ("The card's memory is nearly full ({} of {} GB)", "", "La memoria de la tarjeta está casi llena ({} de {} GB)"),
    (
        "Lower textures, a higher memory limit, or close what else uses the card",
        "",
        "Baja las texturas, sube el límite de memoria o cierra lo que más use la tarjeta",
    ),
    ("The memory runs at {} MT/s and is made for {}", "", "La memoria va a {} MT/s y está hecha para {}"),
    ("Turn on XMP or EXPO in the BIOS", "", "Activa XMP o EXPO en la BIOS"),
];

/// The menu (F1).
const MENU: &[Word] = &[
    // (The settings' own words for their choices.)
    ("centered", "", "centrado"),
    ("screen edges", "", "bordes de la pantalla"),
    ("borderless", "", "sin bordes"),
    ("windowed", "", "en ventana"),
    ("custom", "", "personalizado"),
    ("varied", "", "variado"),
    ("rain", "", "lluvia"),
    ("no cap", "", "sin límite"),
    ("Upscaling quality", "", "Calidad del escalado"),
    ("Automatic", "", "Automático"),
    ("Off (Default)", "", "No (por defecto)"),
    ("On (Default)", "", "Sí (por defecto)"),
    ("Game Default", "", "El del juego"),
    ("Select DLSS and use the DLSS 5 tab for optional neural rendering.", "", "Elige DLSS y usa la pestaña DLSS 5 para el renderizado neuronal opcional."),
    ("Changed", "", "Cambiado"),
    ("High cost", "", "Coste alto"),
    ("Medium cost", "", "Coste medio"),
    ("Low cost", "", "Coste bajo"),
    ("Auto Optimize", "look.simple.optimize", ""),
    (
        "Choose a graphics goal or test which quality setting can hold 30 FPS.",
        "",
        "Elige un objetivo gráfico o prueba qué calidad puede mantener 30 FPS.",
    ),
    ("Zip logs", "", "Registros"),
    ("More actions", "", "Más acciones"),
    ("Open the settings advisor, profiles, history and other tools.", "", "Abre el asesor de ajustes, los perfiles, el historial y otras herramientas."),
    ("Close", "look.close.label", ""),
    ("Return to the game.", "", "Vuelve al juego."),
    ("Expert", "", "Experto"),
    ("Expert mode", "look.simple.expert", ""),
    ("Show every setting, or only the main ones. Search always finds every setting.", "", "Muestra todos los ajustes o solo los principales. La búsqueda siempre los encuentra todos."),
    ("Save options", "", "Opciones de guardado"),
    ("Save and restart the game, or save and close it.", "", "Guarda y reinicia el juego, o guarda y ciérralo."),
    ("Profile", "look.bar.profile", ""),
    (
        "Switch to another player profile, or add one. Each profile has its own saves and settings.",
        "",
        "Cambia a otro perfil de jugador o añade uno. Cada perfil tiene sus propias partidas y ajustes.",
    ),
    ("Save changes", "", "Guardar cambios"),
    ("Save current settings. Some changes require a restart.", "", "Guarda los ajustes actuales. Algunos cambios necesitan reiniciar."),
    ("Tools", "look.tab.tools", ""),
    ("Select", "look.foot.select", ""),
    ("Back", "look.foot.back", ""),
    ("Space", "", "Espacio"),
    ("Enter", "", "Intro"),
    ("Triangle", "", "Triángulo"),
    ("Square", "", "Cuadrado"),
    ("Cross", "", "Cruz"),
    ("Circle", "", "Círculo"),
    ("View", "", "Vista"),
    ("High VRAM", "", "VRAM alta"),
    ("Frame ms", "", "Tiempo ms"),
    ("Hold V for fullscreen", "", "Mantén V: pantalla completa"),
    ("Hold L3 for fullscreen", "", "Mantén L3: pantalla completa"),
    ("Live scene", "", "Escena en vivo"),
    (
        "Menu in the middle. Ctrl + arrows (pad: View + d-pad) move it.",
        "",
        "Menú en el centro. Ctrl + flechas (mando: Vista + cruceta) lo mueven.",
    ),
    (
        "Menu moved ({}% across, {}% down). Ctrl + Home puts it back in the middle.",
        "",
        "Menú movido ({}% a lo ancho, {}% hacia abajo). Ctrl + Inicio lo devuelve al centro.",
    ),
    ("Rebind cancelled.", "", "Reasignación cancelada."),
    ("Cleared {} (saved to {}).", "", "{} borrado (guardado en {})."),
    ("Cleared {} (save failed: {}).", "", "{} borrado (no se pudo guardar: {})."),
    ("Bound {} -> {} (saved to {}).", "", "{} -> {} (guardado en {})."),
    ("Bound {} live, but could not save controls.ini ({}).", "", "{} vale ya, pero no se pudo guardar controls.ini ({})."),
    (" Also on: {}.", "", " También en: {}."),
];

/// The menu's tools page.
const TOOLS: &[Word] = &[
    ("Best quality at stable 30 FPS", "", "Mejor calidad a 30 FPS estables"),
    ("Maximum FPS", "", "FPS máximos"),
    ("Balanced", "", "Equilibrado"),
    ("Maximum quality", "", "Calidad máxima"),
    ("Native quality", "", "Calidad nativa"),
    ("Low latency", "", "Baja latencia"),
    ("Best quality at stable 60 FPS", "", "Mejor calidad a 60 FPS estables"),
    ("Change undone", "", "Cambio deshecho"),
    ("Change restored", "", "Cambio restaurado"),
    ("No further changes in this session", "", "No hay más cambios en esta sesión"),
    ("Quick tools", "", "Herramientas rápidas"),
    ("Settings advisor", "", "Asesor de ajustes"),
    ("Profiles", "", "Perfiles"),
    ("Changed settings", "", "Ajustes cambiados"),
    ("About", "", "Acerca de"),
    ("GPU unknown", "", "GPU desconocida"),
    ("Choose a goal", "", "Elegir un objetivo"),
    ("Undo", "", "Deshacer"),
    ("Redo", "", "Rehacer"),
    ("Pin or unpin selected setting", "", "Fijar o soltar el ajuste elegido"),
    ("Revert selected setting", "", "Revertir el ajuste elegido"),
    ("Opening value", "", "Valor al abrir"),
    ("Reset selected section", "", "Restablecer la sección elegida"),
    ("Defaults", "", "Por defecto"),
    ("Review", "", "Revisar"),
    ("Settings profiles", "", "Perfiles de ajustes"),
    ("Manage", "", "Gestionar"),
    ("Menu scale", "", "Escala del menú"),
    ("Original toolbar", "", "Barra original"),
    ("Return to settings", "", "Volver a los ajustes"),
    ("Run benchmark", "", "Ejecutar prueba"),
    ("Apply now", "", "Aplicar ahora"),
    ("Active slot", "", "Espacio activo"),
    ("Save current settings", "", "Guardar los ajustes actuales"),
    ("Save", "", "Guardar"),
    ("Load this slot", "", "Cargar este espacio"),
    ("Load", "", "Cargar"),
    ("Rename this slot", "", "Renombrar este espacio"),
    ("Type name", "", "Escribir nombre"),
    ("Duplicate to next slot", "", "Duplicar en el espacio siguiente"),
    ("Restore session backup", "", "Restaurar la copia de la sesión"),
    ("Restore pre-test settings", "", "Restaurar los ajustes previos a la prueba"),
    ("Restore", "", "Restaurar"),
    ("Import settings", "", "Importar ajustes"),
    ("Choose file", "", "Elegir archivo"),
    ("Export settings", "", "Exportar ajustes"),
    ("Save file", "", "Guardar archivo"),
    ("Restore earlier session", "", "Restaurar la sesión anterior"),
    ("Revert", "", "Revertir"),
    ("No changes since first opening F1", "", "Sin cambios desde que se abrió F1"),
    ("Profile name", "", "Nombre del perfil"),
    ("Select a graphics setting first", "", "Elige antes un ajuste gráfico"),
    ("Quick Settings favorites updated", "", "Favoritos de ajustes rápidos actualizados"),
    ("Select again to confirm, or Back to cancel", "", "Pulsa otra vez para confirmar, o Volver para cancelar"),
    ("No saved settings here yet", "", "Aún no hay ajustes guardados aquí"),
    ("Settings saved", "", "Ajustes guardados"),
    ("Restored opening value", "", "Valor al abrir restaurado"),
    ("Section reset. Ctrl + Z to undo.", "", "Sección restablecida. Ctrl + Z para deshacer."),
    ("{} applied • Check restart indicators • Ctrl + Z to undo", "", "{} aplicado • Mira qué necesita reiniciar • Ctrl + Z para deshacer"),
    (
        "Caps at 30 real FPS and disables frame generation; the best tier that holds 30 wins.",
        "",
        "Limita a 30 FPS reales y desactiva la generación de fotogramas; gana el mejor nivel que mantiene 30.",
    ),
    (
        "Lower internal resolution and texture detail for throughput. Removes the FPS limit.",
        "",
        "Baja la resolución interna y el detalle de texturas para rendir más. Quita el límite de FPS.",
    ),
    (
        "Suggested from graphics memory and output size. Restores default texture detail.",
        "",
        "Sugerido según la memoria gráfica y el tamaño de salida. Devuelve el detalle de texturas por defecto.",
    ),
    (
        "Native render scale and default texture detail. Disables generated frames.",
        "",
        "Escala de render nativa y detalle de texturas por defecto. Desactiva los fotogramas generados.",
    ),
    (
        "Keep your output resolution. Disable upscaling, neural rendering and generated frames.",
        "",
        "Mantiene tu resolución de salida. Desactiva el escalado, el renderizado neuronal y los fotogramas generados.",
    ),
    (
        "Remove the cap and disable generated frames. Reflex requires compatible hardware.",
        "",
        "Quita el límite y desactiva los fotogramas generados. Reflex necesita hardware compatible.",
    ),
    (
        "Caps at 60 real FPS and disables frame generation; the best tier that holds 60 (never a frame under 30) wins.",
        "",
        "Limita a 60 FPS reales y desactiva la generación de fotogramas; gana el mejor nivel que mantiene 60 (sin un fotograma por debajo de 30).",
    ),
    (
        "Apply now: sets this goal's settings without testing. Ctrl + Z undoes.",
        "",
        "Aplicar ahora: pone los ajustes de este objetivo sin probarlos. Ctrl + Z lo deshace.",
    ),
    (
        "Six settings slots, separate from player saves. Loading imports shareable graphics and controls. Duplicate writes to the next slot. Existing slots require confirmation.",
        "",
        "Seis espacios de ajustes, aparte de las partidas. Al cargar se importan los gráficos y controles compartibles. Duplicar escribe en el espacio siguiente. Los espacios ocupados piden confirmación.",
    ),
    (
        "Opening values are shown. Select one to restore it without changing other settings.",
        "",
        "Se muestran los valores que había al abrir. Elige uno para restaurarlo sin cambiar los demás ajustes.",
    ),
    ("Type letters, spaces or numbers. Enter saves. Esc cancels.", "", "Escribe letras, espacios o números. Intro guarda. Esc cancela."),
    ("Use F1 to return to the game. F3 displays performance statistics.", "", "F1 vuelve al juego. F3 muestra las estadísticas de rendimiento."),
    (
        "Hold L3 (left stick click) for fullscreen preview. Hold R3 (right stick click) to compare live graphics with the last edit. Undo and Redo are rows in this list. View goes back from these tools.",
        "",
        "Mantén L3 (pulsar el stick izquierdo) para ver la escena a pantalla completa. Mantén R3 (pulsar el stick derecho) para comparar los gráficos con el último cambio. Deshacer y Rehacer son filas de esta lista. Vista sale de estas herramientas.",
    ),
    (
        "Hold V for fullscreen preview. Hold B to compare live graphics with the last edit. Ctrl + Z / Y undoes or redoes graphics changes. T opens these tools.",
        "",
        "Mantén V para ver la escena a pantalla completa. Mantén B para comparar los gráficos con el último cambio. Ctrl + Z / Y deshace o rehace los cambios gráficos. T abre estas herramientas.",
    ),
];

/// The neural pass (DLSS 5).
const NEURAL: &[Word] = &[
    ("Frame generation is off", "", "La generación de fotogramas está desactivada"),
    ("DLSS 5 is off", "", "DLSS 5 está desactivado"),
    ("Neural rendering", "", "Renderizado neuronal"),
    // (What the renderer says of itself, where it says the same words each time.)
    ("DLSS 5: no frame yet", "", "DLSS 5: aún sin fotogramas"),
    ("Frame generation rests while a cutscene plays", "", "La generación de fotogramas descansa durante las escenas"),
    ("Frame generation (Streamline) rests while another window is in front", "", "La generación de fotogramas (Streamline) descansa mientras hay otra ventana delante"),
    ("Frame generation (Streamline) begins when the world has settled", "", "La generación de fotogramas (Streamline) empieza cuando el mundo se asienta"),
    ("Frame generation (Streamline) waits for a frame of the world", "", "La generación de fotogramas (Streamline) espera un fotograma del mundo"),
    (
        "Auto takes Streamline on an RTX 40 or 50 if its files are complete and signed and frame generation and the upscaler are on at the start; else FRUKI's own.",
        "",
        "Auto usa Streamline en una RTX 40 o 50 si sus archivos están completos y firmados y la generación de fotogramas y el escalador están activados al iniciar; si no, la propia de FRUKI.",
    ),
    (
        "On: the mod for the RTX 20 and 30 is loaded. DLSS's upscaler may refuse to start beside it.",
        "",
        "Activado: el mod para las RTX 20 y 30 está cargado. El escalador de DLSS puede negarse a arrancar junto a él.",
    ),
    ("Not needed on this card: it makes several pictures to a frame by itself.", "", "Esta tarjeta no lo necesita: ya genera varias imágenes por fotograma."),
    (
        "Automatic: off, because a mod of another maker is loaded that may be an unlocker itself (MFGUnlocker or winmm.dll).",
        "look.mfg_state.other",
        "",
    ),
    (
        "Automatic: off, because the nvngx_dlssg.dll here is too old or unknown to it, so 2x is the most. A newer one, or on, tries it again.",
        "look.mfg_state.old",
        "",
    ),
    (
        "Automatic: off while VSync (Sync interval) is on, because 3x and more do not wait for the screen's refresh. For 3x and more turn VSync off, or this on, and restart.",
        "look.mfg_state.vsync",
        "",
    ),
    (
        "Automatic: it turns on by itself when 3x or more is chosen at the start of the game. 2x does not need it.",
        "look.mfg_state.auto",
        "",
    ),
    ("Off now. It counts from the next start on.", "", "Desactivado. Cuenta a partir del próximo inicio."),
    (
        "Does nothing yet: on an RTX 20 or 30 it needs that mod's own file (winmm.dll or MFGUnlocker.dll in a folder mfg), Streamline's files, and frame generation on at the start.",
        "",
        "Aún no hace nada: en una RTX 20 o 30 necesita el archivo de ese mod (winmm.dll o MFGUnlocker.dll en una carpeta mfg), los archivos de Streamline y la generación de fotogramas activada al iniciar.",
    ),
    ("Does nothing on this card: it is for the RTX 40.", "", "No hace nada en esta tarjeta: es para las RTX 40."),
    ("On: this card may make more than one picture to a frame.", "", "Activado: esta tarjeta puede generar más de una imagen por fotograma."),
    (
        "On, but the nvngx_dlssg.dll in use is too old or unknown to it, so 2x is the most. `fruki-motor.exe get-dlss` fetches a newer one.",
        "",
        "Activado, pero el nvngx_dlssg.dll en uso es demasiado antiguo o no lo conoce, así que el máximo es 2x. `fruki-motor.exe get-dlss` descarga uno más nuevo.",
    ),
    (
        "On, but more than 2x failed again and again in this start. The log says how.",
        "look.mfg_state.failed",
        "",
    ),
    ("On. It acts when frame generation begins.", "", "Activado. Actúa cuando empieza la generación de fotogramas."),
    ("Enable DLSS 5", "", "Activar DLSS 5"),
    (
        "Turns on NVIDIA's DLSS 5 neural rendering. After the frame has been upscaled, an AI model works on the finished picture and adjusts its tone and fine detail; the rows below set how much. It costs extra GPU time, so expect fewer frames per second. It needs DLSS as the upscaler, or FSR or DittoSR with frame generation on. If NVIDIA's library refuses (card, driver or model too old), the picture stays as it is without it and the status line says why. Experimental. Default: Off.",
        "",
        "Activa el renderizado neuronal DLSS 5 de NVIDIA. Tras el escalado, un modelo de IA trabaja sobre la imagen terminada y ajusta su tono y su detalle fino; las filas de abajo dicen cuánto. Cuesta tiempo de GPU, así que habrá menos fotogramas por segundo. Necesita DLSS como escalador, o FSR o DittoSR con la generación de fotogramas activada. Si la biblioteca de NVIDIA lo rechaza (tarjeta, controlador o modelo antiguos), la imagen queda como sin él y la línea de estado dice por qué. Experimental. Por defecto: no.",
    ),
    ("NR Resolution", "", "NR: resolución"),
    (
        "The size DLSS 5 works at, as a part of your output resolution. Below 100% its model sees a smaller picture, so it needs less of the card's time and you get more frames per second back, most of all at 4K. Your picture keeps its full resolution; only what DLSS 5 changes in it is coarser, so fine detail in faces, hair and fabric gains less. Changing it reloads the model, so expect a short hitch. Default: 100%.",
        "",
        "El tamaño al que trabaja DLSS 5, como parte de tu resolución de salida. Por debajo del 100% su modelo ve una imagen más pequeña: necesita menos tiempo de la tarjeta y recuperas fotogramas por segundo, sobre todo a 4K. Tu imagen conserva toda su resolución; solo es más basto lo que DLSS 5 cambia en ella, así que el detalle fino de caras, pelo y telas gana menos. Al cambiarlo se recarga el modelo: habrá un tirón breve. Por defecto: 100%.",
    ),
    ("NR Keep Lights", "", "NR: conservar las luces"),
    (
        "DLSS 5 can turn bright lamps, signs and HDR highlights dimmer and greyer. On: what is bright keeps at least 95% of its own brightness and its color; the rest of the picture stays as DLSS 5 made it. Off: DLSS 5's result is shown as it is. Default: Off.",
        "",
        "DLSS 5 puede apagar y agrisar las lámparas, los rótulos y los brillos HDR. Activado: lo que brilla conserva al menos el 95% de su brillo y su color; el resto de la imagen queda como la dejó DLSS 5. Desactivado: se muestra el resultado de DLSS 5 tal cual. Por defecto: no.",
    ),
    // Why the upscaler chosen does not work (`render/upscaler.rs`).
    (
        "DLSS is not in use: its file is missing (`fruki-motor.exe get-dlss` fetches it). The game's own upscaler works instead.",
        "",
        "DLSS no se usa: falta su archivo (`fruki-motor.exe get-dlss` lo descarga). En su lugar trabaja el reescalador del juego.",
    ),
    (
        "DLSS is not in use: it does not start on this card. The game's own upscaler works instead. FSR works here.",
        "",
        "DLSS no se usa: no arranca en esta tarjeta. En su lugar trabaja el reescalador del juego. FSR funciona aquí.",
    ),
    (
        "DLSS is not in use: it does not start on this card. The game's own upscaler works instead.",
        "",
        "DLSS no se usa: no arranca en esta tarjeta. En su lugar trabaja el reescalador del juego.",
    ),
    (
        "FSR is not in use: its library was not loaded. The game's own upscaler works instead.",
        "",
        "FSR no se usa: no se cargó su biblioteca. En su lugar trabaja el reescalador del juego.",
    ),
    (
        "The game's own upscaler is working: AMD's FSR files are not here. Get them in Fruki's launcher: Graphics > DLSS and FSR files > AMD FSR.",
        "",
        "Trabaja el reescalador del juego: faltan los archivos de FSR de AMD. Consíguelos en el launcher de Fruki: Gráficos > Archivos de DLSS y FSR > AMD FSR.",
    ),
    ("NR Passes", "", "NR: pasadas"),
    (
        "How many times DLSS 5 goes over each picture, 1 to 10. Every pass works on the result of the one before, so the effect gets stronger; the settings below count for each pass. Each pass costs about as much of the card's time and memory as the first, so frames per second drop with every step. More than 2 can look overdone: lower NR Intensity then. If the card has no room for all of them, the ones that fit are used. Changing it reloads the model, so expect a short hitch. Default: 1.",
        "",
        "Cuántas veces repasa DLSS 5 cada imagen, de 1 a 10. Cada pasada trabaja sobre la anterior, así que el efecto crece; los ajustes de abajo cuentan en cada una. Cada pasada cuesta casi tanto tiempo y memoria de la tarjeta como la primera, así que los FPS bajan a cada paso. Más de 2 puede verse exagerado: baja entonces la intensidad. Si no caben todas en la tarjeta, se usan las que quepan. Al cambiarlo se recarga el modelo: habrá un tirón breve. Por defecto: 1.",
    ),
    ("NR Preset", "", "NR: modelo"),
    (
        "Which of NVIDIA's four neural models (0 to 3) does the work. FRUKI passes the number straight through and has no names for them, so try each in the same spot and keep the one you like. Changing it reloads the model, so expect a short hitch. If the picture looks wrong, go back to 0. Default: 0.",
        "",
        "Cuál de los cuatro modelos neuronales de NVIDIA (0 a 3) hace el trabajo. FRUKI pasa el número tal cual y no tiene nombres para ellos: prueba cada uno en el mismo sitio y quédate con el que te guste. Al cambiarlo se recarga el modelo: habrá un tirón breve. Si la imagen se ve mal, vuelve al 0. Por defecto: 0.",
    ),
    ("NR Style", "", "NR: estilo"),
    (
        "The look variant (0 to 3) NVIDIA's model applies. Preset picks the model, Style picks how its result looks, and Intensity decides how much of it you get. FRUKI has no names for the four; compare them standing still in a bright scene and keep the one you like. Default: 1.",
        "",
        "La variante de aspecto (0 a 3) que aplica el modelo de NVIDIA. «Modelo» elige el modelo, «Estilo» cómo se ve su resultado e «Intensidad» cuánto recibes. FRUKI no tiene nombres para las cuatro: compáralas sin moverte en una escena clara y quédate con la que te guste. Por defecto: 1.",
    ),
    ("NR Intensity", "", "NR: intensidad"),
    (
        "How strongly the neural result is blended into the picture, 0% to 100%. 100% is the full effect. Lower it if the picture looks over-processed or too different from normal DLSS. At 0% nothing visible changes but the pass still costs performance; to get rid of it, turn Enable DLSS 5 off. Default: 100%.",
        "",
        "Con qué fuerza se mezcla el resultado neuronal en la imagen, de 0% a 100%. 100% es el efecto completo. Bájalo si la imagen se ve demasiado procesada o muy distinta del DLSS normal. Al 0% no cambia nada visible, pero la pasada sigue costando rendimiento; para quitarla, desactiva DLSS 5. Por defecto: 100%.",
    ),
    ("NR Local Tone", "", "NR: tono local"),
    (
        "How much the model may lighten or darken parts of the picture area by area to balance contrast, for example a face in shadow next to a bright window. Higher gives more even, punchier lighting; lower keeps the game's own lighting. At 0% no local tone changes are made. Default: 100%.",
        "",
        "Cuánto puede aclarar u oscurecer el modelo zonas de la imagen para equilibrar el contraste, por ejemplo una cara en sombra junto a una ventana clara. Más alto da una luz más pareja y viva; más bajo conserva la del juego. Al 0% no hay cambios de tono local. Por defecto: 100%.",
    ),
    ("NR Color Tone", "", "NR: tono de color"),
    (
        "How much of DLSS 5's own change to the colors you get. 100% is the model's full color look. Lower it if skin, sky or lights turn too warm, too cold or too strong in color. At 0% the game's own colors stay and DLSS 5 only changes light and fine detail. It does not make DLSS 5 cheaper. Below 100% the picture takes one more small step on the card, and going to or from 100% reloads the model, so expect a short hitch. Default: 100%.",
        "",
        "Cuánto recibes del cambio de color propio de DLSS 5. 100% es el color completo del modelo. Bájalo si la piel, el cielo o las luces quedan demasiado cálidos, fríos o intensos. Al 0% quedan los colores del juego y DLSS 5 solo cambia la luz y el detalle fino. No abarata DLSS 5. Por debajo del 100% la imagen da un pequeño paso más en la tarjeta, y entrar o salir del 100% recarga el modelo: habrá un tirón breve. Por defecto: 100%.",
    ),
    ("NR Local Structure", "", "NR: estructura local"),
    (
        "How much the model may restore and sharpen fine detail such as textures, edges, hair and fabric. Higher is crisper; too high can look crunchy or over-sharpened. Lower is softer and closer to plain DLSS. At 0% no detail changes are made. Skin has its own row below. Default: 100%.",
        "",
        "Cuánto puede recuperar y afilar el modelo el detalle fino: texturas, bordes, pelo y telas. Más alto es más nítido; demasiado puede verse áspero. Más bajo es más suave y cercano al DLSS normal. Al 0% no hay cambios de detalle. La piel tiene su propia fila abajo. Por defecto: 100%.",
    ),
    ("NR Skin Structure", "", "NR: estructura de la piel"),
    (
        "The same detail control as Local Structure, but only for skin. Auto lets NVIDIA's model choose its own value, which suits most people. Pick a percentage if skin looks too smooth and waxy (raise it) or too grainy and overdone (lower it). Default: Auto.",
        "",
        "El mismo control de detalle que la estructura local, pero solo para la piel. «Auto» deja que el modelo de NVIDIA elija su valor, que sirve en la mayoría de casos. Elige un porcentaje si la piel se ve demasiado lisa y cerosa (súbelo) o con demasiado grano (bájalo). Por defecto: Auto.",
    ),
    ("NR Automatic Mask", "", "NR: máscara automática"),
    (
        "Asks the model to work out for itself where its effect belongs in the picture, instead of treating every pixel the same. Try it if parts of the picture look processed that should not be. If you see odd patches or edges that flicker, turn it off. Default: Off.",
        "",
        "Pide al modelo que decida por sí mismo dónde va su efecto en la imagen, en vez de tratar igual todos los píxeles. Pruébalo si se ven procesadas partes que no deberían. Si ves manchas raras o bordes que parpadean, desactívalo. Por defecto: no.",
    ),
    ("NR UI Correction", "", "NR: corrección de interfaz"),
    (
        "Tells the model the picture contains interface (HUD, menus, subtitles) so it tries to keep that from being altered. Turn it on if text or icons look warped, smeared or shimmering with DLSS 5 on. Default: Off.",
        "",
        "Avisa al modelo de que la imagen contiene interfaz (HUD, menús, subtítulos) para que procure no alterarla. Actívalo si el texto o los iconos se ven deformados, borrosos o temblorosos con DLSS 5. Por defecto: no.",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_is_there_once_and_whole() {
        let all: Vec<&Word> = WORDS.iter().flat_map(|part| part.iter()).collect();
        for (i, &&(english, key, spanish)) in all.iter().enumerate() {
            assert!(!all[..i].iter().any(|word| word.0 == english), "{english}: twice");
            assert!(key.is_empty() || i18n::lookup(key).is_some(), "{english}: no text {key}");
            assert!(!(key.is_empty() && spanish.is_empty()), "{english}: neither a key nor Spanish");
            let portuguese = PORTUGUESE.iter().find(|word| word.0 == english).map(|word| word.1);
            assert!(!key.is_empty() || portuguese.is_some_and(|said| said.matches("{}").count() == english.matches("{}").count()), "{english}: no Portuguese");
            assert!(spanish.is_empty() || spanish.matches("{}").count() == english.matches("{}").count(), "{english}: another number of values");
        }
    }

    #[test]
    fn a_state_of_frame_generation_is_said_whole_in_the_language() {
        for &(english, key) in STATES {
            let text = i18n::in_english(|| i18n::text(key).to_owned());
            assert_eq!(text.replace("{0}", "{}").replace("{1}", "{}"), english, "{key}: another text than the renderer's");
        }
        assert_eq!(values("Frame generation: 2x by Streamline. More than 2x counts from the next start on", STATES[7].0), Some(vec!["2", "Streamline"]));
        let why = "No frame generation: DLSS: it needs an RTX 40 or 50, and nothing is missing here. FSR's frame generation runs on this card; FSR: \
                   AMD's files are missing. Close the game and download them in Fruki's launcher: Graphics > DLSS and FSR files > AMD FSR";
        let part = r"Frame generation: 2x by FSR. DLSS was chosen and makes none here: it needs an RTX 40 or 50, and nothing is missing here. FSR's frame generation runs on this card";
        i18n::in_english(|| assert_eq!([state(why), state(part)], [why, part]));
        assert_eq!(values("Frame generation: 4x asked for, 2x shown by Streamline", STATES[4].0), Some(vec!["4", "2"]));
        assert_eq!(values("Frame generation is off", STATES[3].0), None);
        assert_eq!(values("Frame generation: 2x by FSR, or so", STATES[6].0), None);
    }

    #[test]
    fn values_stand_where_the_text_has_them() {
        i18n::in_english(|| {
            assert_eq!(with("Cleared {} (saved to {}).", &[&"Jump", &"a.ini"]), "Cleared Jump (saved to a.ini).");
            assert_eq!([say("Frame"), say("nothing of ours")], ["Frame", "nothing of ours"]);
        });
        assert_eq!([capital("más largo"), capital("DLSS"), capital("")], ["Más largo", "DLSS", ""]);
    }
}
