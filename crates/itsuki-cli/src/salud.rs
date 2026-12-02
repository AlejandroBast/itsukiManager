//! `itsuki salud`: estado SMART de los discos.

use std::path::PathBuf;

use clap::Args;
use itsuki_core::format::{count, size};
use itsuki_core::health::{self, DiskHealth, HealthLevel, MediaKind};

use crate::ui::{Cell, Style, Table};
use crate::{Ctx, Res};

#[derive(Args)]
pub(crate) struct SaludArgs {
    /// Muestra también todos los atributos SMART (o el registro NVMe completo)
    #[arg(long)]
    detalle: bool,
    /// Guarda el resultado en JSON
    #[arg(long, value_name = "ARCHIVO")]
    json: Option<PathBuf>,
}

/// Error que solo cambia el código de salida (los avisos ya se han mostrado).
#[derive(Debug)]
struct Unhealthy;

impl std::fmt::Display for Unhealthy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("algún disco necesita atención")
    }
}

impl std::error::Error for Unhealthy {}

fn level_text(st: Style, level: HealthLevel) -> String {
    let text = format!("Estado: {}", level.label());
    match level {
        HealthLevel::Good => st.green(&text),
        HealthLevel::Caution => st.yellow(&text),
        HealthLevel::Bad => st.red(&text),
        HealthLevel::Unknown => st.dim(&text),
    }
}

fn summary(d: &DiskHealth) -> Vec<String> {
    let mut parts = Vec::new();
    if let Some(t) = d.temperature {
        parts.push(match d.temperature_max {
            Some(m) => format!("{t} °C (máx. {m} °C)"),
            None => format!("{t} °C"),
        });
    }
    if let Some(n) = &d.nvme {
        parts.push(format!("vida usada {} %", n.percentage_used));
        parts.push(format!("reserva {} %", n.available_spare));
        parts.push(format!("{} escritos", size(n.bytes_written)));
    }
    if let Some(h) = d.power_on_hours {
        parts.push(format!("{} h encendido", count(h)));
    }
    if let Some(c) = d.power_cycles {
        parts.push(format!("{} encendidos", count(c)));
    }
    parts
}

impl Ctx<'_> {
    pub(crate) fn salud(&self, a: &SaludArgs) -> Res {
        let st = self.style;
        let disks = health::disks();
        if let Some(path) = &a.json {
            std::fs::write(path, serde_json::to_string_pretty(&disks)?)?;
        }
        println!("{}", st.title("Salud de los discos"));
        if disks.is_empty() {
            println!("  No se encontró ningún disco.");
            return Ok(());
        }
        for d in &disks {
            let kind = match d.media {
                MediaKind::Ssd => "SSD",
                MediaKind::Hdd => "HDD",
                MediaKind::Unknown => "",
            };
            let mut head = vec![format!("Disco {}", d.number), d.model.clone(), d.bus.clone()];
            head.extend([kind.to_string(), size(d.size)].into_iter().filter(|s| !s.is_empty() && s != "0 B"));
            if !d.volumes.is_empty() {
                head.push(d.volumes.join(" "));
            }
            println!("\n  {}", st.bold(&head.join(" · ")));
            let mut line = vec![level_text(st, d.level)];
            line.extend(summary(d));
            println!("    {}", line.join(" · "));
            for r in &d.reasons {
                println!("    {} {r}", st.yellow("!"));
            }
            if d.level == HealthLevel::Unknown {
                println!("    {}", st.dim("Este disco no informa de su salud (USB, RAID o disco virtual)."));
            }
            if a.detalle {
                self.detail(d);
            }
        }
        if disks.iter().any(|d| d.level >= HealthLevel::Caution) { Err(Box::new(Unhealthy)) } else { Ok(()) }
    }

    fn detail(&self, d: &DiskHealth) {
        let st = self.style;
        if let Some(n) = &d.nvme {
            let mut t = Table::new(&[("Dato", false), ("Valor", true)]);
            let rows = [
                (
                    "Aviso crítico",
                    if n.critical_warning == 0 { "Ninguno".into() } else { format!("0x{:02X}", n.critical_warning) },
                ),
                ("Temperatura", format!("{} °C", n.temperature)),
                ("Reserva disponible", format!("{} % (mínimo {} %)", n.available_spare, n.spare_threshold)),
                ("Vida usada", format!("{} %", n.percentage_used)),
                ("Datos leídos", size(n.bytes_read)),
                ("Datos escritos", size(n.bytes_written)),
                ("Horas encendido", count(n.power_on_hours)),
                ("Encendidos", count(n.power_cycles)),
                ("Apagados inesperados", count(n.unsafe_shutdowns)),
                ("Errores de datos", count(n.media_errors)),
                ("Entradas del registro de errores", count(n.error_log_entries)),
                ("Minutos a temperatura de aviso", count(n.warning_temp_minutes as u64)),
                ("Minutos a temperatura crítica", count(n.critical_temp_minutes as u64)),
            ];
            for (k, v) in rows {
                t.row(vec![Cell::plain(k), Cell::plain(v)]);
            }
            t.print(st);
        }
        if !d.attributes.is_empty() {
            let mut t =
                Table::new(&[("ID", true), ("Valor", true), ("Peor", true), ("Bruto", true), ("Atributo", false)]);
            for x in &d.attributes {
                t.row(vec![
                    Cell::plain(format!("{:02X}", x.id)),
                    Cell::plain(x.value.to_string()),
                    Cell::plain(x.worst.to_string()),
                    Cell::styled(x.display.clone(), Style::bold),
                    Cell::plain(x.name),
                ]);
            }
            t.print(st);
        }
    }
}
