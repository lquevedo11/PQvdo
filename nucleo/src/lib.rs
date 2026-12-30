//! FRUKI: platform-independent host-side engine components. The experimental
//! RDNA2 layout module has explicit MIT attribution; see TEXTURAS-RDNA2.md.
//! No runtime dependency on another port, game executable or rendering API
//! wrapper. The D3D12 executor supplies measured budgets and fences.
pub mod fruki_memory;
pub mod fruki_menu;
pub mod fruki_stream;
pub mod fruki_telemetry;

pub mod fruki_content;

pub mod fruki_settings;

pub mod fruki_spill;

/// Layout de texturas RDNA2; fonte MIT atribuída em TEXTURAS-RDNA2.md.
pub mod fruki_texture_layout;

pub mod fruki_cpu_memory;

/// Decodificador Opus host próprio, somente com opt-in explícito. Não liga imports PE.
#[cfg(feature = "audio-host")]
pub use fruki_audio_host as fruki_audio;

/// Sessão do alicerce host próprio; não é ABI Xbox.
#[cfg(feature = "base-host")]
pub mod fruki_base_host;

/// Fronteira privada de diálogo do host Windows; sem ABI/binário Xbox.
#[cfg(all(feature = "ui-host", windows))]
pub mod fruki_ui_host;
