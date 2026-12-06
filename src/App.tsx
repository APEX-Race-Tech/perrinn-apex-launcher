import { useCallback, useEffect, useId, useRef, useState, type ReactNode } from "react";
import {
  api, toUi, type BuildCheck, type GameUpdate, type LauncherState, type LauncherUpdate, type Phase, type Resolution,
  type Status, type UiSettings,
} from "./api";
import "./styles.css";

const COMMON_SIZES: Resolution[] = [
  { width: 3840, height: 2160 }, { width: 3440, height: 1440 }, { width: 2560, height: 1440 },
  { width: 2560, height: 1080 }, { width: 1920, height: 1080 }, { width: 1600, height: 900 },
  { width: 1280, height: 720 },
];

const PHASES: { id: Phase; label: string }[] = [
  { id: "importing", label: "Import" },
  { id: "compiling", label: "Scripts" },
  { id: "building", label: "Scenes" },
  { id: "shaders", label: "Shaders" },
  { id: "packaging", label: "Package" },
];
const PHASE_ORDER: Phase[] = ["starting", "importing", "compiling", "building", "shaders", "packaging", "done"];

function clock(secs: number) {
  const h = Math.floor(secs / 3600), m = Math.floor((secs % 3600) / 60), s = secs % 60;
  const mm = String(m).padStart(h ? 2 : 1, "0"), ss = String(s).padStart(2, "0");
  return h ? `${h}:${mm}:${ss}` : `${mm}:${ss}`;
}

function ago(epochSecs: number) {
  const mins = Math.max(0, Math.round((Date.now() / 1000 - epochSecs) / 60));
  if (mins < 1) return "just now";
  if (mins < 60) return `${mins} min ago`;
  const hours = Math.round(mins / 60);
  if (hours < 48) return `${hours} h ago`;
  return `${Math.round(hours / 24)} days ago`;
}

