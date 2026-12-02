import { useState, type CSSProperties } from "react";
import type { DiskHealth, HealthLevel } from "../api";
import { formatCount, formatSize } from "../format";
import { Icon, type IconName } from "./Icon";
import { Alert, PageHeader } from "./ui";

export const LEVEL_LABEL: Record<HealthLevel, string> = {
  Good: "Bien",
  Caution: "Atención",
  Bad: "Mal",
  Unknown: "Sin datos",
};

/** Insignia del estado (también la usa la tarjeta del disco de Inicio). */
export function HealthBadge({ level, prefix }: { level: HealthLevel; prefix?: string }) {
  return (
    <span className={`health-badge ${level.toLowerCase()}`}>
      <span className="dot" aria-hidden="true" />
      {prefix}
      {LEVEL_LABEL[level]}
    </span>
  );
}

/** Horas encendido en algo que se entienda: «≈ 2 años». */
function hoursHint(h: number): string {
  const days = h / 24;
  if (days < 2) return "";
  if (days < 60) return `≈ ${Math.round(days)} días`;
  const months = days / 30.44;
  if (months < 24) return `≈ ${Math.round(months)} meses`;
  const years = (days / 365.25).toFixed(1).replace(/\.0$/, "").replace(".", ",");
  return `≈ ${years} años`;
}

interface Stat {
  icon: IconName;
  label: string;
  value: string;
  hint?: string;
  /** 0–1: barra bajo el valor (vida restante). */
  meter?: number;
  warn?: boolean;
}

function stats(d: DiskHealth): Stat[] {
  const out: Stat[] = [];
  if (d.temperature !== null) {
    const hot = d.temperature >= (d.media === "Hdd" ? 55 : 70);
    out.push({
      icon: "thermo",
      label: "Temperatura",
      value: `${d.temperature} °C`,
      hint: d.temperatureMax !== null ? `Máx. ${d.temperatureMax} °C` : undefined,
      warn: hot,
    });
  }
  const n = d.nvme;
  if (n) {
    const left = Math.max(0, 100 - n.percentageUsed);
    out.push({ icon: "gauge", label: "Vida restante", value: `${left} %`, meter: left / 100, warn: n.percentageUsed >= 90 });
    out.push({
      icon: "layers",
      label: "Reserva",
      value: `${n.availableSpare} %`,
      hint: `Mínimo ${n.spareThreshold} %`,
      warn: n.availableSpare < n.spareThreshold + 10,
    });
    out.push({ icon: "write", label: "Datos escritos", value: formatSize(n.bytesWritten), hint: `Leídos ${formatSize(n.bytesRead)}` });
  } else {
    const attr = (id: number) => d.attributes.find((a) => a.id === id);
    for (const [id, label] of [
      [5, "Sectores reasignados"],
      [197, "Sectores pendientes"],
    ] as const) {
      const a = attr(id);
      if (a) {
        const bad = Number(a.raw % 2 ** 32) > 0;
        out.push({ icon: bad ? "warning" : "check", label, value: a.display, warn: bad });
      }
    }
    if (d.predictFailure !== null) {
      out.push({
        icon: d.predictFailure ? "warning" : "pulse",
        label: "Predicción de fallo",
        value: d.predictFailure ? "Prevé un fallo" : "Ninguna",
        hint: "Según el propio disco",
        warn: d.predictFailure,
      });
    }
  }
  if (d.powerOnHours !== null) {
    const hint = [hoursHint(d.powerOnHours), d.powerCycles !== null ? `${formatCount(d.powerCycles)} encendidos` : ""];
    out.push({
      icon: "clock",
      label: "Encendido",
      value: `${formatCount(d.powerOnHours)} h`,
      hint: hint.filter(Boolean).join(" · "),
    });
  } else if (d.powerCycles !== null) {
    out.push({ icon: "power", label: "Encendidos", value: formatCount(d.powerCycles) });
  }
  return out;
}

function Details({ d }: { d: DiskHealth }) {
  const n = d.nvme;
  if (n) {
    const rows: [string, string][] = [
      ["Aviso crítico", n.criticalWarning === 0 ? "Ninguno" : `0x${n.criticalWarning.toString(16).toUpperCase().padStart(2, "0")}`],
      ["Temperatura", `${n.temperature} °C`],
      ["Reserva disponible", `${n.availableSpare} % (mínimo ${n.spareThreshold} %)`],
      ["Vida usada", `${n.percentageUsed} %`],
      ["Datos leídos", formatSize(n.bytesRead)],
      ["Datos escritos", formatSize(n.bytesWritten)],
      ["Horas encendido", formatCount(n.powerOnHours)],
      ["Encendidos", formatCount(n.powerCycles)],
      ["Apagados inesperados", formatCount(n.unsafeShutdowns)],
      ["Errores de datos", formatCount(n.mediaErrors)],
      ["Entradas del registro de errores", formatCount(n.errorLogEntries)],
      ["Minutos a temperatura de aviso", formatCount(n.warningTempMinutes)],
      ["Minutos a temperatura crítica", formatCount(n.criticalTempMinutes)],
    ];
    return (
      <div className="smart-table nvme">
        {rows.map(([k, v]) => (
          <div key={k} className="smart-row">
            <span>{k}</span>
            <span className="num strong">{v}</span>
          </div>
        ))}
      </div>
    );
  }
  return (
    <div className="smart-table">
      <div className="smart-row head" aria-hidden="true">
        <span>ID</span>
        <span>Atributo</span>
        <span className="num">Valor</span>
        <span className="num">Peor</span>
        <span className="num">Bruto</span>
      </div>
      {d.attributes.map((a) => (
        <div key={a.id} className="smart-row">
          <span className="muted mono">{a.id.toString(16).toUpperCase().padStart(2, "0")}</span>
          <span className="ellipsis">{a.name}</span>
          <span className="num">{a.value}</span>
          <span className="num muted">{a.worst}</span>
          <span className="num strong">{a.display}</span>
        </div>
      ))}
    </div>
  );
}

