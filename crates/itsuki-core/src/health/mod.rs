//! Salud de los discos (SMART), sin necesidad de administrador.
//!
//! - NVMe: registro de salud (log 02h) con `IOCTL_STORAGE_QUERY_PROPERTY`.
//! - SATA/ATA: atributos SMART con `IOCTL_STORAGE_PREDICT_FAILURE` (Windows
//!   devuelve la tabla SMART del disco y si prevé un fallo) y la temperatura,
//!   también la máxima de toda la vida, con el registro SCT (E0h).
//!
//! Lo que se decodifica y se evalúa aquí es puro (se prueba sin discos); las
//! consultas a Windows están en `win`.

use serde::Serialize;

#[cfg(windows)]
mod win;

/// Estado general de un disco.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub enum HealthLevel {
    /// El disco no informa de su salud (USB, RAID, máquinas virtuales…).
    Unknown,
    Good,
    Caution,
    Bad,
}

impl HealthLevel {
    pub fn label(self) -> &'static str {
        match self {
            HealthLevel::Unknown => "Sin datos",
            HealthLevel::Good => "Bien",
            HealthLevel::Caution => "Atención",
            HealthLevel::Bad => "Mal",
        }
    }
}

/// Tipo de soporte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum MediaKind {
    Ssd,
    Hdd,
    Unknown,
}

/// Un atributo SMART de un disco ATA.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SmartAttribute {
    pub id: u8,
    pub name: &'static str,
    /// Valor normalizado actual (100 o 200 suele ser «perfecto»; baja con el desgaste).
    pub value: u8,
    pub worst: u8,
    /// Los 6 bytes del valor bruto como entero.
    pub raw: u64,
    /// Valor bruto interpretado para mostrar (`17.806 h`, `31 °C`, `0`…).
    pub display: String,
}

/// Registro de salud de un NVMe.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NvmeLog {
    /// Bits de aviso crítico (0 = ninguno).
    pub critical_warning: u8,
    pub temperature: i32,
    /// Reserva disponible y umbral del fabricante, en %.
    pub available_spare: u8,
    pub spare_threshold: u8,
    /// Vida estimada consumida, en % (puede pasar de 100).
    pub percentage_used: u8,
    pub bytes_read: u64,
    pub bytes_written: u64,
    pub power_cycles: u64,
    pub power_on_hours: u64,
    pub unsafe_shutdowns: u64,
    pub media_errors: u64,
    pub error_log_entries: u64,
    /// Minutos por encima de la temperatura de aviso y de la crítica.
    pub warning_temp_minutes: u32,
    pub critical_temp_minutes: u32,
}

/// Salud de un disco físico.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskHealth {
    /// Número de `\\.\PhysicalDriveN`.
    pub number: u32,
    pub model: String,
    pub firmware: String,
    /// Bus: `NVMe`, `SATA`, `USB`…
    pub bus: String,
    pub media: MediaKind,
    pub size: u64,
    /// Letras de las unidades que viven en este disco (`C:`, `D:`).
    pub volumes: Vec<String>,
    pub level: HealthLevel,
    /// Por qué no está «Bien», en frases cortas.
    pub reasons: Vec<String>,
    pub temperature: Option<i32>,
    /// Temperatura máxima registrada en toda su vida (solo ATA con SCT).
    pub temperature_max: Option<i32>,
    pub power_on_hours: Option<u64>,
    pub power_cycles: Option<u64>,
    /// `Some(true)` si el propio disco prevé un fallo (solo ATA).
    pub predict_failure: Option<bool>,
    pub nvme: Option<NvmeLog>,
    pub attributes: Vec<SmartAttribute>,
}

impl DiskHealth {
    fn empty(number: u32) -> Self {
        DiskHealth {
            number,
            model: String::new(),
            firmware: String::new(),
            bus: String::new(),
            media: MediaKind::Unknown,
            size: 0,
            volumes: Vec::new(),
            level: HealthLevel::Unknown,
            reasons: Vec::new(),
            temperature: None,
            temperature_max: None,
            power_on_hours: None,
            power_cycles: None,
            predict_failure: None,
            nvme: None,
            attributes: Vec::new(),
        }
    }

