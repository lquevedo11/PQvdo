//! FRUKI: original, platform-independent host-side engine components.
//! No dependency on another port, game executable, rendering API wrapper or
//! inherited runtime. The D3D12 executor supplies measured budgets and fences.
pub mod fruki_memory;
pub mod fruki_menu;
pub mod fruki_stream;
pub mod fruki_telemetry;

pub mod fruki_content;

pub mod fruki_settings;

pub mod fruki_spill;
