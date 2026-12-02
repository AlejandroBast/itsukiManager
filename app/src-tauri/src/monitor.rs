//! Vigilancia en segundo plano mientras la app está abierta (también desde la
//! bandeja): una foto diaria del historial de la unidad del sistema, una
//! notificación cuando una unidad pasa a «Aviso» o «Crítico» y otra cuando la
//! salud de un disco (SMART) empeora.

use std::collections::HashMap;
use std::time::Duration;

use itsuki_core::alerts::{AlertRules, Level, volume_status};
use itsuki_core::format::now_unix;
use itsuki_core::health::{self, HealthLevel};
use itsuki_core::history::{DEFAULT_MIN_FOLDER, History};
use itsuki_core::system::{self, DriveKind};
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;

use crate::state::{AppState, system_root};

/// Deja terminar el análisis con el que arranca el inicio.
const FIRST_CHECK: Duration = Duration::from_secs(120);
const CHECK_EVERY: Duration = Duration::from_secs(3600);
/// Una foto al día (con margen para que la hora de la revisión no la retrase).
const SNAPSHOT_EVERY: i64 = 23 * 3600;

pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        // Nivel anterior de cada unidad: solo se avisa cuando empeora.
        let mut levels: HashMap<String, Level> = HashMap::new();
        let mut health_levels: HashMap<String, HealthLevel> = HashMap::new();
        std::thread::sleep(FIRST_CHECK);
        loop {
            if let Err(e) = daily_snapshot(&app) {
                eprintln!("foto diaria: {e}");
            }
            if let Err(e) = check_alerts(&app, &mut levels) {
                eprintln!("avisos: {e}");
            }
            check_health(&app, &mut health_levels);
            std::thread::sleep(CHECK_EVERY);
        }
    });
}

/// Guarda una foto de la unidad del sistema si la última tiene casi un día.
fn daily_snapshot(app: &AppHandle) -> Result<(), String> {
    let root = system_root();
    let mut history = History::open_default().map_err(|e| e.to_string())?;
    let now = now_unix();
    let last = history.latest_before(&root, now + 1, None).map_err(|e| e.to_string())?;
    if last.is_some_and(|s| now - s.taken_at < SNAPSHOT_EVERY) {
        return Ok(());
    }
    // Escaneo nuevo: lo guardado en memoria puede ser de hace horas.
    let tree = app.state::<AppState>().tree(app, &root, true)?;
    let volume = system::volume_of(&root);
    history.save(&tree, volume.as_ref(), DEFAULT_MIN_FOLDER, now_unix()).map_err(|e| e.to_string())?;
    Ok(())
}

fn check_alerts(app: &AppHandle, levels: &mut HashMap<String, Level>) -> Result<(), String> {
    let volumes: Vec<_> = system::volumes()
        .into_iter()
        .filter(|v| matches!(v.kind, DriveKind::Fixed | DriveKind::Removable) && v.total > 0)
        .collect();
    let history = History::open_default().ok();
    let status =
        volume_status(&volumes, history.as_ref(), &AlertRules::default(), now_unix()).map_err(|e| e.to_string())?;
    for st in status {
        let drive = st.volume.root.display().to_string().trim_end_matches('\\').to_string();
        let before = levels.insert(drive.clone(), st.level).unwrap_or(Level::Ok);
        if st.level <= before {
            continue;
        }
        let title = match st.level {
            Level::Critical => format!("{drive} está casi llena"),
            _ => format!("{drive} se está quedando sin espacio"),
        };
        let body = if st.reasons.is_empty() {
            "Abre ItsukiManager para ver qué ocupa más.".into()
        } else {
            st.reasons.join(" · ")
        };
        let _ = app.notification().builder().title(title).body(body).show();
    }
    Ok(())
}

/// Avisa cuando un disco pasa a «Atención» o «Mal» (la primera revisión también
/// avisa si ya lo está: es algo que conviene saber aunque no haya cambiado).
fn check_health(app: &AppHandle, levels: &mut HashMap<String, HealthLevel>) {
    for d in health::disks() {
        if d.level < HealthLevel::Caution {
            levels.insert(d.model.clone(), d.level);
            continue;
        }
        let before = levels.insert(d.model.clone(), d.level).unwrap_or(HealthLevel::Good);
        if d.level <= before {
            continue;
        }
        let name =
            if d.volumes.is_empty() { d.model.clone() } else { format!("{} ({})", d.model, d.volumes.join(" ")) };
        let title = match d.level {
            HealthLevel::Bad => format!("El disco {name} está fallando"),
            _ => format!("El disco {name} necesita atención"),
        };
        let mut body = d.reasons.join(" · ");
        if d.level == HealthLevel::Bad {
            body.push_str(". Haz una copia de seguridad cuanto antes.");
        }
        let _ = app.notification().builder().title(title).body(body).show();
    }
}