    /// Calcula `level` y `reasons` a partir de los datos leídos.
    pub fn evaluate(&mut self) {
        let mut bad = Vec::new();
        let mut caution = Vec::new();

        if let Some(n) = &self.nvme {
            if n.critical_warning & 0x04 != 0 {
                bad.push("El disco informa de que su fiabilidad está degradada".to_string());
            }
            if n.critical_warning & 0x08 != 0 {
                bad.push("El disco se ha puesto en solo lectura".to_string());
            }
            if n.critical_warning & 0x10 != 0 {
                bad.push("Falló la copia de seguridad de la memoria volátil".to_string());
            }
            if n.critical_warning & 0x01 != 0 || (n.spare_threshold > 0 && n.available_spare < n.spare_threshold) {
                bad.push(format!("Reserva por debajo del mínimo ({} %)", n.available_spare));
            } else if n.spare_threshold > 0 && n.available_spare < n.spare_threshold.saturating_add(10) {
                caution.push(format!("Queda poca reserva ({} %)", n.available_spare));
            }
            if n.percentage_used >= 100 {
                bad.push(format!("Vida estimada agotada ({} % usada)", n.percentage_used));
            } else if n.percentage_used >= 90 {
                caution.push(format!("Vida estimada casi agotada ({} % usada)", n.percentage_used));
            }
            if n.media_errors > 0 {
                caution.push(format!("{} errores de datos en el disco", crate::format::count(n.media_errors)));
            }
            if n.critical_warning & 0x02 != 0 {
                caution.push("Ha superado su temperatura de aviso".to_string());
            }
        }

        if self.predict_failure == Some(true) {
            bad.push("El propio disco prevé un fallo".to_string());
        }
        for (id, what) in
            [(5, "sectores reasignados"), (197, "sectores pendientes de reasignar"), (198, "sectores ilegibles")]
        {
            if let Some(a) = self.attributes.iter().find(|a| a.id == id) {
                let n = a.raw & 0xFFFF_FFFF;
                if n > 0 {
                    caution.push(format!("{} {what}", crate::format::count(n)));
                }
            }
        }

        if let Some(t) = self.temperature {
            let limit = if self.media == MediaKind::Hdd { 55 } else { 70 };
            if t >= limit {
                caution.push(format!("Temperatura alta ({t} °C)"));
            }
        }

        let readable = self.nvme.is_some() || !self.attributes.is_empty() || self.predict_failure.is_some();
        self.level = if !bad.is_empty() {
            HealthLevel::Bad
        } else if !caution.is_empty() {
            HealthLevel::Caution
        } else if readable {
            HealthLevel::Good
        } else {
            HealthLevel::Unknown
        };
        bad.extend(caution);
        self.reasons = bad;
    }
}

/// Lee la salud de todos los discos físicos.
#[cfg(windows)]
pub fn disks() -> Vec<DiskHealth> {
    win::disks()
}

#[cfg(not(windows))]
pub fn disks() -> Vec<DiskHealth> {
    Vec::new()
}

/// Decodifica el registro de salud NVMe (log 02h, 512 bytes).
pub fn parse_nvme_log(b: &[u8]) -> Option<NvmeLog> {
    if b.len() < 512 {
        return None;
    }
    let u64_at = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
    let u32_at = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    // Las «unidades de datos» son de 1000 sectores de 512 bytes.
    let units = |o: usize| u64_at(o).saturating_mul(512_000);
    let kelvin = u16::from_le_bytes([b[1], b[2]]) as i32;
    Some(NvmeLog {
        critical_warning: b[0],
        temperature: if kelvin > 0 { kelvin - 273 } else { 0 },
        available_spare: b[3],
        spare_threshold: b[4],
        percentage_used: b[5],
        bytes_read: units(32),
        bytes_written: units(48),
        power_cycles: u64_at(112),
        power_on_hours: u64_at(128),
        unsafe_shutdowns: u64_at(144),
        media_errors: u64_at(160),
        error_log_entries: u64_at(176),
        warning_temp_minutes: u32_at(192),
        critical_temp_minutes: u32_at(196),
    })
}

