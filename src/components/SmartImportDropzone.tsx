import { useCallback, useRef, useState } from 'react'
import { FileText, Plus, Clock } from 'lucide-react'

interface SmartImportDropzoneProps {
  onFilesDrop: (files: FileList | null) => void
}

export function SmartImportDropzone({ onFilesDrop }: SmartImportDropzoneProps) {
  const [isDragActive, setIsDragActive] = useState(false)

  const handleDragOver = useCallback((e: React.DragEvent) => {
    e.preventDefault()
    setIsDragActive(true)
  }, [])

  const handleDragLeave = useCallback((e: React.DragEvent) => {
    e.preventDefault()
    setIsDragActive(false)
  }, [])

  const handleDrop = useCallback(
    (e: React.DragEvent) => {
      e.preventDefault()
      setIsDragActive(false)
      onFilesDrop(e.dataTransfer.files ?? null)
    },
    [onFilesDrop]
  )

  const handleBrowseClick = useCallback(() => {
    fileInput.current?.click()
  }, [])

  const handleInputChange = useCallback(
    (e: React.ChangeEvent<HTMLInputElement>) => {
      onFilesDrop(e.target.files ?? null)
    },
    [onFilesDrop]
  )

  const fileInput = useRef<HTMLInputElement>(null)

  return (
    <section
      onDragOver={handleDragOver}
      onDragLeave={handleDragLeave}
      onDrop={handleDrop}
      className="border-2 border-dashed rounded-xl p-10 text-center transition-colors hover:bg-accent/50"
      data-testid="smart-import-dropzone"
    >
      <p className="text-xs font-semibold text-muted-foreground uppercase tracking-wider mb-3">
        Smart Import Dropzone
      </p>
      <div className="flex items-center justify-center gap-2 mb-4">
        <FileText className="w-8 h-8 text-muted-foreground" />
        <span className="text-lg font-medium">
          {isDragActive ? 'Drop files here' : 'Drop files or click to browse'}
        </span>
      </div>
      <p className="text-sm text-muted-foreground mb-6">
        Imported files are indexed and inspected without moving anything on disk.
      </p>
      <button
        onClick={handleBrowseClick}
        className="px-4 py-2 bg-secondary text-secondary-foreground rounded text-sm hover:bg-secondary/90"
      >
        <Plus className="w-4 h-4 mr-1" /> Browse Files
      </button>
      <input ref={fileInput} type="file" multiple hidden onChange={handleInputChange} />
      <p className="mt-4 text-xs text-muted-foreground flex items-center justify-center gap-1">
        <Clock className="w-3 h-3" /> Last import: never
      </p>
    </section>
  )
}
