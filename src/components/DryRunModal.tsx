import { useCallback } from 'react'
import { Move, HardDrive, Play, AlertTriangle } from 'lucide-react'
import { useDryRunStore } from '../stores'
import type { ActionOperation } from '../types/tauri'

function formatBytes(bytes: number): string {
  if (bytes === 0) return '0 B'
  const k = 1024
  const sizes = ['B', 'KB', 'MB', 'GB', 'TB']
  const i = Math.floor(Math.log(bytes) / Math.log(k))
  return parseFloat((bytes / Math.pow(k, i)).toFixed(1)) + ' ' + sizes[i]
}

function opColor(op: ActionOperation) {
  switch (op.op_type) {
    case 'move': return 'text-blue-600 bg-blue-100'
    case 'delete': return 'text-red-600 bg-red-100'
    case 'create_shortcut': return 'text-amber-600 bg-amber-100'
    default: return 'text-secondary bg-secondary/100'
  }
}

export interface DryRunModalProps {
  open: boolean
  onClose: () => void
}

export function DryRunModal({ open, onClose }: DryRunModalProps) {
  const { mode, plan, dryRun, executing, error, setMode, setPlan, runDryRun, executePlan, reset } =
    useDryRunStore()

  const operations = plan?.operations ?? []
  const isShortcut = mode === 'shortcut'

  const handleModeChange = useCallback((next: 'shortcut' | 'move') => {
    setMode(next)
    if (plan) setPlan(plan.operations)
  }, [plan, setMode, setPlan])

  const handleRunDryRun = useCallback(async () => {
    if (plan) setPlan(plan.operations)
    await runDryRun()
  }, [plan, runDryRun, setPlan])

  const handleExecute = useCallback(async () => {
    await executePlan()
  }, [executePlan])

  const reclaimed = dryRun?.reclaimed_space ?? 0
  const affected = dryRun?.affected_files ?? 0

  // NOTE: all hooks must run unconditionally (Rules of Hooks). The early return
  // for a closed modal is placed *after* every hook so that toggling `open`
  // false -> true does not change the hook count (which would throw React #310
  // and trip the workspace ErrorBoundary).
  if (!open) return null

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center">
      <div className="fixed inset-0 bg-black/60 backdrop-blur-sm" onClick={onClose} />
      <div className="relative w-full max-w-4xl max-h-[90vh] overflow-auto p-4">
        <div className="bg-card border border-border rounded-lg shadow-xl p-6">
          <div className="flex items-center justify-between mb-6">
            <div>
              <h2 className="text-lg font-semibold">Dry Run — Action Plan</h2>
              <p className="text-sm text-muted-foreground">
                Preview exactly what will happen before touching the disk.
              </p>
            </div>
            <button onClick={onClose} className="p-1 text-muted-foreground hover:bg-accent rounded">
              <span className="sr-only">Close</span>
              <span className="relative inline-block w-6 h-6 overflow-hidden" style={{ textRendering: 'optimizeSpeed' }}>
                <svg className="absolute inset-0 w-6 h-6" viewBox="0 0 24 24">
                  <path stroke="currentColor" strokeLinecap="round" strokeLinejoin="round" strokeWidth="2" d="M18 6L6 18M6 6l12 12" />
                </svg>
              </span>
            </button>
          </div>

          {/* Mode toggle */}
          <div className="mb-6 p-3 bg-muted rounded-lg border border-border">
            <div className="text-xs font-semibold text-muted-foreground mb-2 uppercase tracking-wider">
              Execution mode
            </div>
            <div className="flex gap-1">
              <button
                onClick={() => handleModeChange('shortcut')}
                className={`px-4 py-2 rounded-lg text-sm font-semibold transition-colors ${
                  isShortcut
                    ? 'bg-primary text-primary-foreground shadow-sm'
                    : 'text-muted-foreground hover:bg-accent'
                }`}
              >
                Virtual Smart Folder / Shortcuts (Zero Physical Moves)
              </button>
              <button
                onClick={() => handleModeChange('move')}
                className={`px-4 py-2 rounded-lg text-sm font-semibold transition-colors ${
                  !isShortcut
                    ? 'bg-primary text-primary-foreground shadow-sm'
                    : 'text-muted-foreground hover:bg-accent'
                }`}
              >
                Move Files on Disk
              </button>
            </div>
            <p className="mt-2 text-xs text-muted-foreground">
              {isShortcut
                ? 'Creates virtual references only. No files are moved, renamed, or deleted on disk.'
                : 'Files will be physically moved on disk. Changes can be rolled back via Action History.'}
            </p>
          </div>

          {/* Tree diff */}
          <div className="mb-6">
            <h3 className="font-semibold mb-3 flex items-center gap-2">
              <AlertTriangle className="w-4 h-4" />
              Before / After Tree Diff
            </h3>
            <div className="grid grid-cols-2 gap-4">
              <div>
                <p className="text-xs font-medium text-muted-foreground mb-2">Before (on disk)</p>
                <div className="bg-muted border border-border rounded p-3 font-mono text-xs max-h-64 overflow-y-auto">
                  {operations.length === 0 ? (
                    <span className="text-muted-foreground">No operations planned yet</span>
                  ) : (
                    operations.map(op => (
                      <div key={op.source_path} className="flex items-center gap-2">
                        <span className="w-5 h-5 rounded flex items-center justify-center text-[10px] text-muted-foreground border border-transparent">
                          {op.op_type.slice(0, 3).toUpperCase()}
                        </span>
                        <span className="truncate">{op.source_path}</span>
                      </div>
                    ))
                  )}
                </div>
              </div>
              <div>
                <p className="text-xs font-medium text-muted-foreground mb-2">After (planned)</p>
                <div className="bg-muted border border-border rounded p-3 font-mono text-xs max-h-64 overflow-y-auto">
                  {operations.length === 0 ? (
                    <span className="text-muted-foreground">No operations planned yet</span>
                  ) : (
                    operations.map(op => (
                      <div key={op.source_path} className="flex items-center gap-2">
                        <span className={`w-5 h-5 rounded flex items-center justify-center ${opColor(op)}`}>
                          <span className="text-[10px]">{op.op_type.slice(0, 3).toUpperCase()}</span>
                        </span>
                        <span className="truncate">{op.target_path ?? op.source_path}</span>
                        {op.op_type === 'create_shortcut' && <span className="text-[10px] text-muted-foreground ml-1">(shortcut)</span>}
                      </div>
                    ))
                  )}
                </div>
              </div>
            </div>
          </div>

          {/* Disk impact */}
          <div className="mb-6">
            <h3 className="font-semibold mb-3 flex items-center gap-2">
              <HardDrive className="w-4 h-4" />
              Disk Impact
            </h3>
            <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
              <div className="p-3 bg-muted rounded-lg border border-border">
                <p className="text-xs text-muted-foreground">Files Affected</p>
                <p className="text-2xl font-bold">{affected}</p>
              </div>
              <div className="p-3 bg-muted rounded-lg border border-border">
                <p className="text-xs text-muted-foreground">Disk Change</p>
                <p className={`text-2xl font-bold ${reclaimed >= 0 ? 'text-green-600' : 'text-red-600'}`}>
                  {`${reclaimed >= 0 ? '−' : '+'}${formatBytes(Math.abs(reclaimed))}`}
                </p>
                <p className="text-xs text-muted-foreground">reclaimed space</p>
              </div>
              <div className="p-3 bg-muted rounded-lg border border-border">
                <p className="text-xs text-muted-foreground">Mode</p>
                <p className="text-2xl font-bold">{isShortcut ? 'Zero physical moves' : 'Physical move'}</p>
              </div>
            </div>
            {dryRun?.warnings.length && (
              <div className="mt-3 p-3 bg-amber-50 border border-amber-100 rounded text-xs text-amber-800">
                <p className="font-semibold mb-1">Warnings</p>
                <ul className="list-disc list-inside space-y-1">
                  {dryRun.warnings.map((w, i) => (
                    <li key={i}>{w}</li>
                  ))}
                </ul>
              </div>
            )}
          </div>

          {/* Actions */}
          <div className="flex flex-col sm:flex-row gap-3 justify-end">
            <button
              onClick={() => {
                reset()
                onClose()
              }}
              className="px-4 py-2 bg-secondary text-secondary-foreground rounded text-sm hover:bg-secondary/90"
            >
              Cancel
            </button>
            <button
              onClick={handleRunDryRun}
              disabled={executing}
              className="px-4 py-2 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-2 disabled:opacity-60 hover:bg-secondary/90"
            >
              <Play className="w-4 h-4" /> Run Dry Run
            </button>
            {!isShortcut && (
              <button
                onClick={handleExecute}
                disabled={executing || !dryRun}
                className="px-4 py-2 bg-primary text-primary-foreground rounded text-sm flex items-center gap-2 disabled:opacity-60 hover:bg-primary/90"
              >
                <Move className="w-4 h-4" /> Execute Plan
              </button>
            )}
            {executing && (
              <span className="px-4 py-2 text-sm text-muted-foreground flex items-center gap-2">
                <Play className="w-4 h-4 animate-spin" /> Applying…
              </span>
            )}
          </div>
          {error && (
            <div className="mt-4 p-3 bg-destructive/10 border border-destructive/20 rounded text-sm text-destructive">
              {error}
            </div>
          )}
        </div>
      </div>
    </div>
  )
}