/// Decodifica la tabla de atributos SMART (respuesta de SMART READ DATA, 512 bytes):
/// 30 entradas de 12 bytes desde el byte 2.
pub fn parse_ata_attributes(b: &[u8]) -> Vec<SmartAttribute> {
    let mut out = Vec::new();
    if b.len() < 362 {
        return out;
    }
    for i in 0..30 {
        let e = &b[2 + i * 12..2 + i * 12 + 12];
        let id = e[0];
        if id == 0 {
            continue;
        }
        let mut raw = 0u64;
        for k in (0..6).rev() {
            raw = (raw << 8) | e[5 + k] as u64;
        }
        out.push(SmartAttribute {
            id,
            name: attribute_name(id),
            value: e[3],
            worst: e[4],
            raw,
            display: display_raw(id, raw),
        });
    }
    out
}

/// Temperatura actual y máxima de toda la vida del registro SCT Status (E0h).
pub fn parse_sct_temperatures(b: &[u8]) -> (Option<i32>, Option<i32>) {
    if b.len() < 205 {
        return (None, None);
    }
    let temp = |v: u8| (v != 0x80).then_some(v as i8 as i32);
    (temp(b[200]), temp(b[204]))
}

fn display_raw(id: u8, raw: u64) -> String {
    use crate::format::count;
    match id {
        9 => format!("{} h", count(raw & 0xFFFF_FFFF)),
        190 | 194 => format!("{} °C", raw & 0xFF),
        5 | 196 | 197 | 198 => count(raw & 0xFFFF_FFFF),
        _ => count(raw),
    }
}

