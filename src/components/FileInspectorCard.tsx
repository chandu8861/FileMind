import { useEffect, useCallback } from 'react'
import { Copy, Link, ExternalLink, File, Folder, Play } from 'lucide-react'
import { useFileInspectorStore } from '../stores'
import { openFileInOs, revealInOsExplorer } from '../hooks/useTauriApi'
import type { SearchResult, FolderRecommendation } from '../types/tauri'

interface FileInspectorCardProps {
  file: SearchResult | null
}

function percent(value: number): string {
  return Math.round(value * 100).toFixed(0) + '%'
}

function formatBytes(bytes: number): string {
  if (bytes === 0) return '0 B'
  const k = 1024
  const sizes = ['B', 'KB', 'MB', 'GB', 'TB']
  const i = Math.floor(Math.log(bytes) / Math.log(k))
  return parseFloat((bytes / Math.pow(k, i)).toFixed(1)) + ' ' + sizes[i]
}

function RelatedFiles({ links }: { links: { id: number; name: string; path: string; similarity: number }[] }) {
  if (links.length === 0) {
    return (
      <div className="bg-card border border-border rounded-lg p-4">
        <h3 className="font-semibold mb-3 flex items-center gap-2">
          <Link className="w-4 h-4" />
          Related Files
        </h3>
        <p className="text-xs text-muted-foreground">No semantic links found.</p>
      </div>
    )
  }
  return (
    <div className="bg-card border border-border rounded-lg p-4">
      <h3 className="font-semibold mb-3 flex items-center gap-2">
        <Link className="w-4 h-4" />
        Related Files
      </h3>
      <div className="space-y-2">
        {links.map(link => (
          <div key={link.id} className="flex items-center justify-between p-2 bg-muted/50 rounded">
            <div className="flex items-center gap-3 flex-1 min-w-0">
              <File className="w-4 h-4 text-muted-foreground" />
              <div className="min-w-0">
                <p className="font-medium truncate">{link.name}</p>
                <p className="text-xs text-muted-foreground truncate">{link.path}</p>
              </div>
            </div>
            <span className="text-xs font-mono font-bold">{percent(link.similarity)} similar</span>
          </div>
        ))}
      </div>
    </div>
  )
}

interface FolderSuggestionsProps {
  fileId: number | null
  recommendations: FolderRecommendation[]
}

function FolderSuggestions({ fileId, recommendations }: FolderSuggestionsProps) {
  const { recordFeedback } = useFileInspectorStore()
  if (recommendations.length === 0) {
    return (
      <div className="bg-card border border-border rounded-lg p-4">
        <h3 className="font-semibold mb-3 flex items-center gap-2">
          <Folder className="w-4 h-4" />
          Suggested Folders
        </h3>
        <p className="text-xs text-muted-foreground">No folder suggestions available.</p>
      </div>
    )
  }
  return (
    <div className="bg-card border border-border rounded-lg p-4">
      <h3 className="font-semibold mb-3 flex items-center gap-2">
        <Folder className="w-4 h-4" />
        Top Suggested Folders
      </h3>
      <div className="space-y-2">
        {recommendations.map((suggestion, i) => {
          const hasFileId = fileId !== null && fileId !== undefined
          return (
            <div key={i} className="p-3 bg-muted/50 rounded-lg border border-transparent">
              <div className="flex items-start justify-between gap-3 mb-1">
                <div className="flex-1 min-w-0">
                  <p className="font-medium truncate">{suggestion.folder_name}</p>
                  <p className="text-xs text-muted-foreground truncate">{suggestion.folder_path}</p>
                </div>
                <span className="px-2 py-0.5 rounded text-xs font-mono bg-primary/10 text-primary">
                  {percent(suggestion.confidence)} confidence
                </span>
              </div>
              <p className="text-xs text-muted-foreground mb-3">{suggestion.explanation}</p>
              <div className="flex gap-2">
                <button
                  aria-label="Accept"
                  onClick={() => hasFileId && recordFeedback(fileId!, 'accept', suggestion.folder_path, suggestion.confidence)}
                  disabled={!hasFileId}
                  className="flex-1 px-3 py-1.5 bg-primary text-primary-foreground rounded text-xs font-semibold disabled:opacity-50 hover:bg-primary/90"
                >
                  Accept
                </button>
                <button
                  aria-label="Dismiss"
                  onClick={() => hasFileId && recordFeedback(fileId!, 'dismiss')}
                  disabled={!hasFileId}
                  className="flex-1 px-3 py-1.5 bg-secondary text-secondary-foreground rounded text-xs disabled:opacity-50 hover:bg-secondary/90"
                >
                  Dismiss
                </button>
              </div>
            </div>
          )
        })}
      </div>
    </div>
  )
}

