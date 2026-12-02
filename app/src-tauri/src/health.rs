//! Salud de los discos (SMART) para la sección «Salud del disco» y la insignia de Inicio.

use itsuki_core::health::{self, DiskHealth};

use crate::state::run_blocking;

/// Salud de todos los discos físicos (unos milisegundos; no necesita administrador).
#[tauri::command]
pub async fn disk_health() -> Result<Vec<DiskHealth>, String> {
    run_blocking(|| Ok(health::disks())).await
}