/// Nombre en español de los atributos más comunes.
pub fn attribute_name(id: u8) -> &'static str {
    match id {
        1 => "Errores de lectura",
        2 => "Rendimiento",
        3 => "Tiempo de arranque del motor",
        4 => "Arranques y paradas del motor",
        5 => "Sectores reasignados",
        7 => "Errores de búsqueda",
        8 => "Rendimiento de búsqueda",
        9 => "Horas encendido",
        10 => "Reintentos de arranque del motor",
        11 => "Reintentos de calibración",
        12 => "Ciclos de encendido",
        13 => "Errores de lectura leves",
        170 => "Bloques de reserva disponibles",
        171 => "Fallos de programación",
        172 => "Fallos de borrado",
        173 => "Desgaste medio",
        174 => "Apagados inesperados",
        175 => "Protección ante cortes de corriente",
        177 => "Desgaste",
        179 => "Bloques de reserva usados",
        180 => "Bloques de reserva sin usar",
        181 => "Fallos de programación",
        182 => "Fallos de borrado",
        183 => "Bloques defectuosos en uso",
        184 => "Errores de extremo a extremo",
        187 => "Errores no corregibles notificados",
        188 => "Comandos agotados por tiempo",
        189 => "Escrituras a gran altura",
        190 => "Temperatura del flujo de aire",
        191 => "Golpes detectados",
        192 => "Apagados bruscos",
        193 => "Ciclos de carga del cabezal",
        194 => "Temperatura",
        195 => "Errores corregidos por ECC",
        196 => "Eventos de reasignación",
        197 => "Sectores pendientes",
        198 => "Sectores ilegibles",
        199 => "Errores CRC de la conexión",
        200 => "Errores de escritura",
        202 => "Vida restante",
        231 => "Vida restante",
        232 => "Reserva disponible",
        233 => "Desgaste del soporte",
        234 => "Escrituras en NAND",
        235 => "Bloques en buen estado",
        240 => "Horas de vuelo del cabezal",
        241 => "Total escrito",
        242 => "Total leído",
        _ => "Del fabricante",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nvme_log() -> Vec<u8> {
        let mut b = vec![0u8; 512];
        b[1..3].copy_from_slice(&311u16.to_le_bytes()); // 38 °C
        b[3] = 100;
        b[4] = 10;
        b[5] = 3;
        b[48..56].copy_from_slice(&7_000_000u64.to_le_bytes());
        b[112..120].copy_from_slice(&139u64.to_le_bytes());
        b[128..136].copy_from_slice(&468u64.to_le_bytes());
        b
    }

    fn disk() -> DiskHealth {
        DiskHealth::empty(0)
    }

    #[test]
    fn nvme_se_decodifica() {
        let n = parse_nvme_log(&nvme_log()).unwrap();
        assert_eq!(n.temperature, 38);
        assert_eq!((n.available_spare, n.spare_threshold, n.percentage_used), (100, 10, 3));
        assert_eq!(n.bytes_written, 7_000_000 * 512_000);
        assert_eq!((n.power_cycles, n.power_on_hours), (139, 468));
        assert!(parse_nvme_log(&[0; 100]).is_none());
    }

    #[test]
    fn nvme_sano_esta_bien() {
        let mut d = disk();
        d.nvme = parse_nvme_log(&nvme_log());
        d.temperature = Some(38);
        d.evaluate();
        assert_eq!(d.level, HealthLevel::Good);
        assert!(d.reasons.is_empty());
    }

    #[test]
    fn nvme_con_aviso_critico_o_reserva_baja_esta_mal() {
        let mut d = disk();
        let mut n = parse_nvme_log(&nvme_log()).unwrap();
        n.available_spare = 5;
        d.nvme = Some(n);
        d.evaluate();
        assert_eq!(d.level, HealthLevel::Bad);

        let mut n = parse_nvme_log(&nvme_log()).unwrap();
        n.percentage_used = 95;
        n.available_spare = 15;
        d.nvme = Some(n);
        d.evaluate();
        assert_eq!(d.level, HealthLevel::Caution);
        assert_eq!(d.reasons.len(), 2);
    }

    #[test]
    fn atributos_ata_y_sectores() {
        let mut b = vec![0u8; 512];
        let put = |b: &mut Vec<u8>, i: usize, id: u8, value: u8, raw: u64| {
            let e = 2 + i * 12;
            b[e] = id;
            b[e + 3] = value;
            b[e + 4] = value;
            b[e + 5..e + 11].copy_from_slice(&raw.to_le_bytes()[..6]);
        };
        put(&mut b, 0, 9, 80, 17_806);
        put(&mut b, 1, 194, 31, 0x000E_0000_001F);
        put(&mut b, 2, 5, 100, 0);
        let attrs = parse_ata_attributes(&b);
        assert_eq!(attrs.len(), 3);
        assert_eq!(attrs[0].display, "17.806 h");
        assert_eq!(attrs[1].display, "31 °C");

        let mut d = disk();
        d.media = MediaKind::Hdd;
        d.predict_failure = Some(false);
        d.attributes = attrs.clone();
        d.evaluate();
        assert_eq!(d.level, HealthLevel::Good);

        put(&mut b, 2, 5, 100, 8);
        d.attributes = parse_ata_attributes(&b);
        d.evaluate();
        assert_eq!(d.level, HealthLevel::Caution);
        assert_eq!(d.reasons, vec!["8 sectores reasignados".to_string()]);

        d.predict_failure = Some(true);
        d.evaluate();
        assert_eq!(d.level, HealthLevel::Bad);
    }

    #[test]
    fn temperatura_alta_segun_tipo() {
        let mut d = disk();
        d.predict_failure = Some(false);
        d.media = MediaKind::Hdd;
        d.temperature = Some(56);
        d.evaluate();
        assert_eq!(d.level, HealthLevel::Caution);
        d.media = MediaKind::Ssd;
        d.evaluate();
        assert_eq!(d.level, HealthLevel::Good);
    }

    #[test]
    fn sin_datos_es_desconocido() {
        let mut d = disk();
        d.evaluate();
        assert_eq!(d.level, HealthLevel::Unknown);
    }

    #[test]
    fn sct_temperaturas() {
        let mut b = vec![0u8; 512];
        b[200] = 31;
        b[204] = 56;
        assert_eq!(parse_sct_temperatures(&b), (Some(31), Some(56)));
        b[204] = 0x80;
        assert_eq!(parse_sct_temperatures(&b), (Some(31), None));
    }
}