export default function App() {
  const [state, setState] = useState<LauncherState | null>(null);
  const [status, setStatus] = useState<Status | null>(null);
  const [check, setCheck] = useState<BuildCheck | null>(null);
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const fail = (e: unknown) => setError(typeof e === "string" ? e : e instanceof Error ? e.message : String(e));

  useEffect(() => { api.getState().then(setState).catch(fail); }, []);

  // Updates: checked once on start, applied only when the driver says so.
  const [gameUpdate, setGameUpdate] = useState<GameUpdate | null>(null);
  const [launcherUpdate, setLauncherUpdate] = useState<LauncherUpdate | null>(null);
  const [updating, setUpdating] = useState<"game" | "launcher" | null>(null);
  const [updateNote, setUpdateNote] = useState<string | null>(null);
  const projectDir = state?.settings.projectDir ?? null;
  useEffect(() => {
    api.checkLauncherUpdate().then(setLauncherUpdate).catch(() => {});
  }, []);
  useEffect(() => {
    if (!projectDir) { setGameUpdate(null); return; }
    api.checkGameUpdate().then(setGameUpdate).catch(() => setGameUpdate(null));
  }, [projectDir]);

  useEffect(() => {
    let alive = true;
    const tick = () => api.status().then((s) => alive && setStatus(s)).catch(() => {});
    tick();
    const id = window.setInterval(tick, 800);
    return () => { alive = false; window.clearInterval(id); };
  }, []);

  // Reload settings after a first download, which sets the project folder.
  const wasDownloading = useRef(false);
  useEffect(() => {
    const running = !!status?.download.running;
    if (wasDownloading.current && !running) api.getState().then(setState).catch(fail);
    wasDownloading.current = running;
  }, [status?.download.running]);

  const isProject = state?.settings.source === "project";
  const projectReady = !!state?.project?.info;

  const runCheck = useCallback(() => {
    if (!isProject || !projectReady) { setCheck(null); return; }
    setChecking(true);
    api.checkBuild().then(setCheck).catch((e) => { setCheck(null); fail(e); }).finally(() => setChecking(false));
  }, [isProject, projectReady]);

  useEffect(() => { runCheck(); }, [runCheck, state?.settings.track]);

  // Re-check after a build ends, so "Up to date" shows straight away.
  const wasBuilding = useRef(false);
  useEffect(() => {
    const running = !!status?.build.running;
    if (wasBuilding.current && !running) runCheck();
    wasBuilding.current = running;
  }, [status?.build.running, runCheck]);

  const update = (patch: Partial<UiSettings>) => {
    if (!state) return;
    const ui = { ...toUi(state.settings), ...patch };
    setState({ ...state, settings: { ...state.settings, ...patch } });
    api.saveSettings(ui).then((s) => { setState(s); setError(null); }).catch(fail);
  };

  const choose = (which: "player" | "project") => {
    setError(null);
    (which === "player" ? api.choosePlayer() : api.chooseProject()).then(setState).catch(fail);
  };

  const [checkingGame, setCheckingGame] = useState(false);
  const checkGameNow = () => {
    setError(null);
    setCheckingGame(true);
    api.checkGameUpdate()
      .then((u) => {
        setGameUpdate(u);
        if (u.behind === 0 && !u.blocked) setUpdateNote("The game is up to date.");
      })
      .catch(fail)
      .finally(() => setCheckingGame(false));
  };

  const applyGameUpdate = () => {
    setError(null);
    setUpdating("game");
    api.applyGameUpdate()
      .then((n) => {
        setGameUpdate(null);
        setUpdateNote(`Game updated with ${n} new ${n === 1 ? "change" : "changes"}. The next drive rebuilds it.`);
        runCheck();
      })
      .catch(fail)
      .finally(() => setUpdating(null));
  };

  const installLauncherUpdate = () => {
    setError(null);
    setUpdating("launcher");
    api.installLauncherUpdate().catch(fail).finally(() => setUpdating(null));
  };

  const downloadGame = () => {
    setError(null);
    api.downloadGame(false).catch(fail);
  };

  const drive = (rebuild: boolean) => {
    setError(null);
    setBusy(true);
    api.drive(rebuild).catch(fail).finally(() => setBusy(false));
  };

  if (!state) {
    return <div className="loading" role="status">{error ?? "Loading…"}</div>;
  }

  const s = state.settings;
  const gameRunning = !!status?.game.running;
  const building = !!status?.build.running;
  const player = state.player?.info ?? null;
  const project = state.project?.info ?? null;

  const availableTracks = isProject
    ? project?.tracks ?? []
    : player?.track ? [player.track] : [];

  const sourceReady = isProject ? projectReady : !!player;
  const blocker = !sourceReady
    ? isProject ? "Choose the Unity project to drive." : "Choose the game file to drive."
    : isProject && state.project?.openInEditor && check?.needsBuild
      ? "Close the Unity Editor for this project first. It must be closed to rebuild."
      : null;

  const driveLabel = building ? "Building…" : gameRunning ? "Game running" : isProject && check?.needsBuild ? "Build and drive" : "Drive";
  const canDrive = !blocker && !building && !gameRunning && !busy && !checking;

  const monitor = state.monitors.find((m) => m.number === s.monitor) ?? state.monitors[0];
  const sizes = COMMON_SIZES.filter((r) => monitor && r.width <= monitor.width && r.height <= monitor.height
    && !(r.width === monitor.width && r.height === monitor.height));

  return (
    <div className="app">
      <header className="top">
        <div className="brand">
          <span className="brand-mark">PERRINN APEX</span>
          <span className="brand-sub">Launcher for PERRINN 424</span>
        </div>
        <SourceSwitch value={s.source} onChange={(source) => update({ source })} disabled={building} />
      </header>

      <main className="layout">
        <section className="drive-panel" aria-labelledby="track-heading">
          <UpdateBanners
            launcher={launcherUpdate}
            game={gameUpdate}
            note={updateNote}
            updating={updating}
            locked={building || gameRunning || !!status?.download.running}
            onInstallLauncher={installLauncherUpdate}
            onApplyGame={applyGameUpdate}
            onDismissLauncher={() => setLauncherUpdate(null)}
            onDismissGame={() => setGameUpdate(null)}
            onDismissNote={() => setUpdateNote(null)}
          />
          {sourceReady && (
            <>
          <h2 id="track-heading" className="eyebrow">Track</h2>
          <TrackPicker
            tracks={state.tracks}
            available={availableTracks}
            selected={s.track}
            disabled={building || gameRunning}
            fixedBuild={!isProject}
            onSelect={(track) => update({ track })}
          />
            </>
          )}

          {!sourceReady ? (
            <div className="setup">
              <p className="setup-title">{isProject ? "Choose the PERRINN 424 Unity project" : "Choose the PERRINN 424 game"}</p>
              <p className="note">
                {isProject
                  ? "The launcher builds the game from the project when it changed, then starts it."
                  : "Pick Project 424.exe in the folder of a built game. Settings here apply every time you drive."}
              </p>
              {isProject && status?.download.running ? (
                <p className="note" role="status" aria-live="polite">Downloading the game… {status.download.progress}</p>
              ) : (
                <div className="setup-actions">
                  {isProject && (
                    <button type="button" className="primary" onClick={downloadGame}>Download the game</button>
                  )}
                  <button
                    type="button"
                    className={isProject ? "secondary" : "primary"}
                    onClick={() => choose(isProject ? "project" : "player")}
                  >
                    {isProject ? "Use a folder I have" : "Choose game file"}
                  </button>
                </div>
              )}
              {isProject && !status?.download.running && (
                <p className="note">
                  Download gets the project from GitHub ({s.gameRepo.url.replace("https://github.com/", "").replace(/\.git$/, "")},
                  branch {s.gameRepo.branch}) with Git. It is several GB. Updates are offered each time the launcher starts.
                </p>
              )}
              {status?.download.message && !status.download.running && (
                <p className={status.download.ok ? "note" : "note warn"}>{status.download.message}</p>
              )}
              {state.project?.error && isProject && <p className="note warn">{state.project.error}</p>}
              {state.player?.error && !isProject && <p className="note warn">{state.player.error}</p>}
            </div>
          ) : (
          <div className="drive-block">
            <button
              type="button"
              className="drive-button"
              onClick={() => drive(false)}
              disabled={!canDrive}
              aria-describedby="drive-summary drive-blocker"
            >
              {driveLabel}
            </button>
            <p id="drive-summary" className="summary">
              {state.summary} · {s.quality === "high" ? "High graphics" : "Performance graphics"} · Live Link {s.liveLink ? "on" : "off"}
              {s.displayTarget === "auto" ? " · VR if connected" : ""}
            </p>
            {blocker && <p id="drive-blocker" className="note">{blocker}</p>}
          </div>
          )}

          {isProject && projectReady && (
            <BuildPanel
              check={check}
              checking={checking}
              status={status}
              trackName={state.tracks.find((t) => t.id === s.track)?.name ?? s.track}
              canRebuild={!building && !gameRunning && !state.project?.openInEditor}
              onRebuild={() => drive(true)}
              onCancel={() => api.cancelBuild().catch(fail)}
              onOpenLog={() => api.openBuildLog().catch(fail)}
            />
          )}

          {error && (
            <div className="alert" role="alert">
              <span>{error}</span>
              <button type="button" className="link" onClick={() => setError(null)}>Dismiss</button>
            </div>
          )}
        </section>

        <section className="settings-panel" aria-label="Settings">
          <Group title={isProject ? "Unity project" : "Game"}>
            {isProject ? (
              <PathRow
                label="Project folder"
                path={s.projectDir}
                error={state.project?.error ?? null}
                detail={project ? `Unity ${project.unityVersion}${state.project?.editor ? "" : " (not installed)"}` : null}
                onBrowse={() => choose("project")}
                disabled={building}
              />
            ) : (
              <PathRow
                label="Game file"
                path={s.playerExe}
                error={state.player?.error ?? null}
                detail={player ? (player.track ? `Starts on ${state.tracks.find((t) => t.id === player.track)?.name ?? player.track}` : `${player.product} by ${player.company}`) : null}
                onBrowse={() => choose("player")}
                disabled={gameRunning}
              />
            )}
            {isProject && project && (
              <p className="note">
                Updates from {s.gameRepo.url.replace("https://github.com/", "").replace(/\.git$/, "")}, branch {s.gameRepo.branch}.{" "}
                <button type="button" className="link" disabled={checkingGame || building} onClick={checkGameNow}>
                  {checkingGame ? "Checking…" : "Check now"}
                </button>
              </p>
            )}
            {isProject && state.project?.info && !state.project.editor && (
              <p className="note warn">Unity {project?.unityVersion} was not found. Install it with Unity Hub.</p>
            )}
          </Group>

          <Group title="RACE Insight">
            <Toggle
              label="Live Link"
              hint="Sends telemetry to RACE Insight while you drive."
              checked={s.liveLink}
              onChange={(liveLink) => update({ liveLink })}
            />
            <Toggle
              label="Start RACE Insight to record sessions"
              hint={state.raceInsight
                ? "Opens RACE Insight minimized to the tray when the launcher starts."
                : "RACE Insight is not installed."}
              checked={state.raceInsight && (s.recordWithRaceInsight ?? true)}
              disabled={!state.raceInsight}
              onChange={(recordWithRaceInsight) => update({ recordWithRaceInsight })}
            />
            {!state.raceInsight && (
              <p className="note">
                <button type="button" className="link" onClick={() => api.openRaceInsightPage().catch(fail)}>
                  Get RACE Insight at apexracetech.in
                </button>
              </p>
            )}
            {state.raceInsight && state.raceInsightNote && <p className="note">{state.raceInsightNote}</p>}
          </Group>

          <Group title="Display">
            <Field label="Monitor">
              {(id) => (
                <select id={id} value={s.monitor} onChange={(e) => update({ monitor: Number(e.target.value), resolution: null })}>
                  {state.monitors.map((m) => (
                    <option key={m.number} value={m.number}>
                      {m.number}: {m.width} × {m.height}{m.primary ? " (main)" : ""}
                    </option>
                  ))}
                </select>
              )}
            </Field>
            <Field label="Resolution">
              {(id) => (
                <select
                  id={id}
                  value={s.resolution ? `${s.resolution.width}x${s.resolution.height}` : "native"}
                  onChange={(e) => {
                    const v = e.target.value;
                    if (v === "native") return update({ resolution: null });
                    const [width, height] = v.split("x").map(Number);
                    update({ resolution: { width, height } });
                  }}
                >
                  <option value="native">Monitor resolution{monitor ? ` (${monitor.width} × ${monitor.height})` : ""}</option>
                  {sizes.map((r) => (
                    <option key={`${r.width}x${r.height}`} value={`${r.width}x${r.height}`}>{r.width} × {r.height}</option>
                  ))}
                </select>
              )}
            </Field>
            <Choice
              legend="Window"
              value={s.windowMode}
              onChange={(windowMode) => update({ windowMode })}
              options={[
                { value: "borderless", label: "Full screen (borderless)", hint: "Recommended. RACE Insight can record it as video." },
                { value: "exclusive", label: "Exclusive full screen", hint: "Video recording may show black frames. Some laptops use borderless instead." },
                { value: "windowed", label: "Window", hint: "With a title bar. Good for testing." },
              ]}
            />
            <Toggle
              label="Use VR headset if connected"
              hint="Off: always drive on the monitor."
              checked={s.displayTarget === "auto"}
              onChange={(on) => update({ displayTarget: on ? "auto" : "monitor" })}
            />
          </Group>

          <Group title="Graphics">
            <Choice
              legend="Quality"
              value={s.quality}
              onChange={(quality) => update({ quality })}
              options={[
                { value: "high", label: "High", hint: "V-Sync on, 8x anti-aliasing, shadows to 400 m." },
                { value: "performance", label: "Performance", hint: "V-Sync off, 4x anti-aliasing, shadows to 150 m." },
              ]}
            />
          </Group>
        </section>
      </main>

      <footer className="statusbar">
        <span className={`dot ${gameRunning ? "on" : ""}`} aria-hidden="true" />
        <span role="status" aria-live="polite" className="status-text">
          {gameRunning
            ? `Game running · ${clock(status?.game.runningSecs ?? 0)}`
            : status?.game.lastExit ?? "Game not running"}
        </span>
        <span className="spacer" />
        <button type="button" className="ghost" onClick={() => api.openLogs().catch(fail)}>Open game logs</button>
        {state.raceInsight && (
          <button type="button" className="ghost" onClick={() => api.openRaceInsight().catch(fail)}>Open RACE Insight</button>
        )}
      </footer>
    </div>
  );
}

