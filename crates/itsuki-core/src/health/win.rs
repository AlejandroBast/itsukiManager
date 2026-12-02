//! Consultas a Windows para leer la salud de los discos.
//!
//! Todo se pide con handles abiertos con acceso 0 (solo consultas), así que
//! funciona sin administrador.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{
    IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_PREDICT_FAILURE,
    IOCTL_STORAGE_QUERY_PROPERTY,
};

use super::{DiskHealth, MediaKind, parse_ata_attributes, parse_nvme_log, parse_sct_temperatures};
use crate::system::{DriveKind, volumes};

/// Discos que se prueban (`\\.\PhysicalDrive0` … `31`); los números pueden tener huecos.
const MAX_DISKS: u32 = 32;

// STORAGE_PROPERTY_ID
const STORAGE_DEVICE_PROPERTY: u32 = 0;
const STORAGE_DEVICE_SEEK_PENALTY_PROPERTY: u32 = 7;
const STORAGE_DEVICE_PROTOCOL_SPECIFIC_PROPERTY: u32 = 50;
// STORAGE_PROTOCOL_TYPE y tipos de datos
const PROTOCOL_ATA: u32 = 2;
const PROTOCOL_NVME: u32 = 3;
const ATA_DATA_LOG_PAGE: u32 = 2;
const NVME_DATA_LOG_PAGE: u32 = 2;
const NVME_LOG_HEALTH: u32 = 0x02;
const ATA_LOG_SCT_STATUS: u32 = 0xE0;
/// Tamaño de STORAGE_PROTOCOL_SPECIFIC_DATA.
const PSD: usize = 40;

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: handle válido, se cierra una sola vez.
        unsafe { CloseHandle(self.0) };
    }
}

fn open(path: &str) -> Option<Handle> {
    let w: Vec<u16> = OsStr::new(path).encode_wide().chain(Some(0)).collect();
    // SAFETY: acceso 0 (solo consultas); `w` termina en NUL.
    let h = unsafe {
        CreateFileW(w.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, ptr::null(), OPEN_EXISTING, 0, ptr::null_mut())
    };
    (h != INVALID_HANDLE_VALUE).then_some(Handle(h))
}

/// `DeviceIoControl` con búferes de bytes; devuelve los bytes escritos o `None` si falla.
fn ioctl(h: &Handle, code: u32, input: &[u8], out: &mut [u8]) -> Option<usize> {
    let mut returned = 0u32;
    // SAFETY: punteros y tamaños de búferes válidos durante la llamada.
    let ok = unsafe {
        DeviceIoControl(
            h.0,
            code,
            if input.is_empty() { ptr::null() } else { input.as_ptr().cast() },
            input.len() as u32,
            out.as_mut_ptr().cast(),
            out.len() as u32,
            &mut returned,
            ptr::null_mut(),
        )
    };
    (ok != 0).then_some(returned as usize)
}

