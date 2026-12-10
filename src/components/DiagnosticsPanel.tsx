import { useEffect, useState } from 'react'
import {
  useDiagnosticsStore,
  useWatchedFoldersStore,
  useClustersStore,
  useDuplicatesStore,
  useStorageStore,
} from '../stores'
import {
  createSamplePlayground,
  runPlaygroundE2ECheck,
  cleanupSamplePlayground,
} from '../hooks/useTauriApi'
import type { FileIndexState, PlaygroundSetupResult, PlaygroundE2EReport } from '../types/tauri'
import {
  Download,
  HardDrive,
  RefreshCw,
  Save,
  AlertTriangle,
  CheckCircle,
  Database,
  FileText,
  Clock,
  HardDrive as DriveIcon,
} from 'lucide-react'

function formatBytes(bytes: number): string {
  if (bytes === 0) return '0 B'
  const k = 1024
  const sizes = ['B', 'KB', 'MB', 'GB', 'TB']
  const i = Math.floor(Math.log(bytes) / Math.log(k))
  return parseFloat((bytes / Math.pow(k, i)).toFixed(1)) + ' ' + sizes[i]
}

function statusChip(ok: boolean) {
  return (
    <span
      className={`px-2 py-0.5 rounded text-xs font-mono ${
        ok ? 'bg-green-100 text-green-700' : 'bg-red-100 text-red-700'
      }`}
    >
      {ok ? 'OK' : 'FAIL'}
    </span>
  )
}