function SourceSwitch({ value, onChange, disabled }: { value: "player" | "project"; onChange: (v: "player" | "project") => void; disabled: boolean }) {
  return (
    <div className="segmented" role="radiogroup" aria-label="Game source">
      {([["player", "Built game"], ["project", "Unity project"]] as const).map(([v, label]) => (
        <button
          key={v}
          type="button"
          role="radio"
          aria-checked={value === v}
          className={value === v ? "active" : ""}
          disabled={disabled}
          onClick={() => onChange(v)}
          onKeyDown={(e) => {
            if (e.key === "ArrowRight" || e.key === "ArrowLeft") { e.preventDefault(); onChange(v === "player" ? "project" : "player"); }
          }}
          tabIndex={value === v ? 0 : -1}
        >
          {label}
        </button>
      ))}
    </div>
  );
}

function TrackPicker({ tracks, available, selected, disabled, fixedBuild, onSelect }: {
  tracks: LauncherState["tracks"]; available: string[]; selected: string; disabled: boolean; fixedBuild: boolean;
  onSelect: (id: string) => void;
}) {
  const visible = fixedBuild ? tracks.filter((t) => available.includes(t.id)) : tracks;
  const refs = useRef<(HTMLButtonElement | null)[]>([]);
  if (visible.length === 0) {
    return <p className="track-empty">{fixedBuild ? "The track is chosen when the game is built. Choose the game file to see it." : "No tracks found in this project."}</p>;
  }
  const enabled = visible.filter((t) => available.includes(t.id));
  const move = (from: string, step: number) => {
    const i = enabled.findIndex((t) => t.id === from);
    const next = enabled[(i + step + enabled.length) % enabled.length];
    if (next) { onSelect(next.id); refs.current[visible.indexOf(next)]?.focus(); }
  };
  return (
    <div className="tracks" role="radiogroup" aria-label="Track">
      {visible.map((t, i) => {
        const ok = available.includes(t.id);
        const checked = selected === t.id && ok;
        return (
          <button
            key={t.id}
            ref={(el) => { refs.current[i] = el; }}
            type="button"
            role="radio"
            aria-checked={checked}
            aria-label={`${t.name}${ok ? "" : ", not in this project"}`}
            aria-disabled={!ok || disabled}
            tabIndex={checked || (!enabled.some((e) => e.id === selected) && t.id === enabled[0]?.id) ? 0 : -1}
            className={`track ${checked ? "selected" : ""} ${ok ? "" : "missing"}`}
            onClick={() => ok && !disabled && onSelect(t.id)}
            onKeyDown={(e) => {
              if (disabled) return;
              if (e.key === "ArrowDown" || e.key === "ArrowRight") { e.preventDefault(); move(t.id, 1); }
              if (e.key === "ArrowUp" || e.key === "ArrowLeft") { e.preventDefault(); move(t.id, -1); }
            }}
          >
            <span className="track-name">{t.name}</span>
            <span className="track-meta">{fixedBuild ? "In this game" : ok ? "In project" : "Not in this project"}</span>
          </button>
        );
      })}
      {fixedBuild && <p className="track-hint">A built game starts on one track. Switch to Unity project to build other tracks.</p>}
    </div>
  );
}