fn put(buf: &mut [u8], at: usize, v: u32) {
    buf[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

/// STORAGE_PROPERTY_QUERY simple (PropertyStandardQuery, sin parámetros).
fn query(h: &Handle, property: u32, out: &mut [u8]) -> Option<usize> {
    let mut input = [0u8; 12];
    put(&mut input, 0, property);
    ioctl(h, IOCTL_STORAGE_QUERY_PROPERTY, &input, out)
}

/// Consulta específica del protocolo (NVMe o ATA) que devuelve 512 bytes.
fn protocol_page(h: &Handle, protocol: u32, data_type: u32, value: u32, sub_value: u32) -> Option<Vec<u8>> {
    const LEN: usize = 512;
    let mut buf = vec![0u8; 8 + PSD + LEN];
    put(&mut buf, 0, STORAGE_DEVICE_PROTOCOL_SPECIFIC_PROPERTY);
    // QueryType = PropertyStandardQuery (0) en el byte 4.
    put(&mut buf, 8, protocol);
    put(&mut buf, 12, data_type);
    put(&mut buf, 16, value);
    put(&mut buf, 20, sub_value);
    put(&mut buf, 24, PSD as u32); // ProtocolDataOffset (desde el inicio de esta estructura)
    put(&mut buf, 28, LEN as u32); // ProtocolDataLength
    let input = buf.clone();
    let n = ioctl(h, IOCTL_STORAGE_QUERY_PROPERTY, &input, &mut buf)?;
    // Respuesta: STORAGE_PROTOCOL_DATA_DESCRIPTOR = Version, Size + la estructura de arriba.
    let offset = 8 + u32_at(&buf, 8 + 16) as usize;
    let len = u32_at(&buf, 8 + 20) as usize;
    (len >= LEN && offset + LEN <= n.max(buf.len())).then(|| buf[offset..offset + LEN].to_vec())
}

fn ascii_at(b: &[u8], offset: u32) -> String {
    let o = offset as usize;
    if o == 0 || o >= b.len() {
        return String::new();
    }
    let end = b[o..].iter().position(|&c| c == 0).map_or(b.len(), |p| o + p);
    String::from_utf8_lossy(&b[o..end]).trim().to_string()
}

fn bus_name(bus: u32) -> &'static str {
    match bus {
        1 => "SCSI",
        2 => "ATAPI",
        3 => "ATA",
        7 => "USB",
        8 => "RAID",
        10 => "SAS",
        11 => "SATA",
        12 => "SD",
        13 => "MMC",
        14 | 15 => "Virtual",
        16 => "Espacios de almacenamiento",
        17 => "NVMe",
        _ => "Otro",
    }
}

/// Número de disco de cada unidad con letra.
fn volume_disks() -> Vec<(u32, String)> {
    volumes()
        .into_iter()
        .filter(|v| matches!(v.kind, DriveKind::Fixed | DriveKind::Removable))
        .filter_map(|v| {
            let letter = v.root.to_string_lossy().chars().next()?;
            let h = open(&format!(r"\\.\{letter}:"))?;
            let mut out = [0u8; 12];
            ioctl(&h, IOCTL_STORAGE_GET_DEVICE_NUMBER, &[], &mut out)?;
            Some((u32_at(&out, 4), format!("{letter}:")))
        })
        .collect()
}

pub(super) fn disks() -> Vec<DiskHealth> {
    let letters = volume_disks();
    (0..MAX_DISKS)
        .filter_map(|n| {
            let h = open(&format!(r"\\.\PhysicalDrive{n}"))?;
            let mut d = read_disk(&h, n);
            d.volumes = letters.iter().filter(|(disk, _)| *disk == n).map(|(_, l)| l.clone()).collect();
            d.volumes.sort();
            d.evaluate();
            Some(d)
        })
        .collect()
}

fn read_disk(h: &Handle, number: u32) -> DiskHealth {
    let mut d = DiskHealth::empty(number);

    let mut desc = vec![0u8; 1024];
    if let Some(n) = query(h, STORAGE_DEVICE_PROPERTY, &mut desc).filter(|&n| n >= 36) {
        let desc = &desc[..n];
        let vendor = ascii_at(desc, u32_at(desc, 12));
        let product = ascii_at(desc, u32_at(desc, 16));
        d.model =
            if vendor.is_empty() || product.starts_with(&vendor) { product } else { format!("{vendor} {product}") };
        d.firmware = ascii_at(desc, u32_at(desc, 20));
        d.bus = bus_name(u32_at(desc, 28)).to_string();
    }

    let mut seek = [0u8; 12];
    if query(h, STORAGE_DEVICE_SEEK_PENALTY_PROPERTY, &mut seek).is_some_and(|n| n >= 9) {
        d.media = if seek[8] != 0 { MediaKind::Hdd } else { MediaKind::Ssd };
    }

    // DISK_GEOMETRY (24 bytes) + DiskSize.
    let mut geo = [0u8; 256];
    if ioctl(h, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, &[], &mut geo).is_some_and(|n| n >= 32) {
        d.size = u64::from_le_bytes(geo[24..32].try_into().unwrap());
    }

    if d.bus == "NVMe" {
        if let Some(log) =
            protocol_page(h, PROTOCOL_NVME, NVME_DATA_LOG_PAGE, NVME_LOG_HEALTH, 0).and_then(|b| parse_nvme_log(&b))
        {
            d.temperature = (log.temperature != 0).then_some(log.temperature);
            d.power_on_hours = Some(log.power_on_hours);
            d.power_cycles = Some(log.power_cycles);
            d.nvme = Some(log);
        }
        return d;
    }

    // ATA: Windows devuelve la tabla SMART del disco junto con su predicción de fallo.
    let mut pf = vec![0u8; 4 + 512];
    if ioctl(h, IOCTL_STORAGE_PREDICT_FAILURE, &[], &mut pf).is_some_and(|n| n >= 4 + 362) {
        d.predict_failure = Some(u32_at(&pf, 0) != 0);
        d.attributes = parse_ata_attributes(&pf[4..]);
    }
    let attr = |id: u8| d.attributes.iter().find(|a| a.id == id).map(|a| a.raw);
    d.power_on_hours = attr(9).map(|r| r & 0xFFFF_FFFF);
    d.power_cycles = attr(12).map(|r| r & 0xFFFF_FFFF);
    d.temperature = attr(194).map(|r| (r & 0xFF) as i32);

    if let Some(sct) = protocol_page(h, PROTOCOL_ATA, ATA_DATA_LOG_PAGE, ATA_LOG_SCT_STATUS, 0) {
        let (now, max) = parse_sct_temperatures(&sct);
        d.temperature = now.or(d.temperature);
        d.temperature_max = max;
    }
    d
}