export function DiagnosticsPanel() {
  const {
    health,
    progress,
    filesToResume,
    loading,
    error,
    optimizeResult,
    exportResult,
    bundle,
    fetch,
    optimize,
    exportBundle,
  } = useDiagnosticsStore()
  const { fetch: fetchWatched } = useWatchedFoldersStore()
  const { fetch: fetchClusters } = useClustersStore()
  const { fetch: fetchDuplicates } = useDuplicatesStore()
  const { fetch: fetchStorage } = useStorageStore()

  const [playgroundSetup, setPlaygroundSetup] = useState<PlaygroundSetupResult | null>(null)
  const [playgroundReport, setPlaygroundReport] = useState<PlaygroundE2EReport | null>(null)
  const [playgroundBusy, setPlaygroundBusy] = useState(false)
  const [playgroundError, setPlaygroundError] = useState<string | null>(null)

  const handleCreatePlayground = async () => {
    setPlaygroundBusy(true)
    setPlaygroundError(null)
    setPlaygroundReport(null)
    try {
      const res = await createSamplePlayground()
      setPlaygroundSetup(res)
      fetchWatched()
      fetchClusters()
      fetchDuplicates()
      fetchStorage()
      fetch()
    } catch (e) {
      setPlaygroundError(String(e))
    } finally {
      setPlaygroundBusy(false)
    }
  }

  const handleRunPlaygroundCheck = async () => {
    if (!playgroundSetup) return
    setPlaygroundBusy(true)
    setPlaygroundError(null)
    try {
      const report = await runPlaygroundE2ECheck(playgroundSetup.folder_path)
      setPlaygroundReport(report)
    } catch (e) {
      setPlaygroundError(String(e))
    } finally {
      setPlaygroundBusy(false)
    }
  }

  const handleCleanupPlayground = async () => {
    if (!playgroundSetup) return
    setPlaygroundBusy(true)
    setPlaygroundError(null)
    try {
      await cleanupSamplePlayground(playgroundSetup.folder_path)
      setPlaygroundSetup(null)
      setPlaygroundReport(null)
      fetchWatched()
      fetchClusters()
      fetchDuplicates()
      fetchStorage()
      fetch()
    } catch (e) {
      setPlaygroundError(String(e))
    } finally {
      setPlaygroundBusy(false)
    }
  }

  useEffect(() => {
    fetch()
  }, [fetch])

  const pending = progress
    ? progress.discovered + progress.extracting + progress.embedding - progress.indexed
    : 0

  const handleExport = async () => {
    await exportBundle()
    if (bundle) {
      const blob = new Blob([bundle], { type: 'application/json' })
      const url = URL.createObjectURL(blob)
      const a = document.createElement('a')
      a.href = url
      a.download = `filemind-diagnostic-bundle-${Date.now()}.json`
      document.body.appendChild(a)
      a.click()
      document.body.removeChild(a)
      URL.revokeObjectURL(url)
    }
  }

  return (
    <div className="flex-1 flex flex-col overflow-hidden">
      <div className="p-4 border-b border-border flex items-center justify-between">
        <h2 className="text-lg font-semibold flex items-center gap-2">
          <Database className="w-5 h-5" />
          Index Health Diagnostics
        </h2>
        <div className="flex items-center gap-2">
          {loading ? (
            <RefreshCw className="w-4 h-4 animate-spin" />
          ) : (
            <button onClick={fetch} className="px-2 py-1 bg-secondary text-secondary-foreground rounded text-sm hover:bg-secondary/90">
              <RefreshCw className="w-4 h-4 mr-1" /> Refresh
            </button>
          )}
        </div>
      </div>

      {error && (
        <div className="mx-4 mb-2 p-3 bg-destructive/10 border border-destructive/20 rounded text-sm text-destructive">
          {error}
        </div>
      )}

      <div className="flex-1 overflow-y-auto p-4 space-y-6">
        <div className="grid grid-cols-1 md:grid-cols-4 gap-4">
          <StatCard
            label="Total Files"
            value={progress?.total_files.toLocaleString() ?? '—'}
            sub={formatBytes(health?.file_count ?? 0) + ' indexed in DB'}
            icon={<HardDrive className="w-5 h-5" />}
          />
          <StatCard
            label="Indexed"
            value={progress?.indexed.toLocaleString() ?? '—'}
            sub={`${progress ? Math.round((progress.indexed / Math.max(progress.total_files, 1)) * 100) : 0}% complete`}
            icon={<CheckCircle className="w-5 h-5" />}
          />
          <StatCard
            label="Pending"
            value={pending > 0 ? pending.toLocaleString() : '0'}
            sub={progress?.error ? `${progress.error} errors` : 'No errors'}
            icon={<AlertTriangle className="w-5 h-5" />}
          />
          <StatCard
            label="Orphaned Chunks"
            value={health?.orphan_chunks?.toLocaleString() ?? '—'}
            sub="Chunks without a source file"
            icon={<FileText className="w-5 h-5" />}
          />
        </div>

        <div className="grid grid-cols-1 md:grid-cols-4 gap-4">
          <StatCard label="DB Size" value={formatBytes(health?.db_size_bytes ?? 0)} sub="SQLite database" icon={<DriveIcon className="w-5 h-5" />} />
          <StatCard
            label="WAL Size"
            value={formatBytes(health?.wal_size_bytes ?? 0)}
            sub="Write-ahead log"
            icon={<HardDrive className="w-5 h-5" />}
          />
          <StatCard
            label="Vectors"
            value={health?.vector_count?.toLocaleString() ?? '—'}
            sub="Embedded vectors"
            icon={<HardDrive className="w-5 h-5" />}
          />
          <StatCard
            label="Integrity"
            value={health?.integrity_ok ? 'OK' : 'FAIL'}
            sub={health?.integrity_ok ? 'PRAGMA integrity_check passed' : 'Integrity check failed'}
            icon={statusChip(health?.integrity_ok ?? false) as unknown as React.ReactNode}
          />
        </div>

        <div className="bg-card border border-border rounded-lg p-5">
          <h3 className="font-semibold mb-3 flex items-center gap-2">
            <Clock className="w-4 h-4" />
            Model & Engine Status
          </h3>
          <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
            <div className="p-4 bg-muted rounded-lg">
              <p className="text-xs text-muted-foreground mb-1">Active Model</p>
              <p className="font-mono text-sm truncate">
                {health?.model_id ?? '—'}
              </p>
              <p className="text-xs text-muted-foreground mt-1">
                SHA-256: {health?.model_sha256 ?? 'unavailable'}
              </p>
            </div>
            <div className="p-4 bg-muted rounded-lg">
              <p className="text-xs text-muted-foreground mb-1">ML Engine</p>
              <span
                className={`px-2.5 py-1 rounded text-xs font-bold ${
                  health?.ml_engine_status === 'healthy'
                    ? 'bg-green-100 text-green-700'
                    : health?.ml_engine_status === 'degraded'
                    ? 'bg-amber-100 text-amber-700'
                    : 'bg-red-100 text-red-700'
                }`}
              >
                {health?.ml_engine_status ?? 'unknown'}
              </span>
            </div>
            <div className="p-4 bg-muted rounded-lg">
              <p className="text-xs text-muted-foreground mb-1">Embedding Dim</p>
              <p className="font-mono text-sm">{health?.embedding_dim?.toLocaleString() ?? '—'} D</p>
              <p className="text-xs text-muted-foreground mt-1">
                Last checkpoint:{' '}
                {health?.last_checkpoint_at ? new Date(health.last_checkpoint_at).toLocaleString() : '—'}
              </p>
            </div>
          </div>
        </div>

        <div className="bg-card border border-border rounded-lg p-5">
          <div className="flex items-center justify-between mb-3">
            <h3 className="font-semibold flex items-center gap-2">
              <AlertTriangle className="w-4 h-4" />
              Files to Resume (crash recovery)
            </h3>
            <span className="text-xs font-mono text-muted-foreground">{(filesToResume?.length ?? 0)} files</span>
          </div>
          {(filesToResume?.length ?? 0) === 0 ? (
            <p className="text-xs text-muted-foreground">No files pending resume.</p>
          ) : (
            <div className="overflow-x-auto">
              <table className="w-full text-sm">
                <thead>
                  <tr className="border-b border-border">
                    <th className="text-left pb-2 text-xs text-muted-foreground">File ID</th>
                    <th className="text-left pb-2 text-xs text-muted-foreground">State</th>
                    <th className="text-left pb-2 text-xs text-muted-foreground">Step</th>
                    <th className="text-left pb-2 text-xs text-muted-foreground">Progress</th>
                    <th className="text-left pb-2 text-xs text-muted-foreground">Error</th>
                    <th className="text-left pb-2 text-xs text-muted-foreground">Updated</th>
                  </tr>
                </thead>
                <tbody>
                  {filesToResume.map((file: FileIndexState) => (
                    <tr key={file.file_id} className="border-b border-border/50 hover:bg-muted/50">
                      <td className="p-2 font-mono text-xs">{file.file_id}</td>
                      <td className="p-2 text-xs">{file.state}</td>
                      <td className="p-2 text-xs text-muted-foreground">{file.current_step ?? '—'}</td>
                      <td className="p-2 text-xs">{file.progress_percent.toFixed(0)}%</td>
                      <td className="p-2 text-xs text-muted-foreground truncate max-w-[200px]">
                        {file.error_msg ?? '—'}
                      </td>
                      <td className="p-2 text-xs text-muted-foreground">
                        {new Date(file.updated_at).toLocaleString()}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>

        <div className="bg-card border border-border rounded-lg p-5">
          <h3 className="font-semibold mb-4 flex items-center gap-2">
            <Save className="w-4 h-4" />
            Database Maintenance
          </h3>
          <div className="flex flex-col sm:flex-row gap-3">
            <button
              onClick={optimize}
              disabled={optimizeResult === 'ok' || loading}
              className="w-full sm:w-auto px-4 py-2 bg-primary text-primary-foreground rounded text-sm flex items-center justify-center gap-2 disabled:opacity-60 hover:bg-primary/90"
            >
              <HardDrive className="w-4 h-4" />
              Optimize &amp; Compact DB (VACUUM)
            </button>
            {optimizeResult === 'ok' && (
              <span className="text-xs text-green-600 bg-green-100 px-2 py-1 rounded">VACUUM + ANALYZE complete</span>
            )}
            {optimizeResult === 'error' && (
              <span className="text-xs text-red-600 bg-red-100 px-2 py-1 rounded">Optimization failed</span>
            )}
          </div>
          <div className="mt-4 flex flex-col sm:flex-row gap-3">
            <button
              onClick={handleExport}
              disabled={exportResult === 'ok' || loading}
              className="w-full sm:w-auto px-4 py-2 bg-secondary text-secondary-foreground rounded text-sm flex items-center justify-center gap-2 disabled:opacity-60 hover:bg-secondary/90"
            >
              <Download className="w-4 h-4" />
              Export Diagnostic Bundle
            </button>
            {exportResult === 'ok' && (
              <span className="text-xs text-green-600 bg-green-100 px-2 py-1 rounded">Bundle downloaded</span>
            )}
            {exportResult === 'error' && (
              <span className="text-xs text-red-600 bg-red-100 px-2 py-1 rounded">Export failed</span>
            )}
          </div>
        </div>

        {/* Sample Playground & Live E2E Self-Check */}
        <div className="bg-card border border-border rounded-lg p-4 space-y-3">
          <div>
            <h3 className="font-semibold text-sm">Sample Playground &amp; Live E2E Check</h3>
            <p className="text-xs text-muted-foreground">
              Generate a multi-topic sample folder (research papers, invoices, duplicates, meeting notes, .exe), index it with real ML embeddings, and verify Keyword, Semantic, Hybrid, Duplicates, and Smart Folders end-to-end.
            </p>
          </div>
          <div className="flex flex-wrap gap-2">
            <button
              onClick={handleCreatePlayground}
              disabled={playgroundBusy}
              className="px-3 py-1.5 bg-primary text-primary-foreground rounded text-sm disabled:opacity-50"
            >
              {playgroundBusy ? 'Running...' : '1. Create & Index Sample Playground'}
            </button>
            <button
              onClick={handleRunPlaygroundCheck}
              disabled={playgroundBusy || !playgroundSetup}
              className="px-3 py-1.5 bg-secondary text-secondary-foreground rounded text-sm disabled:opacity-50"
            >
              2. Run Live E2E Self-Check
            </button>
            {playgroundSetup && (
              <button
                onClick={handleCleanupPlayground}
                disabled={playgroundBusy}
                className="px-3 py-1.5 bg-destructive/10 text-destructive border border-destructive/20 rounded text-sm disabled:opacity-50"
              >
                Clean Up Sample
              </button>
            )}
          </div>

          {playgroundError && (
            <div className="p-2 bg-destructive/10 border border-destructive/20 rounded text-xs text-destructive">
              {playgroundError}
            </div>
          )}

          {playgroundSetup && (
            <div className="text-xs text-muted-foreground bg-muted/50 p-2.5 rounded">
              Playground folder: <span className="font-mono">{playgroundSetup.folder_path}</span> — {playgroundSetup.files_created} files created, {playgroundSetup.files_indexed} indexed, {playgroundSetup.clusters_created} Smart Folders.
            </div>
          )}

          {playgroundReport && (
            <div className="space-y-1.5 pt-1">
              <div className="text-xs font-medium flex items-center justify-between">
                <span>
                  Overall: {playgroundReport.all_passed ? 'ALL CHECKS PASSED' : 'SOME CHECKS FAILED'}
                </span>
                <span className="text-muted-foreground">{playgroundReport.total_duration_ms}ms</span>
              </div>
              {playgroundReport.checks.map((chk, idx) => (
                <div
                  key={idx}
                  className="flex items-center justify-between text-xs p-2 rounded border border-border bg-background"
                >
                  <div className="min-w-0">
                    <span className="font-medium">
                      {chk.passed ? '✅' : '❌'} {chk.name}
                    </span>
                    <p className="text-muted-foreground truncate">{chk.detail}</p>
                  </div>
                  <span className="text-muted-foreground font-mono shrink-0 ml-2">{chk.duration_ms}ms</span>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  )
}

function StatCard({ label, value, sub, icon }: { label: string; value: string; sub?: string; icon: React.ReactNode }) {
  return (
    <div className="bg-card border border-border rounded-lg p-4">
      <div className="flex items-center gap-2 mb-1">
        <span className="text-muted-foreground">{icon}</span>
        <span className="text-xs text-muted-foreground">{label}</span>
      </div>
      <div className="text-2xl font-bold">{value}</div>
      {sub && <p className="text-xs text-muted-foreground mt-1">{sub}</p>}
    </div>
  )
}