function BuildPanel({ check, checking, status, trackName, canRebuild, onRebuild, onCancel, onOpenLog }: {
  check: BuildCheck | null; checking: boolean; status: Status | null; trackName: string; canRebuild: boolean;
  onRebuild: () => void; onCancel: () => void; onOpenLog: () => void;
}) {
  const b = status?.build;
  const [showLog, setShowLog] = useState(false);
  const logRef = useRef<HTMLPreElement>(null);
  useEffect(() => { if (logRef.current) logRef.current.scrollTop = logRef.current.scrollHeight; }, [b?.lines.length, showLog]);

  const running = !!b?.running;
  const finished = !running && b?.ok !== null && b?.ok !== undefined;
  // "Starting" shows as the first step, so a step is always marked while Unity runs.
  const at = b ? Math.max(PHASE_ORDER.indexOf(b.phase), running ? 1 : -1) : -1;

  let line: string;
  if (checking) line = "Checking the project for changes…";
  else if (!check) line = "";
  else if (check.need.kind === "upToDate") line = `${trackName} build is up to date. Built ${ago(check.need.builtAt)}.`;
  else if (check.need.kind === "noBuild") line = `${trackName} has not been built yet. The first build can take 30 minutes or more.`;
  else if (check.need.kind === "changed") line = "The project changed since the last build. Drive will rebuild it first.";
  else line = `The last build used Unity ${check.need.builtWith}. Drive will rebuild it first.`;

  return (
    <div className="build" aria-labelledby="build-heading">
      <div className="build-head">
        <h2 id="build-heading" className="eyebrow">Build</h2>
        {running ? (
          <button type="button" className="ghost" onClick={onCancel}>Stop build</button>
        ) : (
          <button type="button" className="ghost" onClick={onRebuild} disabled={!canRebuild}>Rebuild now</button>
        )}
      </div>

      {!running && !finished && <p className="build-line">{line}</p>}

      {(running || finished) && b && (
        <>
          <ol className="phases" aria-label="Build steps">
            {PHASES.map((p) => {
              const idx = PHASE_ORDER.indexOf(p.id);
              const state = b.phase === "failed" ? (idx <= Math.max(at, 0) ? "done" : "") : idx < at ? "done" : idx === at ? "current" : "";
              return (
                <li key={p.id} className={state} aria-current={state === "current" ? "step" : undefined}>{p.label}</li>
              );
            })}
          </ol>
          <p className="build-line" role="status" aria-live="polite">
            {running ? `Building ${trackName} · ${clock(b.elapsedSecs)}` : b.ok ? `${b.message ?? ""} Took ${clock(b.elapsedSecs)}.` : ""}
            {running && " · The game starts when the build is done."}
          </p>
          {b.ok === false && <p className="note warn">{b.message} Stopped after {clock(b.elapsedSecs)}.</p>}
        </>
      )}

      {b && b.lines.length > 0 && (
        <div className="log-tools">
          <button type="button" className="link" aria-expanded={showLog} onClick={() => setShowLog(!showLog)}>
            {showLog ? "Hide build log" : "Show build log"}
          </button>
          <button type="button" className="link" onClick={onOpenLog}>Open log folder</button>
        </div>
      )}
      {showLog && b && (
        <pre ref={logRef} className="log" tabIndex={0} aria-label="Build log">{b.lines.slice(-120).join("\n")}</pre>
      )}
    </div>
  );
}

