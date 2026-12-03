import { useState, useCallback } from 'react'
import { FolderOpen, RefreshCw, Save } from 'lucide-react'
import { SmartImportDropzone } from './SmartImportDropzone'
import { FileInspectorCard } from './FileInspectorCard'
import { DryRunModal } from './DryRunModal'
import { useDryRunStore } from '../stores'
import type { SearchResult } from '../types/tauri'

let nextImportId = -1
function toSearchResult(file: File): SearchResult {
  const parts = file.name.split('.')
  const extension = parts.length > 1 ? parts[parts.length - 1] : undefined
  return {
    file_id: nextImportId--,
    path: file.webkitRelativePath || file.name,
    name: file.name,
    size: file.size,
    extension,
    modified: file.lastModified,
    tags: [],
    score: 0,
    is_duplicate: false,
  }
}

interface SmartImportViewProps {
  onImportComplete?: (count: number) => void
}

export function SmartImportView({ onImportComplete }: SmartImportViewProps = {}) {
  const [files, setFiles] = useState<SearchResult[]>([])
  const [selectedFile, setSelectedFile] = useState<SearchResult | null>(null)
  const [modalOpen, setModalOpen] = useState(false)

  const { mode, setPlan, reset } = useDryRunStore()

  const handleFilesDrop = useCallback((fileList: FileList | null) => {
    if (!fileList || fileList.length === 0) return
    const next = Array.from(fileList).map(toSearchResult)
    setFiles(current => {
      const merged = [...current, ...next]
      setSelectedFile(merged[0])
      setPlan(
        merged.map(f => ({
          op_type: mode === 'shortcut' ? 'create_shortcut' : 'move',
          source_path: f.path,
          target_path: f.name,
          reason: mode === 'shortcut' ? 'Smart Import virtual reference' : 'Smart Import organization',
        }))
      )
      setModalOpen(true)
      return merged
    })
    onImportComplete?.(next.length)
  }, [mode, onImportComplete, setPlan])

  const handleSelect = useCallback((file: SearchResult) => {
    setSelectedFile(file)
  }, [])

  const handleRefresh = useCallback(() => {
    setFiles([])
    setSelectedFile(null)
    reset()
  }, [reset])

  return (
    <div className="flex-1 flex flex-col overflow-hidden">
      <div className="p-4 border-b border-border flex items-center justify-between">
        <div>
          <h2 className="text-lg font-semibold flex items-center gap-2">
            <FolderOpen className="w-5 h-5" />
            Smart Import
          </h2>
          <p className="text-sm text-muted-foreground">
            Drop files to inspect them semantically. Nothing moves on disk until you execute a plan.
          </p>
        </div>
        <button onClick={handleRefresh} className="px-3 py-1 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1 hover:bg-secondary/90">
          <RefreshCw className="w-4 h-4" /> Reset
        </button>
      </div>

      <div className="flex-1 flex overflow-hidden">
        {/* Left: dropzone + imported list */}
        <div className="w-1/2 border-r border-border flex flex-col overflow-hidden">
          <div className="flex-1 overflow-y-auto p-6">
            <SmartImportDropzone onFilesDrop={handleFilesDrop} />
            {files.length > 0 && (
              <div className="mt-8">
                <h3 className="font-semibold mb-3 flex items-center gap-2">
                  <FolderOpen className="w-4 h-4" />
                  Imported Files ({files.length})
                </h3>
                <div className="space-y-1 max-h-64 overflow-y-auto">
                  {files.map(file => (
                    <button
                      key={file.file_id}
                      onClick={() => handleSelect(file)}
                      className={`w-full flex items-center justify-between p-2 rounded-lg text-left transition-colors ${
                        selectedFile?.file_id === file.file_id
                          ? 'bg-primary/10 border border-primary/50'
                          : 'hover:bg-accent/50'
                      }`}
                    >
                      <div className="flex-1 min-w-0">
                        <p className="font-medium truncate">{file.name}</p>
                        <p className="text-xs text-muted-foreground truncate">{file.path}</p>
                      </div>
                      <span className="text-xs font-mono text-muted-foreground">{file.size.toLocaleString()} B</span>
                    </button>
                  ))}
                </div>
              </div>
            )}
          </div>
        </div>

        {/* Right: file inspector + dry run modal */}
        <div className="flex-1 flex flex-col overflow-hidden">
          <div className="flex-1 overflow-y-auto p-6">
            <FileInspectorCard file={selectedFile} />
          </div>
          <div className="border-t border-border p-4 bg-muted/30">
            <button
              onClick={() => setModalOpen(true)}
              className="w-full px-4 py-2 bg-secondary text-secondary-foreground rounded text-sm flex items-center justify-center gap-2 hover:bg-secondary/90"
            >
              {mode === 'shortcut' ? (
                <>
                  <Save className="w-4 h-4" /> Review Shortcut Plan
                </>
              ) : (
                <>
                  <MoveIcon className="w-4 h-4" /> Review Move Plan
                </>
              )}
            </button>
          </div>
        </div>
      </div>

      <DryRunModal open={modalOpen} onClose={() => setModalOpen(false)} />
    </div>
  )
}

function MoveIcon({ className }: { className?: string }) {
  return (
    <svg
      className={className}
      fill="none"
      stroke="currentColor"
      viewBox="0 0 24 24"
      xmlns="http://www.w3.org/2000/svg"
    >
      <path strokeLinecap="round" strokeLinejoin="round" strokeWidth="2" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15" />
    </svg>
  )
}
