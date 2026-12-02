import { useCallback, useEffect, useState } from "react";
import { api, isCancelled, type DiskHealth, type DiskInfo, type HomeSummary, type Settings } from "./api";
import { AboutView } from "./components/AboutView";
import { AnalyzeView } from "./components/AnalyzeView";
import { CleanupBanner } from "./components/CleanupBanner";
import { CleanupView } from "./components/CleanupView";
import { DiskCard } from "./components/DiskCard";
import { DuplicatesView } from "./components/DuplicatesView";
import { FoldersCard } from "./components/FoldersCard";
import { HealthView } from "./components/HealthView";
import { LargeFilesView } from "./components/LargeFilesView";
import { DEFAULT_SETTINGS, SettingsView } from "./components/SettingsView";
import { Sidebar, type Section } from "./components/Sidebar";
import { TitleBar } from "./components/TitleBar";
import { UsageCard } from "./components/UsageCard";
import { WelcomeBanner } from "./components/WelcomeBanner";

export function App() {
  const [section, setSection] = useState<Section>("inicio");
  // Las secciones visitadas siguen montadas (ocultas) para conservar sus resultados.
  const [visited, setVisited] = useState<Set<Section>>(() => new Set(["inicio"]));
  const [disk, setDisk] = useState<DiskInfo | null>(null);
  const [drives, setDrives] = useState<DiskInfo[]>([]);
  const [summary, setSummary] = useState<HomeSummary | null>(null);
  const [homeStale, setHomeStale] = useState(false);
  const [busy, setBusy] = useState(false);
  const [scannedFiles, setScannedFiles] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [settings, setSettings] = useState<Settings>(DEFAULT_SETTINGS);
  const [settingsError, setSettingsError] = useState<string | null>(null);
  const [health, setHealth] = useState<DiskHealth[] | null>(null);
  const [healthLoading, setHealthLoading] = useState(false);
  const [healthError, setHealthError] = useState<string | null>(null);

  // La lectura SMART tarda milisegundos: se repite al entrar en la sección.
  const readHealth = useCallback(() => {
    setHealthLoading(true);
    setHealthError(null);
    api
      .diskHealth()
      .then(
        (disks) => {
          // El disco del sistema primero; el resto, por número.
          const system = (d: DiskHealth) => (d.volumes.some((v) => v.toUpperCase() === "C:") ? 0 : 1);
          setHealth([...disks].sort((a, b) => system(a) - system(b) || a.number - b.number));
        },
        (e) => setHealthError(String(e)),
      )
      .finally(() => setHealthLoading(false));
  }, []);

  const go = useCallback(
    (s: Section) => {
      setSection(s);
      setVisited((prev) => (prev.has(s) ? prev : new Set(prev).add(s)));
      if (s === "salud") readHealth();
    },
    [readHealth],
  );

  const analyze = useCallback(async (refresh: boolean) => {
    setBusy(true);
    setError(null);
    const stop = await api.onScanProgress((p) => setScannedFiles(p.files)).catch(() => null);
    try {
      setSummary(await api.homeSummary(refresh));
      setDisk(await api.systemDisk());
    } catch (e) {
      if (!isCancelled(e)) setError(String(e));
    } finally {
      stop?.();
      setScannedFiles(null);
      setBusy(false);
    }
  }, []);

  const changeSettings = useCallback(
    (next: Settings) => {
      const prev = settings;
      setSettingsError(null);
      setSettings(next);
      api.setSettings(next).then(setSettings, (e) => {
        setSettings(prev);
        setSettingsError(String(e));
      });
    },
    [settings],
  );

  useEffect(() => {
    api.getSettings().then(setSettings, () => undefined);
    api.systemDisk().then(setDisk, (e) => setError(String(e)));
    api.listDrives().then(setDrives, () => setDrives([]));
    readHealth();
    void analyze(false);
  }, [analyze, readHealth]);

  // Tras borrar o limpiar desde otra sección, el inicio se recalcula al volver.
  const markChanged = useCallback(() => {
    setHomeStale(true);
    api.listDrives().then(setDrives, () => undefined);
  }, []);

  useEffect(() => {
    if (section === "inicio" && homeStale && !busy) {
      setHomeStale(false);
      void analyze(false);
    }
  }, [section, homeStale, busy, analyze]);

  const systemRoot = disk?.root ?? "C:\\";
  const systemLetter = systemRoot.slice(0, 2).toUpperCase();
  const systemHealth = health?.find((d) => d.volumes.includes(systemLetter)) ?? null;
  const view = (s: Section) => ({ className: "view", hidden: section !== s });

  return (
    <div className="app">
      <Sidebar section={section} onSelect={go} />
      <main className="main">
        <TitleBar />
        <div className="content">
          <div {...view("inicio")}>
            <WelcomeBanner />
            <DiskCard
              disk={disk}
              health={systemHealth?.level ?? null}
              busy={busy}
              scannedFiles={scannedFiles}
              onAnalyze={() => void analyze(true)}
              onHealth={() => go("salud")}
            />
            <div className="cards">
              <UsageCard summary={summary} />
              <FoldersCard folders={summary?.folders ?? null} onSeeAll={() => go("analizar")} />
            </div>
            <CleanupBanner reclaimable={summary?.reclaimable ?? null} onCleanup={() => go("limpieza")} />
          </div>
          {visited.has("analizar") && (
            <div {...view("analizar")}>
              <AnalyzeView drives={drives} systemRoot={systemRoot} onChanged={markChanged} />
            </div>
          )}
          {visited.has("grandes") && (
            <div {...view("grandes")}>
              <LargeFilesView drives={drives} systemRoot={systemRoot} onChanged={markChanged} />
            </div>
          )}
          {visited.has("duplicados") && (
            <div {...view("duplicados")}>
              <DuplicatesView
                drives={drives}
                defaultScope={settings.dupesScope}
                defaultMin={settings.dupesMin}
                onChanged={markChanged}
              />
            </div>
          )}
          {visited.has("salud") && (
            <div {...view("salud")}>
              <HealthView
                disks={health}
                loading={healthLoading}
                error={healthError}
                onRefresh={readHealth}
                onDismissError={() => setHealthError(null)}
              />
            </div>
          )}
          {visited.has("limpieza") && (
            <div {...view("limpieza")}>
              <CleanupView
                defaultToRecycle={settings.cleanToRecycle}
                defaultIncludeOpen={settings.cleanIncludeOpen}
                onChanged={markChanged}
              />
            </div>
          )}
          <div {...view("configuracion")}>
            <SettingsView
              settings={settings}
              drives={drives}
              error={settingsError}
              onChange={changeSettings}
              onDismissError={() => setSettingsError(null)}
            />
          </div>
          {visited.has("acerca") && (
            <div {...view("acerca")}>
              <AboutView />
            </div>
          )}
        </div>
        {error && section === "inicio" && (
          <div className="toast" role="alert">
            No se pudo analizar el disco: {error}
            <button type="button" onClick={() => setError(null)}>
              Cerrar
            </button>
          </div>
        )}
      </main>
    </div>
  );
}