function Group({ title, children }: { title: string; children: ReactNode }) {
  const id = useId();
  return (
    <section className="group" aria-labelledby={id}>
      <h2 id={id} className="eyebrow">{title}</h2>
      {children}
    </section>
  );
}

function Field({ label, children }: { label: string; children: (id: string) => ReactNode }) {
  const id = useId();
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      {children(id)}
    </div>
  );
}

function PathRow({ label, path, error, detail, onBrowse, disabled }: {
  label: string; path: string | null; error: string | null; detail: string | null; onBrowse: () => void; disabled: boolean;
}) {
  return (
    <div className="path-row">
      <div className="path-text">
        <span className="label">{label}</span>
        <span className="path" title={path ?? undefined}>{path ?? "Not chosen"}</span>
        {error ? <span className="note warn">{error}</span> : detail ? <span className="note">{detail}</span> : null}
      </div>
      <button type="button" className="secondary" onClick={onBrowse} disabled={disabled}>Browse…</button>
    </div>
  );
}

function Choice<T extends string>({ legend, value, options, onChange }: {
  legend: string; value: T; options: { value: T; label: string; hint: string }[]; onChange: (v: T) => void;
}) {
  const name = useId();
  return (
    <fieldset className="choice">
      <legend>{legend}</legend>
      {options.map((o) => (
        <label key={o.value} className={`option ${value === o.value ? "checked" : ""}`}>
          <input
            type="radio" name={name} value={o.value} checked={value === o.value} onChange={() => onChange(o.value)}
            aria-labelledby={`${name}-${o.value}`} aria-describedby={`${name}-${o.value}-hint`}
          />
          <span className="option-text">
            <span className="option-label" id={`${name}-${o.value}`}>{o.label}</span>
            <span className="option-hint" id={`${name}-${o.value}-hint`}>{o.hint}</span>
          </span>
        </label>
      ))}
    </fieldset>
  );
}