function DiskCard({ d, index }: { d: DiskHealth; index: number }) {
  const [open, setOpen] = useState(false);
  const kind = d.media === "Ssd" ? "SSD" : d.media === "Hdd" ? "HDD" : null;
  const facts = [d.bus, kind, d.size > 0 ? formatSize(d.size) : null].filter(Boolean).join(" · ");
  const items = stats(d);
  const hasDetail = d.nvme !== null || d.attributes.length > 0;
  return (
    <section
      className={`card health-card rise level-${d.level.toLowerCase()}`}
      style={{ animationDelay: `${index * 70}ms` } as CSSProperties}
      aria-label={d.model}
    >
      <header className="health-head">
        <span className="health-icon">
          <Icon name="drive" />
        </span>
        <div className="health-title">
          <h2 className="card-title">{d.model || `Disco ${d.number}`}</h2>
          <p>
            {facts}
            {d.volumes.length > 0 && <span className="health-volumes">{d.volumes.join(" ")}</span>}
          </p>
        </div>
        <HealthBadge level={d.level} />
      </header>

      {d.reasons.length > 0 && (
        <ul className={`health-reasons ${d.level === "Bad" ? "bad" : ""}`}>
          {d.reasons.map((r) => (
            <li key={r}>
              <Icon name="warning" />
              {r}
            </li>
          ))}
          {d.level === "Bad" && <li className="strong">Haz una copia de seguridad de lo importante cuanto antes.</li>}
        </ul>
      )}

      {d.level === "Unknown" ? (
        <p className="health-unknown">Este disco no informa de su salud. Suele pasar con discos USB, RAID o virtuales.</p>
      ) : (
        <div className="health-stats">
          {items.map((s) => (
            <div key={s.label} className={s.warn ? "health-stat warn" : "health-stat"}>
              <span className="stat-icon">
                <Icon name={s.icon} />
              </span>
              <div>
                <span className="stat-label">{s.label}</span>
                <strong className="stat-value">{s.value}</strong>
                {s.meter !== undefined && (
                  <span className="stat-meter">
                    <span style={{ width: `${Math.round(s.meter * 100)}%` }} />
                  </span>
                )}
                {s.hint && <span className="stat-hint">{s.hint}</span>}
              </div>
            </div>
          ))}
        </div>
      )}

      {hasDetail && (
        <>
          <button type="button" className="link health-toggle" aria-expanded={open} onClick={() => setOpen((o) => !o)}>
            <Icon name="chevron" />
            {open ? "Ocultar detalles" : d.nvme ? "Ver el registro de salud NVMe" : `Ver los ${d.attributes.length} atributos SMART`}
          </button>
          {open && <Details d={d} />}
        </>
      )}
    </section>
  );
}

interface Props {
  disks: DiskHealth[] | null;
  loading: boolean;
  error: string | null;
  onRefresh: () => void;
  onDismissError: () => void;
}

/** Sección «Salud del disco»: estado SMART de cada disco físico. */
export function HealthView({ disks, loading, error, onRefresh, onDismissError }: Props) {
  return (
    <section className="page rise" aria-label="Salud del disco">
      <PageHeader title="Salud del disco" subtitle="Estado SMART de tus discos: temperatura, desgaste y sectores dañados.">
        <button type="button" className="btn btn-primary btn-sm" disabled={loading} onClick={onRefresh}>
          {loading ? <span className="spinner" aria-hidden="true" /> : <Icon name="refresh" />} Volver a leer
        </button>
      </PageHeader>
      {error && (
        <Alert tone="error" onClose={onDismissError}>
          No se pudo leer la salud de los discos: {error}
        </Alert>
      )}
      <div className="health-list">
        {disks?.map((d, i) => <DiskCard key={`${d.number}-${d.model}`} d={d} index={i} />)}
        {disks && disks.length === 0 && <p className="health-unknown">No se encontró ningún disco.</p>}
      </div>
    </section>
  );
}