export function FileInspectorCard({ file }: FileInspectorCardProps) {
  const { links, recommendations, loading, loadLinks, loadRecommendations } = useFileInspectorStore()
  const selectedId = file?.file_id ?? null

  useEffect(() => {
    if (selectedId === null || selectedId <= 0) return
    // Only fetch when we have no data yet; `selectFile` clears the store when the
    // user picks a different file, so a real selection still triggers a reload.
    if (links.length === 0) loadLinks(selectedId)
    if (recommendations.length === 0) loadRecommendations(selectedId)
  }, [selectedId, links.length, recommendations.length, loadLinks, loadRecommendations])

  const handleCopyPath = useCallback(() => {
    if (!file) return
    navigator.clipboard.writeText(file.path)
  }, [file])

  const handleCopySummary = useCallback(() => {
    if (!file) return
    navigator.clipboard.writeText(`${file.name}\n${file.path}\n${formatBytes(file.size)}`)
  }, [file])

  const handleOpenFile = useCallback(() => {
    if (!file) return
    openFileInOs(file.path).catch(() => {})
  }, [file])

  const handleRevealInExplorer = useCallback(() => {
    if (!file) return
    revealInOsExplorer(file.path).catch(() => {})
  }, [file])

  if (!file) {
    return (
      <div className="bg-card border border-border rounded-lg p-6 text-center text-muted-foreground">
        <File className="w-12 h-12 mx-auto mb-4 opacity-50" />
        <p>Select a file to inspect</p>
      </div>
    )
  }

  const related = links.map(link => ({
    id: link.id,
    name: `${link.target_type} #${link.target_id}`,
    path: `${link.source_type} → ${link.link_type}`,
    similarity: link.strength,
  }))

  return (
    <div className="bg-card border border-border rounded-lg p-5 overflow-y-auto">
      <div className="flex items-start justify-between gap-4 mb-4">
        <div className="flex-1 min-w-0">
          <div className="flex items-center gap-2 mb-2">
            <File className="w-5 h-5 text-muted-foreground" />
            <h3 className="font-semibold truncate">{file.name}</h3>
          </div>
          <p className="text-sm text-muted-foreground truncate mb-3">{file.path}</p>
          <div className="flex items-center gap-4 text-xs text-muted-foreground">
            <span>{formatBytes(file.size)}</span>
            {file.extension && <span>• .{file.extension}</span>}
            <span>• Modified: {new Date(file.modified).toLocaleString()}</span>
          </div>
        </div>
        <div className="flex gap-2 flex-wrap">
          <button onClick={handleOpenFile} className="px-3 py-1.5 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1 hover:bg-secondary/90">
            <Play className="w-3 h-3" /> Open File
          </button>
          <button onClick={handleRevealInExplorer} className="px-3 py-1.5 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1 hover:bg-secondary/90">
            <ExternalLink className="w-3 h-3" /> Reveal in Explorer
          </button>
          <button onClick={handleCopyPath} className="px-3 py-1.5 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1 hover:bg-secondary/90">
            <Copy className="w-3 h-3" /> Copy Path
          </button>
          <button onClick={handleCopySummary} className="px-3 py-1.5 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1 hover:bg-secondary/90">
            <Copy className="w-3 h-3" /> Copy Summary
          </button>
        </div>
      </div>

      {loading && (
        <div className="text-center py-2 text-xs text-muted-foreground">Loading related content…</div>
      )}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        <RelatedFiles links={related} />
        <FolderSuggestions fileId={selectedId} recommendations={recommendations} />
      </div>
    </div>
  )
}