function Toggle({ label, hint, checked, onChange, disabled = false }: {
  label: string; hint: string; checked: boolean; onChange: (v: boolean) => void; disabled?: boolean;
}) {
  const id = useId();
  return (
    <div className="toggle-row">
      <span className="option-text">
        <label htmlFor={id} className="option-label">{label}</label>
        <span className="option-hint" id={`${id}-hint`}>{hint}</span>
      </span>
      <button
        id={id}
        type="button"
        role="switch"
        aria-checked={checked}
        aria-describedby={`${id}-hint`}
        className={`switch ${checked ? "on" : ""}`}
        disabled={disabled}
        onClick={() => onChange(!checked)}
      >
        <span className="knob" />
        <span className="switch-text">{checked ? "On" : "Off"}</span>
      </button>
    </div>
  );
}

function UpdateBanners({
  launcher, game, note, updating, locked, onInstallLauncher, onApplyGame, onDismissLauncher, onDismissGame, onDismissNote,
}: {
  launcher: LauncherUpdate | null; game: GameUpdate | null; note: string | null; updating: "game" | "launcher" | null;
  locked: boolean; onInstallLauncher: () => void; onApplyGame: () => void;
  onDismissLauncher: () => void; onDismissGame: () => void; onDismissNote: () => void;
}) {
  const showGame = !!game && (game.behind > 0 || !!game.blocked);
  if (!launcher && !showGame && !note) return null;
  return (
    <div className="updates">
      {launcher && (
        <div className="update" role="region" aria-label="Launcher update">
          <div className="update-text">
            <strong>Launcher {launcher.version} is ready</strong>
            <span>You have {launcher.current}. The launcher restarts after installing.</span>
          </div>
          <div className="update-actions">
            <button type="button" className="primary" onClick={onInstallLauncher} disabled={locked || updating !== null}>
              {updating === "launcher" ? "Installing…" : "Install"}
            </button>
            <button type="button" className="link" onClick={onDismissLauncher}>Later</button>
          </div>
        </div>
      )}
      {showGame && game && (
        <div className="update" role="region" aria-label="Game update">
          <div className="update-text">
            <strong>
              {game.behind > 0
                ? `Game update: ${game.behind} new ${game.behind === 1 ? "change" : "changes"} on ${game.branch}`
                : "Game update not possible"}
            </strong>
            {game.incoming.length > 0 && (
              <ul className="incoming">{game.incoming.map((c, i) => <li key={i}>{c}</li>)}</ul>
            )}
            {game.blocked && <span className="warn">{game.blocked}</span>}
          </div>
          <div className="update-actions">
            {game.canApply && (
              <button type="button" className="primary" onClick={onApplyGame} disabled={locked || updating !== null}>
                {updating === "game" ? "Updating…" : "Update"}
              </button>
            )}
            <button type="button" className="link" onClick={onDismissGame}>Later</button>
          </div>
        </div>
      )}
      {note && (
        <div className="update" role="status">
          <div className="update-text"><span>{note}</span></div>
          <div className="update-actions"><button type="button" className="link" onClick={onDismissNote}>Dismiss</button></div>
        </div>
      )}
    </div>
  );
}
