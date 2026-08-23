import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { openPath } from "@tauri-apps/plugin-opener";
import "./App.css";

type Mode = "photo" | "anime" | "standard";
type Scale = 2 | 4;
type ResizeFilter = "lanczos" | "bicubic";
type JobStatus = "queued" | "running" | "done" | "error";
type GpuProbe = "checking" | "available" | "unavailable" | "error";

interface Job {
  path: string;
  status: JobStatus;
  message: string;
  outputPath?: string;
}

interface ProgressPayload {
  inputPath: string;
  status: string;
  message: string;
}

interface GpuStatus {
  available: boolean;
  deviceName: string | null;
  deviceIndex?: number | null;
  message: string;
}

const IMAGE_EXT = [".png", ".jpg", ".jpeg", ".webp"];

function fileName(path: string) {
  return path.split(/[/\\]/).pop() ?? path;
}

function parentDir(path: string) {
  const idx = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return idx > 0 ? path.slice(0, idx) : path;
}

function isImagePath(path: string) {
  const lower = path.toLowerCase();
  return IMAGE_EXT.some((ext) => lower.endsWith(ext));
}

function App() {
  const [jobs, setJobs] = useState<Job[]>([]);
  const [scale, setScale] = useState<Scale>(4);
  const [mode, setMode] = useState<Mode>("photo");
  const [filter, setFilter] = useState<ResizeFilter>("lanczos");
  const [reduceJpeg, setReduceJpeg] = useState(true);
  const [forceCpu, setForceCpu] = useState(false);
  const [outputDir, setOutputDir] = useState("");
  const [dragging, setDragging] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [gpuProbe, setGpuProbe] = useState<GpuProbe>("checking");
  const [gpuLabel, setGpuLabel] = useState("Checking GPU…");

  const addPaths = useCallback((paths: string[]) => {
    const images = paths.filter(isImagePath);
    if (!images.length) return;
    setJobs((prev) => {
      const existing = new Set(prev.map((j) => j.path));
      const next = images
        .filter((p) => !existing.has(p))
        .map((path) => ({ path, status: "queued" as const, message: "Ready" }));
      return [...prev, ...next];
    });
    setOutputDir((current) => current || parentDir(images[0]));
    setError(null);
  }, []);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const status = await invoke<GpuStatus>("check_gpu_support");
        if (cancelled) return;
        if (status.available) {
          setGpuProbe("available");
          setGpuLabel(status.deviceName ? `GPU: ${status.deviceName}` : "GPU: available");
        } else {
          setGpuProbe("unavailable");
          setGpuLabel(status.message || "GPU: not available");
        }
      } catch (e) {
        if (cancelled) return;
        setGpuProbe("error");
        setGpuLabel(typeof e === "string" ? e : "GPU: check failed");
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    const webview = getCurrentWebview();
    const unlistenDrop = webview.onDragDropEvent((event) => {
      if (event.payload.type === "over") setDragging(true);
      if (event.payload.type === "leave") setDragging(false);
      if (event.payload.type === "drop") {
        setDragging(false);
        addPaths(event.payload.paths);
      }
    });
    const unlistenProgress = listen<ProgressPayload>("upscale-progress", (event) => {
      const { inputPath, status, message } = event.payload;
      setJobs((prev) =>
        prev.map((job) =>
          job.path === inputPath
            ? {
                ...job,
                status: status === "done" ? "done" : status === "error" ? "error" : "running",
                message,
              }
            : job,
        ),
      );
    });
    return () => {
      unlistenDrop.then((fn) => fn());
      unlistenProgress.then((fn) => fn());
    };
  }, [addPaths]);

  const canRun = jobs.length > 0 && !!outputDir && !busy;
  const aiMode = mode !== "standard";

  const summary = useMemo(() => {
    const done = jobs.filter((j) => j.status === "done").length;
    const failed = jobs.filter((j) => j.status === "error").length;
    return { done, failed, total: jobs.length };
  }, [jobs]);

  async function chooseImages() {
    const selected = await open({
      multiple: true,
      filters: [{ name: "Images", extensions: ["png", "jpg", "jpeg", "webp"] }],
    });
    if (typeof selected === "string") addPaths([selected]);
    else if (Array.isArray(selected)) addPaths(selected);
  }

  async function chooseOutputDir() {
    const selected = await open({ directory: true, multiple: false });
    if (typeof selected === "string") setOutputDir(selected);
  }

  async function runQueue() {
    if (!canRun) return;
    setBusy(true);
    setError(null);
    for (const job of jobs) {
      setJobs((prev) =>
        prev.map((j) =>
          j.path === job.path ? { ...j, status: "running", message: "Starting…" } : j,
        ),
      );
      try {
        const outputPath = await invoke<string>("upscale_image", {
          request: {
            inputPath: job.path,
            outputDir,
            scale,
            mode,
            reduceJpegArtifacts: reduceJpeg,
            resizeFilter: filter,
            forceCpu: aiMode && forceCpu,
          },
        });
        setJobs((prev) =>
          prev.map((j) =>
            j.path === job.path
              ? { ...j, status: "done", message: "Done", outputPath }
              : j,
          ),
        );
      } catch (e) {
        const message = typeof e === "string" ? e : "Upscale failed";
        setError(message);
        setJobs((prev) =>
          prev.map((j) =>
            j.path === job.path ? { ...j, status: "error", message } : j,
          ),
        );
      }
    }
    setBusy(false);
  }

  return (
    <main className="app">
      <header>
        <h1>Image Upscaler</h1>
        <p className="subtitle">Local Real-ESRGAN · 2× / 4×</p>
        <p className={`gpu-status ${gpuProbe}`} title={gpuLabel}>
          <span className="gpu-dot" aria-hidden />
          <span>{gpuLabel}</span>
        </p>
      </header>

      <button
        type="button"
        className={`dropzone ${dragging ? "dragging" : ""}`}
        onClick={chooseImages}
      >
        <strong>Drop images here</strong>
        <span>PNG, JPEG, WebP · click to browse</span>
      </button>

      <section className="panel">
        <h2>Scale</h2>
        <div className="toggle">
          {([2, 4] as Scale[]).map((value) => (
            <button
              key={value}
              type="button"
              className={scale === value ? "active" : ""}
              onClick={() => setScale(value)}
              disabled={busy}
            >
              {value}×
            </button>
          ))}
        </div>
      </section>

      <section className="panel">
        <h2>Mode</h2>
        <select
          value={mode}
          disabled={busy}
          onChange={(e) => setMode(e.target.value as Mode)}
        >
          <option value="photo">AI Photo</option>
          <option value="anime">AI Illustration / Anime</option>
          <option value="standard">Standard resize</option>
        </select>
        {mode === "standard" ? (
          <select
            value={filter}
            disabled={busy}
            onChange={(e) => setFilter(e.target.value as ResizeFilter)}
          >
            <option value="lanczos">Lanczos</option>
            <option value="bicubic">Bicubic</option>
          </select>
        ) : (
          <>
            <label className="check">
              <input
                type="checkbox"
                checked={reduceJpeg}
                disabled={busy || mode !== "photo"}
                onChange={(e) => setReduceJpeg(e.target.checked)}
              />
              Reduce JPEG artifacts
            </label>
            <label className="check">
              <input
                type="checkbox"
                checked={forceCpu}
                disabled={busy}
                onChange={(e) => setForceCpu(e.target.checked)}
              />
              Force CPU (ONNX)
            </label>
          </>
        )}
      </section>

      <section className="panel">
        <h2>Output</h2>
        <p className="path">{outputDir || "Choose a folder"}</p>
        <div className="row">
          <button type="button" onClick={chooseOutputDir} disabled={busy}>
            Choose folder
          </button>
          <button
            type="button"
            disabled={!outputDir}
            onClick={() => outputDir && openPath(outputDir)}
          >
            Open
          </button>
        </div>
        <p className="hint">PNG · filename_x{scale}.png</p>
      </section>

      <button type="button" className="primary" disabled={!canRun} onClick={runQueue}>
        {busy ? "Upscaling…" : "Upscale"}
      </button>

      {error ? <p className="error">{error}</p> : null}

      {jobs.length > 0 ? (
        <section className="jobs">
          <div className="jobs-head">
            <h2>Queue</h2>
            <span>
              {summary.done}/{summary.total}
              {summary.failed ? ` · ${summary.failed} failed` : ""}
            </span>
            <button type="button" disabled={busy} onClick={() => setJobs([])}>
              Clear
            </button>
          </div>
          <ul>
            {jobs.map((job) => (
              <li key={job.path} className={job.status}>
                <span className="name">{fileName(job.path)}</span>
                <span className="msg">{job.message}</span>
              </li>
            ))}
          </ul>
        </section>
      ) : null}
    </main>
  );
}

export default App;
