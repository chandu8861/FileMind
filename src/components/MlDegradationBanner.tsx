import { useCallback } from 'react'
import { ShieldAlert, ArrowRight } from 'lucide-react'
import type { MlPipelineStatus } from '../types/tauri'

interface MlDegradationBannerProps {
  mlStatus: MlPipelineStatus | null
  onOpenSettings: () => void
}

export function MlDegradationBanner({ mlStatus, onOpenSettings }: MlDegradationBannerProps) {
  const degraded = mlStatus?.engine_status === 'degraded'
  const activeTier = mlStatus?.engine_active_tier || 'unknown'
  const reason = mlStatus?.engine_reason || mlStatus?.engine || 'engine unavailable'

  const handleOpenSettings = useCallback(() => {
    onOpenSettings()
  }, [onOpenSettings])

  if (!degraded) return null

  return (
    <div className="bg-amber-500/10 border border-amber-500/20 text-amber-800 px-4 py-3 flex items-center gap-3">
      <ShieldAlert className="w-5 h-5 flex-shrink-0" />
      <div className="flex-1 min-w-0 text-sm">
        <p className="font-semibold">ML Engine Degraded</p>
        <p className="text-xs mt-1">
          Running on the <span className="font-mono">{activeTier}</span> tier. Semantic features may be limited.
          {reason && (
            <span className="ml-2 opacity-80">({reason})</span>
          )}
          {mlStatus.model_sha256 && (
            <span className="ml-2 font-mono text-[10px]">{mlStatus.model_sha256.slice(0, 16)}…</span>
          )}
        </p>
      </div>
      <button
        onClick={handleOpenSettings}
        className="text-sm underline underline-offset-4 hover:text-amber-700 flex items-center gap-1"
      >
        Open Model Manager <ArrowRight className="w-3 h-3" />
      </button>
    </div>
  )
}
