// the base's part of the co-op engine's config: included into `config.rs`. Written for the base.

/// Where the engine keeps its files (its player id, its settings); the base's `online\` folder
/// instead of Menyoo's `menyooStuff\` beside the exe. Before the engine first reads it.
pub fn fruki_set_stuff_dir(dir: PathBuf) {
    let _ = DEFAULT_STUFF_DIR.set(dir);
}
