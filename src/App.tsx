import { FolderOpen, Search, Settings as SettingsIcon, HardDrive, Copy, History, Brain, RefreshCw, Play, Pause, Plus, Trash2, ChevronRight, Zap, Check, AlertTriangle, Archive, Tag, Move, Compass, X, Upload, Pencil, ExternalLink } from 'lucide-react'
import { useState, useEffect, useCallback } from 'react'
import { useWatchedFoldersStore } from './stores'
import { useSearchStore } from './stores'
import { useMlPipelineStore } from './stores'
import { useSettingsStore } from './stores'
import { useDuplicatesStore } from './stores'
import { useStorageStore } from './stores'
import { useClustersStore } from './stores'
import { useHistoryStore } from './stores'
import { useTriageStore } from './stores'
import { useDiagnosticsStore } from './stores'
import { useFileInspectorStore } from './stores'
import { executeActionPlan, rollbackAction, consumePendingDeepAction, getExplorerIntegrationStatus, setExplorerIntegration as setExplorerIntegrationApi, listUserFolders, pickFolderDialog, getClusterFiles, openFileInOs, revealInOsExplorer } from './hooks/useTauriApi'
import type { UserFolderEntry } from './types/tauri'
import { ErrorBoundary } from './components/ErrorBoundary'
import { MlDegradationBanner } from './components/MlDegradationBanner'
import { DiagnosticsPanel } from './components/DiagnosticsPanel'
import { SmartImportView } from './components/SmartImportView'
import { FileInspectorCard } from './components/FileInspectorCard'
import { DirectoryBrowserView } from './components/DirectoryBrowserView'
import type { WatchedFolder, SearchResult, DuplicateGroup, StorageStats, ClusterInfo, ActionHistoryEntry, Settings as SettingsType, MlPipelineStatus, TriageFolder, TriageSuggestion, TriageAction, UpdateSettingsRequest, MlReindexResult, DeepActionPayload } from './types/tauri'

const navItems = [
  { id: 'watched', label: 'Watched Folders', icon: FolderOpen },
  { id: 'browse', label: 'Browse Files', icon: Compass },
  { id: 'virtual', label: 'Smart Folders', icon: Brain },
  { id: 'storage', label: 'Storage Analyzer', icon: HardDrive },
  { id: 'duplicates', label: 'Duplicate Center', icon: Copy },
  { id: 'triage', label: 'Auto Triage', icon: Zap },
  { id: 'import', label: 'Smart Import', icon: FolderOpen },
  { id: 'history', label: 'Action History', icon: History },
  { id: 'settings', label: 'Settings', icon: SettingsIcon },
] as const

type ViewId = typeof navItems[number]['id'] | 'search'
type SearchMode = 'hybrid' | 'semantic' | 'keyword'

function Sidebar({ activeView, onViewChange }: { activeView: ViewId; onViewChange: (view: ViewId) => void }) {
  return (
    <aside className="w-64 bg-card border-r border-border flex flex-col h-full">
      <div className="p-4 border-b border-border">
        <h1 className="text-xl font-bold text-primary flex items-center gap-2">
          <Brain className="w-5 h-5" />
          FileMind
        </h1>
      </div>
      <nav className="flex-1 p-3 space-y-1 overflow-y-auto">
        {navItems.map(({ id, label, icon: Icon }) => (
          <button
            key={id}
            onClick={() => onViewChange(id)}
            className={`w-full flex items-center gap-3 px-3 py-2 rounded-lg text-sm font-medium transition-colors ${
              activeView === id
                ? 'bg-primary text-primary-foreground'
                : 'text-muted-foreground hover:bg-accent hover:text-accent-foreground'
            }`}
          >
            <Icon className="w-5 h-5" />
            {label}
          </button>
        ))}
      </nav>
      <div className="p-3 border-t border-border">
        <div className="text-xs text-muted-foreground">
          v0.1.0 • Portable Mode
        </div>
      </div>
    </aside>
  )
}

function SearchBar({ onSearch, mode, onModeChange }: { onSearch: (query: string) => void; mode: SearchMode; onModeChange: (mode: SearchMode) => void }) {
  const [query, setQuery] = useState('')
  
  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault()
    onSearch(query)
  }
  
  return (
    <form onSubmit={handleSubmit} className="relative flex-1 max-w-2xl">
      <Search className="absolute left-3 top-1/2 -translate-y-1/2 w-5 h-5 text-muted-foreground" />
      <input
        type="text"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        placeholder="Search files... (Ctrl+K)"
        className="w-full pl-10 pr-4 py-2 bg-input border border-input rounded-lg text-sm focus:outline-none focus:ring-2 focus:ring-ring"
      />
      <select
        value={mode}
        onChange={(e) => onModeChange(e.target.value as SearchMode)}
        className="absolute right-2 top-1/2 -translate-y-1/2 bg-input border border-input rounded text-xs px-2 py-1 text-muted-foreground focus:outline-none focus:ring-2 focus:ring-ring"
      >
        <option value="hybrid">Hybrid</option>
        <option value="semantic">Semantic</option>
        <option value="keyword">Keyword</option>
      </select>
    </form>
  )
}

function Header({ onSearch, mode, onModeChange, mlStatus, onInitMl, onReindex, onOpenSettings }: { 
  onSearch: (query: string) => void
  mode: SearchMode
  onModeChange: (mode: SearchMode) => void
  mlStatus: MlPipelineStatus | null
  onInitMl: () => void
  onReindex: () => void
  onOpenSettings: () => void
}) {
  return (
    <header className="h-14 bg-card border-b border-border flex items-center justify-between px-4">
      <SearchBar onSearch={onSearch} mode={mode} onModeChange={onModeChange} />
      <div className="flex items-center gap-2">
        <div className="flex items-center gap-2 px-2 py-1 rounded bg-muted text-xs">
          <span className={mlStatus?.initialized ? 'text-green-500' : 'text-yellow-500'}>●</span>
          {mlStatus?.initialized ? 'ML Ready' : 'ML Not Initialized'}
        </div>
        {!mlStatus?.initialized && (
          <button onClick={onInitMl} className="px-3 py-1 bg-primary text-primary-foreground rounded text-sm hover:bg-primary/90">
            Initialize ML
          </button>
        )}
        <button onClick={onReindex} disabled={!mlStatus?.initialized} className="px-3 py-1 bg-secondary text-secondary-foreground rounded text-sm hover:bg-secondary/90 disabled:opacity-50">
          <RefreshCw className="w-4 h-4 mr-1" /> Re-index
        </button>
        <button onClick={onOpenSettings} className="p-2 rounded-lg hover:bg-accent transition-colors" title="Settings">
          <SettingsIcon className="w-5 h-5 text-muted-foreground" />
        </button>
      </div>
    </header>
  )
}

function WatchedFoldersView({ folders, loading, scanStatus, scanProgress, error, onAdd, onUpdate, onRemove, onStartScan, onPauseScan, onResumeScan }: {
  folders: WatchedFolder[]
  loading: boolean
  scanStatus: 'idle' | 'scanning' | 'paused'
  scanProgress: { root_id: number; files_scanned: number; files_total?: number | null; bytes_scanned: number; percent?: number; phase?: string; current_path?: string | null; errors: number } | null
  error: string | null
  onAdd: (path: string, label?: string) => Promise<void>
  onUpdate: (id: number, path: string, label?: string) => Promise<void>
  onRemove: (id: number) => Promise<void>
  onStartScan: () => Promise<void>
  onPauseScan: () => Promise<void>
  onResumeScan: () => Promise<void>
}) {
  const [userFolders, setUserFolders] = useState<UserFolderEntry[]>([])
  const [loadingFolders, setLoadingFolders] = useState(false)
  const [expandedSections, setExpandedSections] = useState<Record<string, boolean>>({
    quickAccess: true,
    drives: true,
    addFolder: true,
  })
  const [watchingPaths, setWatchingPaths] = useState<Set<string>>(new Set())
  // Directory browser picker modal state & manual path entry state
  const [showFolderPicker, setShowFolderPicker] = useState(false)
  const [pickerInitialPath, setPickerInitialPath] = useState<string>('')
  const [manualPath, setManualPath] = useState('')
  const [manualLabel, setManualLabel] = useState('')
  const [editingFolderId, setEditingFolderId] = useState<number | null>(null)
  const [editPath, setEditPath] = useState('')
  const [editLabel, setEditLabel] = useState('')

  const handleNativeBrowse = async () => {
    try {
      const picked = await pickFolderDialog()
      if (picked) {
        setManualPath(picked)
        if (!manualLabel.trim()) {
          const folderName = picked.split('\\').pop() || picked.split('/').pop() || ''
          setManualLabel(folderName)
        }
      }
    } catch (e) {
      showToast('error', String(e))
    }
  }

  const handleManualAdd = async () => {
    const trimmed = manualPath.trim()
    if (!trimmed) {
      showToast('error', 'Please enter or browse for a folder path.')
      return
    }
    const alreadyWatched = folders.some(
      f => f.path.toLowerCase() === trimmed.toLowerCase()
    )
    if (alreadyWatched) {
      showToast('error', `Folder is already watched: ${trimmed}`)
      return
    }
    const defaultName = trimmed.split('\\').pop() || trimmed.split('/').pop() || 'Folder'
    const labelToUse = manualLabel.trim() || defaultName
    setWatchingPaths(prev => new Set([...prev, trimmed]))
    try {
      await onAdd(trimmed, labelToUse)
      setManualPath('')
      setManualLabel('')
      await onStartScan()
      showToast('success', `Folder "${labelToUse}" added, scan started`)
    } catch (e) {
      showToast('error', String(e))
    } finally {
      setWatchingPaths(prev => {
        const next = new Set(prev)
        next.delete(trimmed)
        return next
      })
    }
  }

  const handleSaveEdit = async (id: number) => {
    const trimmed = editPath.trim()
    if (!trimmed) {
      showToast('error', 'Folder path cannot be empty.')
      return
    }
    const duplicate = folders.some(
      f => f.id !== id && f.path.toLowerCase() === trimmed.toLowerCase()
    )
    if (duplicate) {
      showToast('error', `Another watched folder already uses path: ${trimmed}`)
      return
    }
    try {
      await onUpdate(id, trimmed, editLabel.trim() || undefined)
      setEditingFolderId(null)
      showToast('success', 'Watched folder updated')
    } catch (e) {
      showToast('error', String(e))
    }
  }
  
  const handleWatchAndIndex = async (path: string, label: string) => {
    setWatchingPaths(prev => new Set([...prev, path]))
    try {
      await onAdd(path, label)
    } finally {
      setWatchingPaths(prev => {
        const next = new Set(prev)
        next.delete(path)
        return next
      })
    }
  }
  
  const [toastMessage, setToastMessage] = useState<{ type: 'success' | 'error'; text: string } | null>(null)

  const showToast = (type: 'success' | 'error', text: string) => {
    setToastMessage({ type, text })
    setTimeout(() => {
      setToastMessage(prev => (prev?.text === text ? null : prev))
    }, 4000)
  }

  const handlePickerAdd = async (path: string) => {
    const trimmed = path.trim()
    if (!trimmed) return
    const alreadyWatched = folders.some(
      f => f.path.toLowerCase() === trimmed.toLowerCase()
    )
    if (alreadyWatched) {
      showToast('error', `Folder is already watched: ${trimmed}`)
      setShowFolderPicker(false)
      return
    }
    // Extract folder name from path for label
    const label = trimmed.split('\\').pop() || trimmed.split('/').pop() || 'Folder'
    setWatchingPaths(prev => new Set([...prev, trimmed]))
    try {
      await onAdd(trimmed, label)
      // Automatically trigger scan after adding folder
      await onStartScan()
      showToast('success', `Folder "${label}" added, scan started`)
    } catch (e) {
      showToast('error', String(e))
    } finally {
      setWatchingPaths(prev => {
        const next = new Set(prev)
        next.delete(trimmed)
        return next
      })
      setShowFolderPicker(false)
    }
  }
  
  const loadUserFolders = useCallback(async () => {
    setLoadingFolders(true)
    try {
      const folders = await listUserFolders()
      setUserFolders(folders)
    } catch (e) {
      console.error('Failed to load user folders:', e)
    } finally {
      setLoadingFolders(false)
    }
  }, [])
  
  useEffect(() => {
    loadUserFolders()
  }, [loadUserFolders])
  
  const pct = Math.min(100, Math.max(0, Math.round(scanProgress?.percent ?? 0)))
  
  const quickAccessFolders = userFolders.filter(f => !f.is_drive)
  const driveFolders = userFolders.filter(f => f.is_drive)
  
  const toggleSection = (section: string) => {
    setExpandedSections(prev => ({ ...prev, [section]: !prev[section] }))
  }
  
  const isPathWatched = (path: string) => {
    return folders.some(f => f.path.toLowerCase() === path.toLowerCase())
  }

  return (
    <div className="flex-1 flex flex-col overflow-hidden">
      <div className="p-4 border-b border-border flex items-center justify-between">
        <h2 className="text-lg font-semibold">Watched Folders</h2>
        <div className="flex gap-2">
          <button
            onClick={onStartScan}
            disabled={loading || folders.length === 0 || scanStatus !== 'idle'}
            className="px-3 py-1 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1 disabled:opacity-50"
          >
            <Play className="w-4 h-4" /> Scan All
          </button>
          <button
            onClick={onPauseScan}
            disabled={loading || scanStatus !== 'scanning'}
            className="px-3 py-1 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1 disabled:opacity-50"
          >
            <Pause className="w-4 h-4" /> Pause
          </button>
          <button
            onClick={onResumeScan}
            disabled={loading || folders.length === 0 || scanStatus !== 'paused'}
            className="px-3 py-1 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1 disabled:opacity-50"
          >
            <RefreshCw className="w-4 h-4" /> Resume
          </button>
        </div>
      </div>
      
      {error && (
        <div className="mx-4 mt-4 p-3 bg-destructive/10 border border-destructive/20 rounded text-sm text-destructive">
          {error}
        </div>
      )}
  
      {(scanStatus === 'scanning' || scanStatus === 'paused') && (
        <div className="mx-4 mt-4 p-3 bg-primary/10 border border-primary/20 rounded text-sm space-y-2">
          <div className="flex items-center justify-between gap-4">
            <div className="flex items-center gap-2 min-w-0">
              <RefreshCw className={`w-4 h-4 text-primary shrink-0 ${scanStatus === 'scanning' ? 'animate-spin' : ''}`} />
              <span className="font-medium">
                {scanStatus === 'paused' ? 'Scan paused' : 'Scanning folders...'}
              </span>
              {scanProgress && (
                <span className="text-muted-foreground truncate">
                  {scanProgress.files_total != null
                    ? `${scanProgress.files_scanned} / ${scanProgress.files_total} files`
                    : `${scanProgress.files_scanned} files`}{' '}
                  ({formatBytes(scanProgress.bytes_scanned)})
                  {scanProgress.phase ? ` • ${scanProgress.phase}` : ''}
                </span>
              )}
            </div>
            <span className="font-mono font-semibold text-primary shrink-0">{pct}%</span>
          </div>
          <div className="w-full h-2 bg-muted rounded-full overflow-hidden">
            <div
              className="h-full bg-primary transition-all duration-200"
              style={{ width: `${pct}%` }}
            />
          </div>
        </div>
      )}
      
      <div className="flex-1 overflow-y-auto p-4 space-y-6">
        {/* Quick Access Section */}
        <section>
          <div className="flex items-center justify-between mb-3">
            <h3 className="font-medium text-sm text-muted-foreground uppercase tracking-wider flex items-center gap-2">
              <button onClick={() => toggleSection('quickAccess')} className="flex items-center gap-1 p-1 rounded hover:bg-accent transition-colors">
                {expandedSections.quickAccess ? <ChevronRight className="w-4 h-4" /> : <ChevronRight className="w-4 h-4 rotate-270" />}
              </button>
              📁 Quick Access
            </h3>
            {loadingFolders && <span className="text-xs text-muted-foreground">Loading...</span>}
          </div>
          {expandedSections.quickAccess && (
            <div className="space-y-2">
              {quickAccessFolders.length === 0 ? (
                <div className="text-center text-muted-foreground py-4 text-sm">
                  No quick access folders found
                </div>
              ) : (
                quickAccessFolders.map(folder => {
                  const watched = isPathWatched(folder.path)
                  const watching = watchingPaths.has(folder.path)
                  return (
                    <div key={folder.path} className="flex items-center justify-between p-3 bg-card border border-border rounded-lg">
                      <div className="flex items-center gap-3 flex-1 min-w-0">
                        <FolderOpen className="w-5 h-5 text-muted-foreground" />
                        <div className="min-w-0">
                          <p className="font-medium truncate">{folder.name}</p>
                          <p className="text-xs text-muted-foreground truncate">{folder.path}</p>
                        </div>
                      </div>
                      <div className="flex items-center gap-2">
                        {watched ? (
                          <span className="px-2 py-0.5 bg-green-500/10 text-green-500 text-xs rounded">Watched</span>
                        ) : (
                          <button
                            onClick={() => handleWatchAndIndex(folder.path, folder.name)}
                            disabled={watching}
                            className="px-3 py-1 bg-primary text-primary-foreground rounded text-sm flex items-center gap-1 disabled:opacity-50"
                          >
                            {watching ? (
                              <>
                                <RefreshCw className="w-4 h-4 animate-spin" />
                                Adding...
                              </>
                            ) : (
                              <>
                                <Plus className="w-4 h-4" />
                                Watch & Index
                              </>
                            )}
                          </button>
                        )}
                      </div>
                    </div>
                  )
                })
              )}
            </div>
          )}
        </section>
  
        {/* Drives Section */}
        <section>
          <div className="flex items-center justify-between mb-3">
            <h3 className="font-medium text-sm text-muted-foreground uppercase tracking-wider flex items-center gap-2">
              <button onClick={() => toggleSection('drives')} className="flex items-center gap-1 p-1 rounded hover:bg-accent transition-colors">
                {expandedSections.drives ? <ChevronRight className="w-4 h-4" /> : <ChevronRight className="w-4 h-4 rotate-270" />}
              </button>
              💾 Drives
            </h3>
          </div>
          {expandedSections.drives && (
            <div className="space-y-2">
              {driveFolders.length === 0 ? (
                <div className="text-center text-muted-foreground py-4 text-sm">
                  No drives found
                </div>
              ) : (
                driveFolders.map(folder => {
                  const watched = isPathWatched(folder.path)
                  const watching = watchingPaths.has(folder.path)
                  return (
                    <div key={folder.path} className="flex items-center justify-between p-3 bg-card border border-border rounded-lg">
                      <div className="flex items-center gap-3 flex-1 min-w-0">
                        <HardDrive className="w-5 h-5 text-muted-foreground" />
                        <div className="min-w-0">
                          <p className="font-medium truncate">{folder.name}</p>
                          <p className="text-xs text-muted-foreground truncate">{folder.path}</p>
                        </div>
                      </div>
                      <div className="flex items-center gap-2">
                        {watched ? (
                          <span className="px-2 py-0.5 bg-green-500/10 text-green-500 text-xs rounded">Watched</span>
                        ) : (
                          <button
                            onClick={() => handleWatchAndIndex(folder.path, folder.name)}
                            disabled={watching}
                            className="px-3 py-1 bg-primary text-primary-foreground rounded text-sm flex items-center gap-1 disabled:opacity-50"
                          >
                            {watching ? (
                              <>
                                <RefreshCw className="w-4 h-4 animate-spin" />
                                Adding...
                              </>
                            ) : (
                              <>
                                <Plus className="w-4 h-4" />
                                Watch & Index
                              </>
                            )}
                          </button>
                        )}
                      </div>
                    </div>
                  )
                })
              )}
            </div>
          )}
        </section>
   
        {/* Add Folder Section - Native Windows Picker + Manual Path Entry + Custom Label */}
        <section>
          <div className="flex items-center justify-between mb-3">
            <h3 className="font-medium text-sm text-muted-foreground uppercase tracking-wider flex items-center gap-2">
              <button onClick={() => toggleSection('addFolder')} className="flex items-center gap-1 p-1 rounded hover:bg-accent transition-colors">
                {expandedSections.addFolder ? <ChevronRight className="w-4 h-4" /> : <ChevronRight className="w-4 h-4 rotate-270" />}
              </button>
              ➕ Add Folder
            </h3>
          </div>
          {expandedSections.addFolder && (
            <div className="space-y-3 p-4 bg-card border border-border rounded-lg">
              <p className="text-sm text-muted-foreground">
                Browse using the native Windows folder dialog or enter a folder path manually with an optional custom label.
              </p>
              <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
                <div>
                  <label className="block text-xs font-medium text-muted-foreground mb-1">Folder Path</label>
                  <input
                    type="text"
                    value={manualPath}
                    onChange={(e) => setManualPath(e.target.value)}
                    placeholder="C:\Users\Name\Documents\Research"
                    className="w-full px-3 py-2 bg-input border border-input rounded-lg text-sm font-mono focus:outline-none focus:ring-2 focus:ring-ring"
                  />
                </div>
                <div>
                  <label className="block text-xs font-medium text-muted-foreground mb-1">Optional Label</label>
                  <input
                    type="text"
                    value={manualLabel}
                    onChange={(e) => setManualLabel(e.target.value)}
                    placeholder="e.g. AI Research (defaults to folder name)"
                    className="w-full px-3 py-2 bg-input border border-input rounded-lg text-sm focus:outline-none focus:ring-2 focus:ring-ring"
                  />
                </div>
              </div>
              <div className="flex flex-wrap gap-2">
                <button
                  onClick={handleNativeBrowse}
                  disabled={loading || watchingPaths.size > 0}
                  className="px-4 py-2 bg-secondary text-secondary-foreground rounded-lg text-sm font-medium flex items-center gap-2 hover:bg-secondary/90 disabled:opacity-50"
                >
                  <FolderOpen className="w-4 h-4" />
                  Browse Folder
                </button>
                <button
                  onClick={handleManualAdd}
                  disabled={loading || watchingPaths.size > 0 || !manualPath.trim()}
                  className="px-4 py-2 bg-primary text-primary-foreground rounded-lg text-sm font-medium flex items-center gap-2 hover:bg-primary/90 disabled:opacity-50"
                >
                  <Plus className="w-4 h-4" />
                  Add Folder
                </button>
                <button
                  onClick={() => {
                    setPickerInitialPath('C:\\')
                    setShowFolderPicker(true)
                  }}
                  disabled={loading || watchingPaths.size > 0}
                  className="px-3 py-2 border border-border rounded-lg text-xs text-muted-foreground hover:bg-accent flex items-center gap-1"
                >
                  <Upload className="w-3.5 h-3.5" />
                  Browse & Select Folder
                </button>
              </div>
              <p className="text-xs text-muted-foreground">
                Opens a visual file browser to navigate and select any folder on your system
              </p>
            </div>
          )}
        </section>
   
      {toastMessage && (
        <div
          className={`mx-4 mt-4 p-3 rounded text-sm border ${
            toastMessage.type === 'success'
              ? 'bg-green-500/10 border-green-500/20 text-green-700 dark:text-green-400'
              : 'bg-destructive/10 border-destructive/20 text-destructive'
          }`}
        >
          {toastMessage.text}
        </div>
      )}

      {/* Existing Watched Folders */}
        <section>
          <h3 className="font-medium text-sm text-muted-foreground uppercase tracking-wider mb-3">
            📋 Watched Folders ({folders.length})
          </h3>
          {folders.length === 0 ? (
            <div className="text-center text-muted-foreground py-12">
              <FolderOpen className="w-12 h-12 mx-auto mb-4 opacity-50" />
              <p>No watched folders yet</p>
              <p className="text-sm">Add folders from Quick Access, Drives, or Custom Path above</p>
            </div>
          ) : (
            <div className="space-y-2">
              {folders.map(folder => (
                <div key={folder.id} data-testid="watched-folder-item" className="p-3 bg-card border border-border rounded-lg space-y-2">
                  {editingFolderId === folder.id ? (
                    <div className="space-y-2">
                      <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
                        <input
                          type="text"
                          value={editPath}
                          onChange={(e) => setEditPath(e.target.value)}
                          placeholder="Folder Path"
                          className="px-2 py-1.5 bg-input border border-input rounded text-sm font-mono"
                        />
                        <input
                          type="text"
                          value={editLabel}
                          onChange={(e) => setEditLabel(e.target.value)}
                          placeholder="Optional Label"
                          className="px-2 py-1.5 bg-input border border-input rounded text-sm"
                        />
                      </div>
                      <div className="flex gap-2 justify-end">
                        <button
                          onClick={() => setEditingFolderId(null)}
                          className="px-2.5 py-1 bg-secondary text-secondary-foreground rounded text-xs"
                        >
                          Cancel
                        </button>
                        <button
                          onClick={() => handleSaveEdit(folder.id)}
                          className="px-2.5 py-1 bg-primary text-primary-foreground rounded text-xs"
                        >
                          Save
                        </button>
                      </div>
                    </div>
                  ) : (
                    <div className="flex items-center justify-between">
                      <div className="flex items-center gap-3 flex-1 min-w-0">
                        <FolderOpen className="w-5 h-5 text-muted-foreground" />
                        <div className="min-w-0">
                          <p className="font-medium truncate">{folder.label || folder.path}</p>
                          <p className="text-xs text-muted-foreground truncate">{folder.path}</p>
                        </div>
                      </div>
                      <div className="flex items-center gap-2 text-sm text-muted-foreground">
                        <span>{folder.file_count} files</span>
                        <span>•</span>
                        <span>{formatBytes(folder.total_size)}</span>
                        <span>•</span>
                        <span>{folder.enabled ? 'Enabled' : 'Disabled'}</span>
                        <span>•</span>
                        <span>Last scan: {folder.last_scan_at ? new Date(folder.last_scan_at).toLocaleString() : 'Never'}</span>
                        <button
                          onClick={() => {
                            setEditingFolderId(folder.id)
                            setEditPath(folder.path)
                            setEditLabel(folder.label || '')
                          }}
                          aria-label="Edit folder"
                          title="Edit path or label"
                          className="p-1 hover:bg-accent text-muted-foreground rounded"
                        >
                          <Pencil className="w-4 h-4" />
                        </button>
                        <button onClick={() => onRemove(folder.id)} aria-label="Remove folder" className="p-1 hover:bg-destructive/10 text-destructive rounded">
                          <Trash2 className="w-4 h-4" />
                        </button>
                      </div>
                    </div>
                  )}
                </div>
              ))}
            </div>
          )}
        </section>
      </div>
      
      {/* Folder Picker Modal */}
      {showFolderPicker && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/50">
          <div className="w-full max-w-4xl h-[80vh] bg-card rounded-lg shadow-xl border border-border overflow-hidden flex flex-col">
            <div className="p-4 border-b border-border flex items-center justify-between">
              <h3 className="text-lg font-semibold">Select Folder</h3>
              <button
                onClick={() => setShowFolderPicker(false)}
                aria-label="Close"
                className="p-2 rounded hover:bg-accent transition-colors"
              >
                <X className="w-5 h-5" />
              </button>
            </div>
            <DirectoryBrowserView
              mode="pick-folder"
              initialPath={pickerInitialPath}
              onFileSelect={() => {}}
              onFolderPick={(path) => {
                handlePickerAdd(path)
              }}
            />
          </div>
        </div>
      )}
    </div>
  )
}

function SearchView({ query, mode, onModeChange, onSearch, results, loading, error }: {
  query: string
  mode: SearchMode
  onModeChange: (mode: SearchMode) => void
  onSearch: (query: string) => void
  results: SearchResult[]
  loading: boolean
  error: string | null
}) {
  const { selectedFile, selectFile } = useFileInspectorStore()
  const { scope, setScope } = useSearchStore()
  return (
    <div className="flex-1 flex flex-col overflow-hidden">
      <div className="p-4 border-b border-border">
        <div className="flex items-center gap-4 flex-wrap">
          <SearchBar onSearch={onSearch} mode={mode} onModeChange={onModeChange} />
          <div className="flex items-center gap-1 bg-muted p-1 rounded-lg text-xs">
            <button
              onClick={() => { setScope('pc'); if (query.trim()) onSearch(query) }}
              className={`px-2.5 py-1 rounded ${scope === 'pc' ? 'bg-background shadow-sm font-medium' : 'text-muted-foreground hover:text-foreground'}`}
              title="Search Watched Folders plus live PC user files (Keyword/Hybrid)"
            >
              This PC + Watched
            </button>
            <button
              onClick={() => { setScope('watched'); if (query.trim()) onSearch(query) }}
              className={`px-2.5 py-1 rounded ${scope === 'watched' ? 'bg-background shadow-sm font-medium' : 'text-muted-foreground hover:text-foreground'}`}
              title="Search only indexed Watched Folders"
            >
              Watched Only
            </button>
          </div>
        </div>
        {mode === 'semantic' && scope === 'pc' && (
          <div className="mt-2 text-xs text-muted-foreground">
            Semantic mode searches indexed Watched Folders (embeddings required). Switch to Hybrid or Keyword to include unwatched PC files.
          </div>
        )}
        {error && (
          <div className="mt-2 p-2 bg-destructive/10 border border-destructive/20 rounded text-sm text-destructive">
            {error}
          </div>
        )}
      </div>
      
      <div className="flex-1 flex overflow-hidden">
        <div className="flex-1 overflow-y-auto p-4">
          {loading ? (
            <div className="text-center py-12 text-muted-foreground">Searching...</div>
          ) : query && results.length === 0 ? (
            <div className="text-center text-muted-foreground py-12">
              <Search className="w-12 h-12 mx-auto mb-4 opacity-50" />
              <p>No results found for "{query}"</p>
            </div>
          ) : (
            <div className="space-y-2">
              {results.map((result, i) => (
                <div
                  key={result.file_id || i}
                  onClick={() => selectFile(result)}
                  className={`p-3 bg-card border rounded-lg hover:bg-accent/50 transition-colors cursor-pointer ${
                    selectedFile?.file_id === result.file_id ? 'border-primary bg-primary/5' : 'border-border'
                  }`}
                >
                  <div className="flex items-start justify-between gap-4">
                    <div className="flex-1 min-w-0">
                      <p className="font-medium truncate">{result.name}</p>
                      <p className="text-xs text-muted-foreground truncate">{result.path}</p>
                      <div className="flex items-center gap-2 mt-1 text-xs text-muted-foreground">
                        <span>{formatBytes(result.size)}</span>
                        {result.extension && <span>• .{result.extension}</span>}
                        <span>• Modified: {new Date(result.modified).toLocaleString()}</span>
                        {result.category && <span>• {result.category}</span>}
                      </div>
                      {result.tags.length > 0 && (
                        <div className="flex flex-wrap gap-1 mt-2">
                          {result.tags.map(tag => (
                            <span key={tag} className="px-2 py-0.5 bg-primary/10 text-primary text-xs rounded">{tag}</span>
                          ))}
                        </div>
                      )}
                      {result.summary && (
                        <p className="text-sm text-muted-foreground mt-2 line-clamp-2">{result.summary}</p>
                      )}
                    </div>
                    <div className="flex items-center gap-2 text-right">
                      <span className="px-2 py-0.5 bg-muted rounded text-xs font-mono">
                        Score: {result.score.toFixed(3)}
                      </span>
                      {result.is_duplicate && (
                        <span className="px-2 py-0.5 bg-destructive/10 text-destructive text-xs rounded flex items-center gap-1">
                          <Copy className="w-3 h-3" /> Duplicate
                        </span>
                      )}
                    </div>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
        {selectedFile && (
          <div className="w-1/2 border-l border-border overflow-y-auto p-4">
            <FileInspectorCard file={selectedFile} />
          </div>
        )}
      </div>
    </div>
  )
}

function DuplicatesView({ groups, loading, error, onRefresh }: {
  groups: DuplicateGroup[]
  loading: boolean
  error: string | null
  onRefresh: () => void
}) {
  const [removingPath, setRemovingPath] = useState<string | null>(null)
  const [actionError, setActionError] = useState<string | null>(null)

  const handleRemoveDuplicate = async (path: string) => {
    setRemovingPath(path)
    setActionError(null)
    try {
      await executeActionPlan(
        {
          operations: [{ op_type: 'delete', source_path: path, reason: 'Remove duplicate to OS Trash' }],
          mode: 'move',
        },
        false
      )
      onRefresh()
    } catch (e) {
      setActionError(String(e))
    } finally {
      setRemovingPath(null)
    }
  }

  return (
    <div className="flex-1 flex flex-col overflow-hidden">
      <div className="p-4 border-b border-border flex items-center justify-between">
        <h2 className="text-lg font-semibold">Duplicate Center</h2>
        <button onClick={() => onRefresh()} disabled={loading} className="px-3 py-1 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1">
          <RefreshCw className="w-4 h-4" /> Refresh
        </button>
      </div>
      
      {(error || actionError) && (
        <div className="mx-4 mb-4 p-3 bg-destructive/10 border border-destructive/20 rounded text-sm text-destructive">
          {actionError || error}
        </div>
      )}
      
      <div className="flex-1 overflow-y-auto p-4">
        {loading ? (
          <div className="text-center py-12 text-muted-foreground">Loading duplicates...</div>
        ) : groups.length === 0 ? (
          <div className="text-center text-muted-foreground py-12">
            <Copy className="w-12 h-12 mx-auto mb-4 opacity-50" />
            <p>No duplicates found</p>
            <p className="text-sm">Your files are unique!</p>
          </div>
        ) : (
          <div className="space-y-4">
            {groups.map((group, i) => (
              <div key={i} className="bg-card border border-border rounded-lg overflow-hidden">
                <div className="p-3 bg-muted border-b border-border flex items-center justify-between">
                  <div className="flex items-center gap-3">
                    <span className="px-2 py-0.5 bg-primary/10 text-primary text-xs rounded">
                      Stage {group.stage} ({group.stage === 1 ? 'Exact' : group.stage === 2 ? 'Near' : 'Cross-format'})
                    </span>
                    <span className="text-sm text-muted-foreground">
                      {group.files.length} files • {formatBytes(group.reclaimable_bytes)} reclaimable
                    </span>
                  </div>
                  <ChevronRight className="w-4 h-4 text-muted-foreground" />
                </div>
                <div className="p-3 space-y-2">
                  {group.files.map((file, j) => (
                    <div key={j} className="flex items-center justify-between p-2 bg-muted/50 rounded">
                      <div className="flex items-center gap-3 flex-1 min-w-0">
                        {file.is_keeper && <span className="text-green-500 font-medium">✓ Keeper</span>}
                        <div className="min-w-0">
                          <p className="font-medium truncate">{file.name}</p>
                          <p className="text-xs text-muted-foreground truncate">{file.path}</p>
                        </div>
                      </div>
                      <div className="flex items-center gap-2 text-sm text-muted-foreground">
                        <span>{formatBytes(file.size)}</span>
                        {file.similarity !== undefined && (
                          <span className="px-2 py-0.5 bg-secondary rounded text-xs">
                            {Math.round(file.similarity * 100)}% similar
                          </span>
                        )}
                        {!file.is_keeper && (
                          <button
                            onClick={() => handleRemoveDuplicate(file.path)}
                            disabled={removingPath === file.path}
                            className="px-2 py-1 bg-destructive/10 text-destructive rounded text-xs hover:bg-destructive/20 disabled:opacity-50"
                          >
                            {removingPath === file.path ? 'Removing...' : 'Remove'}
                          </button>
                        )}
                      </div>
                    </div>
                  ))}
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  )
}

function StorageView({ stats, loading, error, onRefresh }: {
  stats: StorageStats | null
  loading: boolean
  error: string | null
  onRefresh: () => void
}) {
  return (
    <div className="flex-1 flex flex-col overflow-hidden">
      <div className="p-4 border-b border-border flex items-center justify-between">
        <h2 className="text-lg font-semibold">Storage Analyzer</h2>
        <button onClick={() => onRefresh()} disabled={loading} className="px-3 py-1 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1">
          <RefreshCw className="w-4 h-4" /> Refresh
        </button>
      </div>
      
      {error && (
        <div className="mx-4 mt-4 p-3 bg-destructive/10 border border-destructive/20 rounded text-sm text-destructive">
          {error}
        </div>
      )}
      
      <div className="flex-1 overflow-y-auto p-4">
        {loading ? (
          <div className="text-center py-12 text-muted-foreground">Loading storage stats...</div>
        ) : stats ? (
          <div className="space-y-6">
            <div className="grid grid-cols-1 md:grid-cols-4 gap-4">
              <StatCard label="Total Size" value={formatBytes(stats.total_size)} icon={<HardDrive className="w-5 h-5" />} />
              <StatCard label="Files" value={stats.file_count.toLocaleString()} icon={<Copy className="w-5 h-5" />} />
              <StatCard label="Folders" value={stats.folder_count.toLocaleString()} icon={<FolderOpen className="w-5 h-5" />} />
              <StatCard label="Reclaimable" value={formatBytes(stats.reclaimable_space)} icon={<Trash2 className="w-5 h-5" />} />
            </div>
            
            <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
              <div className="bg-card border border-border rounded-lg p-4">
                <h3 className="font-semibold mb-3">Largest Files</h3>
                <div className="space-y-2">
                  {stats.largest_files.slice(0, 10).map((file, i) => (
                    <div key={i} className="flex items-center justify-between text-sm">
                      <span className="truncate flex-1">{file.name}</span>
                      <span className="font-mono text-muted-foreground">{formatBytes(file.size)}</span>
                    </div>
                  ))}
                </div>
              </div>
              
              <div className="bg-card border border-border rounded-lg p-4">
                <h3 className="font-semibold mb-3">Largest Folders</h3>
                <div className="space-y-2">
                  {stats.largest_folders.slice(0, 10).map((folder, i) => (
                    <div key={i} className="flex items-center justify-between text-sm">
                      <span className="truncate flex-1">{folder.name}</span>
                      <span className="font-mono text-muted-foreground">{formatBytes(folder.size)} ({folder.file_count} files)</span>
                    </div>
                  ))}
                </div>
              </div>
            </div>
            
            <div className="bg-card border border-border rounded-lg p-4">
              <h3 className="font-semibold mb-3">Extension Breakdown</h3>
              <div className="space-y-2 max-h-64 overflow-y-auto">
                {stats.extension_breakdown.slice(0, 20).map((ext, i) => (
                  <div key={i} className="flex items-center justify-between text-sm">
                    <span>.{ext.extension}</span>
                    <div className="flex items-center gap-2">
                      <span className="text-muted-foreground">{ext.count} files</span>
                      <span className="font-mono">{formatBytes(ext.total_size)}</span>
                    </div>
                  </div>
                ))}
              </div>
            </div>
          </div>
        ) : (
          <div className="text-center text-muted-foreground py-12">
            <HardDrive className="w-12 h-12 mx-auto mb-4 opacity-50" />
            <p>No storage data available</p>
          </div>
        )}
      </div>
    </div>
  )
}

function StatCard({ label, value, icon }: { label: string; value: string; icon: React.ReactNode }) {
  return (
    <div className="bg-card border border-border rounded-lg p-4">
      <div className="flex items-center gap-2 mb-2">
        <span className="text-muted-foreground">{icon}</span>
        <span className="text-sm text-muted-foreground">{label}</span>
      </div>
      <div className="text-2xl font-bold">{value}</div>
    </div>
  )
}

function formatDurationMs(ms: number): string {
  const totalSec = Math.max(0, Math.round(ms / 1000))
  const mins = Math.floor(totalSec / 60)
  const secs = totalSec % 60
  return mins > 0 ? `${mins}m ${secs}s` : `${secs}s`
}

function ClustersView({ clusters, loading, error, mlInitialized, onRefresh, onReindex, onExplore }: {
  clusters: ClusterInfo[]
  loading: boolean
  error: string | null
  mlInitialized: boolean
  onRefresh: () => void
  onReindex: () => Promise<MlReindexResult>
  onExplore: (cluster: ClusterInfo) => void
}) {
  const [indexing, setIndexing] = useState(false)
  const { reindexProgress, lastReindexResult } = useMlPipelineStore()
  const { clearAll, deleteMany, createWithParams } = useClustersStore()
  const { folders: watchedFolders } = useWatchedFoldersStore()
  const [expandedClusters, setExpandedClusters] = useState<Set<number>>(new Set())
  const [selectedClusterIds, setSelectedClusterIds] = useState<Set<number>>(new Set())
  const [showCustomWorkflow, setShowCustomWorkflow] = useState(false)
  const [selectedFolderIds, setSelectedFolderIds] = useState<Set<number>>(new Set())
  const [minClusterSize, setMinClusterSize] = useState<number>(2)
  const [maxClusters, setMaxClusters] = useState<string>('')
  const [showFolderSelectModal, setShowFolderSelectModal] = useState(false)
  const [exploringCluster, setExploringCluster] = useState<ClusterInfo | null>(null)
  const [clusterFiles, setClusterFiles] = useState<SearchResult[]>([])
  const [loadingClusterFiles, setLoadingClusterFiles] = useState(false)
  const { selectFile } = useFileInspectorStore()

  const indexedWatchedFolders = watchedFolders.filter(f => f.file_count > 0)

  const handleOpenCluster = async (cluster: ClusterInfo) => {
    setExploringCluster(cluster)
    setLoadingClusterFiles(true)
    try {
      const files = await getClusterFiles(cluster.id)
      setClusterFiles(files)
    } catch {
      onExplore(cluster)
    } finally {
      setLoadingClusterFiles(false)
    }
  }

  const handleGenerateForFolder = async (folderId: number) => {
    if (indexing) return
    setShowFolderSelectModal(false)
    setIndexing(true)
    try {
      try {
        await createWithParams([folderId], minClusterSize, maxClusters.trim() ? Number(maxClusters) : undefined)
      } catch {
        // Ensure embeddings exist for newly scanned files, then cluster the selected folder
        await onReindex()
        await createWithParams([folderId], minClusterSize, maxClusters.trim() ? Number(maxClusters) : undefined)
      }
    } finally {
      setIndexing(false)
    }
  }

  const handleGenerate = async () => {
    if (indexing) return
    setShowFolderSelectModal(true)
  }

  const handleCustomCreate = async () => {
    if (indexing) return
    setIndexing(true)
    try {
      const fids = selectedFolderIds.size > 0 ? Array.from(selectedFolderIds) : undefined
      const maxC = maxClusters.trim() ? Number(maxClusters) : undefined
      await createWithParams(fids, minClusterSize, maxC)
      setShowCustomWorkflow(false)
    } finally {
      setIndexing(false)
    }
  }

  const handleDeleteSelected = async () => {
    if (selectedClusterIds.size === 0) return
    await deleteMany(Array.from(selectedClusterIds))
    setSelectedClusterIds(new Set())
  }
  
  // Build hierarchy from flat clusters array
  const buildHierarchy = (clusters: ClusterInfo[]) => {
    const clusterMap = new Map<number, ClusterInfo & { children: (ClusterInfo & { children: any[] })[] }>()
    const roots: (ClusterInfo & { children: any[] })[] = []
    
    // First pass: create nodes with children array
    clusters.forEach(c => {
      clusterMap.set(c.id, { ...c, children: [] })
    })
    
    // Second pass: build tree
    clusters.forEach(c => {
      const node = clusterMap.get(c.id)!
      if (c.parent_cluster_id && clusterMap.has(c.parent_cluster_id)) {
        clusterMap.get(c.parent_cluster_id)!.children.push(node)
      } else {
        roots.push(node)
      }
    })
    
    return roots
  }
  
  const hierarchy = buildHierarchy(clusters)
  
  const renderClusterNode = (cluster: ClusterInfo & { children: any[] }, depth: number = 0) => {
    const isExpanded = expandedClusters.has(cluster.id)
    const hasChildren = cluster.children.length > 0
    
    return (
      <div key={cluster.id} style={{ marginLeft: depth * 24 }}>
        <div className="bg-card border border-border rounded-lg p-4 hover:border-primary/50 transition-colors">
          <div className="flex items-start justify-between mb-3">
            <div className="flex items-center gap-2">
              {hasChildren ? (
                <button
                  onClick={(e) => {
                    e.stopPropagation()
                    setExpandedClusters(prev => {
                      const next = new Set(prev)
                      if (next.has(cluster.id)) next.delete(cluster.id)
                      else next.add(cluster.id)
                      return next
                    })
                  }}
                  className="p-1 rounded hover:bg-accent transition-colors"
                >
                  {isExpanded ? <ChevronRight className="w-4 h-4" /> : <ChevronRight className="w-4 h-4 rotate-270" />}
                </button>
              ) : (
                <span className="w-6" />
              )}
              <input
                type="checkbox"
                checked={selectedClusterIds.has(cluster.id)}
                onChange={(e) => {
                  setSelectedClusterIds(prev => {
                    const next = new Set(prev)
                    if (e.target.checked) next.add(cluster.id)
                    else next.delete(cluster.id)
                    return next
                  })
                }}
                aria-label={`Select ${cluster.label}`}
                className="w-4 h-4 rounded border-input"
              />
              <h3 className="font-semibold">{cluster.label || `Cluster ${cluster.id}`}</h3>
              {cluster.is_user_renamed && <span className="px-1.5 py-0.5 bg-primary/10 text-primary text-xs rounded">Custom</span>}
              {cluster.virtual_folder_id && <span className="px-1.5 py-0.5 bg-blue-500/10 text-blue-500 text-xs rounded">Virtual</span>}
            </div>
            <button
              onClick={() => deleteMany([cluster.id])}
              aria-label={`Delete ${cluster.label}`}
              title="Delete Smart Folder"
              className="p-1 hover:bg-destructive/10 text-destructive rounded"
            >
              <Trash2 className="w-4 h-4" />
            </button>
          </div>
          <p className="text-sm text-muted-foreground mb-3">{cluster.file_count} files</p>
          <div className="flex flex-wrap gap-1 mb-3">
            {cluster.keywords.slice(0, 5).map((keyword, j) => (
              <span key={j} className="px-2 py-0.5 bg-secondary rounded text-xs">{keyword}</span>
            ))}
          </div>
          <div className="flex gap-2">
            <button onClick={() => handleOpenCluster(cluster)} className="flex-1 px-3 py-1 bg-primary text-primary-foreground rounded text-sm hover:bg-primary/90">
              Explore
            </button>
            {hasChildren && (
              <button
                onClick={() => {
                  setExpandedClusters(prev => {
                    const next = new Set(prev)
                    if (next.has(cluster.id)) next.delete(cluster.id)
                    else next.add(cluster.id)
                    return next
                  })
                }}
                className="px-2 py-1 bg-secondary text-secondary-foreground rounded text-xs hover:bg-secondary/90"
              >
                {isExpanded ? 'Collapse' : 'Expand'}
              </button>
            )}
          </div>
        </div>
        {isExpanded && hasChildren && (
          <div className="mt-2">
            {cluster.children.map(child => renderClusterNode(child, depth + 1))}
          </div>
        )}
      </div>
    )
  }
  
  const reindexPct = Math.min(100, Math.max(0, Math.round(reindexProgress?.percent ?? 0)))
  return (
    <div className="flex-1 flex flex-col overflow-hidden">
      <div className="p-4 border-b border-border flex items-center justify-between flex-wrap gap-2">
        <h2 className="text-lg font-semibold">Smart Folders (Clusters)</h2>
        <div className="flex gap-2 flex-wrap">
          <button
            onClick={handleGenerate}
            disabled={loading || indexing || !mlInitialized}
            className="px-3 py-1 bg-primary text-primary-foreground rounded text-sm flex items-center gap-1 disabled:opacity-50"
          >
            <Brain className="w-4 h-4" /> {indexing ? 'Indexing & Clustering...' : 'Generate Smart Folders'}
          </button>
          <button
            onClick={() => setShowCustomWorkflow(v => !v)}
            disabled={loading || indexing}
            className="px-3 py-1 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1 disabled:opacity-50"
          >
            Custom Params
          </button>
          {selectedClusterIds.size > 0 && (
            <button
              onClick={handleDeleteSelected}
              disabled={loading}
              className="px-3 py-1 bg-destructive text-destructive-foreground rounded text-sm flex items-center gap-1 disabled:opacity-50"
            >
              <Trash2 className="w-4 h-4" /> Delete ({selectedClusterIds.size})
            </button>
          )}
          {clusters.length > 0 && (
            <button
              onClick={() => clearAll()}
              disabled={loading || indexing}
              className="px-3 py-1 bg-destructive/10 text-destructive border border-destructive/20 rounded text-sm hover:bg-destructive/20 disabled:opacity-50"
            >
              Reset Smart Folders
            </button>
          )}
          <button onClick={() => onRefresh()} disabled={loading} className="px-3 py-1 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1">
            <RefreshCw className="w-4 h-4" /> Refresh
          </button>
        </div>
      </div>

      {showCustomWorkflow && (
        <div className="mx-4 mt-4 p-4 bg-card border border-border rounded-lg space-y-3 text-sm">
          <div className="flex items-center justify-between">
            <h3 className="font-medium">Cluster Creation Parameters</h3>
            <button onClick={() => setShowCustomWorkflow(false)} className="text-xs text-muted-foreground hover:text-foreground">Close</button>
          </div>
          {watchedFolders.length > 0 && (
            <div>
              <p className="text-xs text-muted-foreground mb-1">Filter by Watched Folders (leave unchecked for all):</p>
              <div className="flex flex-wrap gap-2">
                {watchedFolders.map(wf => (
                  <label key={wf.id} className="flex items-center gap-1.5 text-xs bg-muted px-2 py-1 rounded cursor-pointer">
                    <input
                      type="checkbox"
                      checked={selectedFolderIds.has(wf.id)}
                      onChange={(e) => {
                        setSelectedFolderIds(prev => {
                          const next = new Set(prev)
                          if (e.target.checked) next.add(wf.id)
                          else next.delete(wf.id)
                          return next
                        })
                      }}
                    />
                    {wf.label || wf.path}
                  </label>
                ))}
              </div>
            </div>
          )}
          <div className="flex items-center gap-4 flex-wrap">
            <label className="flex items-center gap-2 text-xs">
              Min Cluster Size:
              <input
                type="number"
                min={2}
                max={20}
                value={minClusterSize}
                onChange={(e) => setMinClusterSize(Math.max(2, Number(e.target.value) || 2))}
                className="w-16 px-2 py-1 bg-input border border-input rounded"
              />
            </label>
            <label className="flex items-center gap-2 text-xs">
              Max Clusters (optional):
              <input
                type="number"
                min={2}
                max={50}
                value={maxClusters}
                onChange={(e) => setMaxClusters(e.target.value)}
                placeholder="Auto"
                className="w-20 px-2 py-1 bg-input border border-input rounded"
              />
            </label>
            <button
              onClick={handleCustomCreate}
              disabled={indexing || !mlInitialized}
              className="px-3 py-1 bg-primary text-primary-foreground rounded text-xs font-medium disabled:opacity-50"
            >
              Create Smart Folders
            </button>
          </div>
        </div>
      )}

      {reindexProgress && (
        <div className="mx-4 mt-4 p-3 bg-primary/10 border border-primary/20 rounded text-sm space-y-2">
          <div className="flex items-center justify-between gap-4">
            <div className="flex items-center gap-2 min-w-0">
              <RefreshCw className="w-4 h-4 animate-spin text-primary shrink-0" />
              <span className="font-medium">
                {reindexProgress.phase === 'clustering'
                  ? 'Grouping into Smart Folders...'
                  : `Indexing files (${reindexProgress.processed} / ${reindexProgress.total})...`}
              </span>
              {reindexProgress.current_file && (
                <span className="text-muted-foreground truncate">{reindexProgress.current_file}</span>
              )}
            </div>
            <div className="flex items-center gap-3 shrink-0 text-xs text-muted-foreground">
              <span>Elapsed: {formatDurationMs(reindexProgress.elapsed_ms)}</span>
              {reindexProgress.eta_ms != null && reindexProgress.eta_ms > 0 && (
                <span>ETA: ~{formatDurationMs(reindexProgress.eta_ms)}</span>
              )}
              <span className="font-mono font-semibold text-sm text-primary">{reindexPct}%</span>
            </div>
          </div>
          <div className="w-full h-2 bg-muted rounded-full overflow-hidden">
            <div
              className="h-full bg-primary transition-all duration-200"
              style={{ width: `${reindexPct}%` }}
            />
          </div>
        </div>
      )}

      {!reindexProgress && lastReindexResult && (
        <div className="mx-4 mt-4 p-2.5 bg-muted/60 border border-border rounded text-xs text-muted-foreground flex items-center justify-between">
          <span>
            Last indexing run: processed {lastReindexResult.files_processed} files ({lastReindexResult.chunks_embedded} chunks) in {formatDurationMs(lastReindexResult.duration_ms)} — {lastReindexResult.clusters_created} Smart Folders created.
          </span>
        </div>
      )}
      
      {error && (
        <div className="mx-4 mt-4 p-3 bg-destructive/10 border border-destructive/20 rounded text-sm text-destructive">
          {error}
        </div>
      )}
      
      <div className="flex-1 flex overflow-hidden">
        <div className="flex-1 overflow-y-auto p-4">
          {loading ? (
            <div className="text-center py-12 text-muted-foreground">Loading clusters...</div>
          ) : clusters.length === 0 ? (
            <div className="text-center text-muted-foreground py-12 space-y-2">
              <Brain className="w-12 h-12 mx-auto mb-2 opacity-50" />
              <p>No smart folders yet</p>
              <p className="text-sm">Scan your watched folders, then click "Generate Smart Folders" above and select an indexed folder.</p>
            </div>
          ) : (
            <div className="space-y-2">
              {hierarchy.map((cluster) => renderClusterNode(cluster, 0))}
            </div>
          )}
        </div>

        {exploringCluster && (
          <div className="w-96 border-l border-border bg-card flex flex-col overflow-hidden">
            <div className="p-3 border-b border-border flex items-center justify-between">
              <div className="min-w-0">
                <h3 className="font-semibold text-sm truncate">{exploringCluster.label}</h3>
                <p className="text-xs text-muted-foreground">
                  {loadingClusterFiles ? 'Loading...' : `${clusterFiles.length} files`}
                </p>
              </div>
              <button
                onClick={() => {
                  setExploringCluster(null)
                  setClusterFiles([])
                }}
                aria-label="Close cluster contents"
                className="p-1 rounded hover:bg-accent"
              >
                <X className="w-4 h-4" />
              </button>
            </div>
            <div className="flex-1 overflow-y-auto p-3 space-y-2">
              {loadingClusterFiles ? (
                <div className="text-center py-8 text-muted-foreground text-sm">Loading cluster files...</div>
              ) : clusterFiles.length === 0 ? (
                <div className="text-center py-8 text-muted-foreground text-sm">No files assigned to this cluster.</div>
              ) : (
                clusterFiles.map(file => (
                  <div
                    key={file.file_id}
                    onClick={() => selectFile(file)}
                    className="p-2.5 border border-border rounded-lg hover:bg-accent/50 cursor-pointer space-y-1"
                  >
                    <p className="font-medium text-sm truncate">{file.name}</p>
                    <p className="text-xs text-muted-foreground truncate">{file.path}</p>
                    <div className="flex items-center justify-between text-xs text-muted-foreground">
                      <span>{formatBytes(file.size)}</span>
                      <div className="flex gap-1">
                        <button
                          onClick={(e) => {
                            e.stopPropagation()
                            openFileInOs(file.path)
                          }}
                          className="p-1 hover:bg-accent rounded"
                          title="Open file"
                        >
                          <ExternalLink className="w-3.5 h-3.5" />
                        </button>
                        <button
                          onClick={(e) => {
                            e.stopPropagation()
                            revealInOsExplorer(file.path)
                          }}
                          className="p-1 hover:bg-accent rounded"
                          title="Reveal in Explorer"
                        >
                          <FolderOpen className="w-3.5 h-3.5" />
                        </button>
                      </div>
                    </div>
                  </div>
                ))
              )}
            </div>
          </div>
        )}
      </div>

      {/* Select Indexed Folder Modal */}
      {showFolderSelectModal && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/50">
          <div className="w-full max-w-md bg-card border border-border rounded-lg shadow-xl p-5 space-y-4">
            <div className="flex items-center justify-between">
              <h3 className="text-lg font-semibold">Select Indexed Folder</h3>
              <button
                onClick={() => setShowFolderSelectModal(false)}
                aria-label="Close"
                className="p-1 rounded hover:bg-accent"
              >
                <X className="w-4 h-4" />
              </button>
            </div>
            <p className="text-sm text-muted-foreground">
              Choose an indexed Watched Folder to organize into a dedicated Smart Folder with semantic clusters:
            </p>
            {indexedWatchedFolders.length === 0 ? (
              <div className="p-4 bg-muted/50 rounded-lg text-sm text-muted-foreground text-center">
                No indexed watched folders found. Add and scan a folder in Watched Folders first.
              </div>
            ) : (
              <div className="space-y-2 max-h-64 overflow-y-auto">
                {indexedWatchedFolders.map(wf => (
                  <button
                    key={wf.id}
                    onClick={() => handleGenerateForFolder(wf.id)}
                    className="w-full text-left p-3 border border-border rounded-lg hover:bg-accent transition-colors flex items-center justify-between"
                  >
                    <div className="min-w-0">
                      <p className="font-medium text-sm truncate">{wf.label || wf.path}</p>
                      <p className="text-xs text-muted-foreground truncate">{wf.path}</p>
                    </div>
                    <span className="text-xs text-muted-foreground shrink-0 ml-2">{wf.file_count} files</span>
                  </button>
                ))}
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  )
}

function HistoryView({ history, loading, error, onRefresh }: {
  history: ActionHistoryEntry[]
  loading: boolean
  error: string | null
  onRefresh: () => void
}) {
  const [rollingBackId, setRollingBackId] = useState<string | null>(null)
  const [rollbackError, setRollbackError] = useState<string | null>(null)

  const handleRollback = async (txId: string) => {
    setRollingBackId(txId)
    setRollbackError(null)
    try {
      await rollbackAction(txId)
      onRefresh()
    } catch (e) {
      setRollbackError(String(e))
    } finally {
      setRollingBackId(null)
    }
  }

  return (
    <div className="flex-1 flex flex-col overflow-hidden">
      <div className="p-4 border-b border-border flex items-center justify-between">
        <h2 className="text-lg font-semibold">Action History</h2>
        <button onClick={() => onRefresh()} disabled={loading} className="px-3 py-1 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1">
          <RefreshCw className="w-4 h-4" /> Refresh
        </button>
      </div>
      
      {(error || rollbackError) && (
        <div className="mx-4 mb-4 p-3 bg-destructive/10 border border-destructive/20 rounded text-sm text-destructive">
          {rollbackError || error}
        </div>
      )}
      
      <div className="flex-1 overflow-y-auto p-4">
        {loading ? (
          <div className="text-center py-12 text-muted-foreground">Loading history...</div>
        ) : history.length === 0 ? (
          <div className="text-center text-muted-foreground py-12">
            <History className="w-12 h-12 mx-auto mb-4 opacity-50" />
            <p>No action history yet</p>
          </div>
        ) : (
          <div className="space-y-2">
            {history.map((entry, i) => (
              <div key={entry.tx_id || i} className="p-3 bg-card border border-border rounded-lg">
                <div className="flex items-center justify-between gap-3">
                  <div>
                    <p className="font-medium">{entry.summary}</p>
                    <p className="text-xs text-muted-foreground">
                      {entry.operation_count} operations • {new Date(entry.timestamp).toLocaleString()}
                    </p>
                  </div>
                  <div className="flex items-center gap-2">
                    <span className={`px-2 py-0.5 rounded text-xs ${
                      entry.status === 'completed' ? 'bg-green-100 text-green-800' :
                      entry.status === 'rolled_back' ? 'bg-yellow-100 text-yellow-800' :
                      'bg-red-100 text-red-800'
                    }`}>
                      {entry.status}
                    </span>
                    {entry.status === 'completed' && (
                      <button
                        onClick={() => handleRollback(entry.tx_id)}
                        disabled={rollingBackId === entry.tx_id}
                        className="px-2 py-1 bg-secondary text-secondary-foreground rounded text-xs hover:bg-secondary/90 disabled:opacity-50"
                      >
                        {rollingBackId === entry.tx_id ? 'Rolling back...' : 'Rollback'}
                      </button>
                    )}
                  </div>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  )
}

function TriageView({ 
  folders, 
  loading, 
  error, 
  onRefresh, 
  onAnalyze,
  suggestions,
  suggestionsLoading,
  onExecute 
}: { 
  folders: TriageFolder[]
  loading: boolean
  error: string | null
  onRefresh: () => void
  onAnalyze: (path: string) => Promise<void>
  suggestions: TriageSuggestion[]
  suggestionsLoading: boolean
  onExecute: (actions: TriageAction[]) => Promise<void>
}) {
  const [selectedFolder, setSelectedFolder] = useState<TriageFolder | null>(null)
  const [selectedSuggestions, setSelectedSuggestions] = useState<Set<number>>(new Set())
  const [showExecuteDialog, setShowExecuteDialog] = useState(false)
  
  const handleFolderClick = async (folder: TriageFolder) => {
    setSelectedFolder(folder)
    await onAnalyze(folder.path)
  }
  
  const toggleSuggestion = (index: number) => {
    const newSet = new Set(selectedSuggestions)
    if (newSet.has(index)) {
      newSet.delete(index)
    } else {
      newSet.add(index)
    }
    setSelectedSuggestions(newSet)
  }
  
  const handleExecute = async () => {
    const actions = Array.from(selectedSuggestions).map(i => ({
      file_id: suggestions[i].file_id,
      file_name: suggestions[i].file_name,
      file_path: suggestions[i].file_path,
      action: suggestions[i].action,
      target_folder: suggestions[i].target_folder,
    }))
    try {
      await onExecute(actions)
      setSelectedSuggestions(new Set())
      setSelectedFolder(null)
      onRefresh()
    } finally {
      setShowExecuteDialog(false)
    }
  }
  
  const getActionIcon = (action: string) => {
    switch (action) {
      case 'move': return <Move className="w-4 h-4" />
      case 'delete': return <Trash2 className="w-4 h-4" />
      case 'archive': return <Archive className="w-4 h-4" />
      case 'tag': return <Tag className="w-4 h-4" />
      default: return <Check className="w-4 h-4" />
    }
  }
  
  const getActionColor = (action: string) => {
    switch (action) {
      case 'move': return 'text-blue-500 bg-blue-500/10'
      case 'delete': return 'text-red-500 bg-red-500/10'
      case 'archive': return 'text-amber-500 bg-amber-500/10'
      case 'tag': return 'text-purple-500 bg-purple-500/10'
      default: return 'text-green-500 bg-green-500/10'
    }
  }
  
  return (
    <div className="flex-1 flex flex-col overflow-hidden">
      <div className="p-4 border-b border-border flex items-center justify-between">
        <h2 className="text-lg font-semibold flex items-center gap-2">
          <Zap className="w-5 h-5" />
          Auto Triage Wizard
        </h2>
        <button onClick={() => onRefresh()} disabled={loading} className="px-3 py-1 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1">
          <RefreshCw className="w-4 h-4" /> Refresh
        </button>
      </div>
      
      {error && (
        <div className="mx-4 mt-4 p-3 bg-destructive/10 border border-destructive/20 rounded text-sm text-destructive">
          {error}
        </div>
      )}
      
      <div className="flex-1 flex overflow-hidden">
        {/* Left panel - Messy folders */}
        <div className="w-80 border-r border-border flex flex-col overflow-hidden">
          <div className="p-3 border-b border-border bg-muted/50">
            <h3 className="font-medium text-sm">Messy Folders</h3>
            <p className="text-xs text-muted-foreground">{folders.length} folders detected</p>
          </div>
          
          {loading ? (
            <div className="flex-1 flex items-center justify-center text-muted-foreground">
              <RefreshCw className="w-8 h-8 animate-spin" />
            </div>
          ) : folders.length === 0 ? (
            <div className="flex-1 flex items-center justify-center text-muted-foreground p-4">
              <div className="text-center">
                <Zap className="w-12 h-12 mx-auto mb-4 opacity-50" />
                <p>No messy folders found</p>
                <p className="text-sm">Your folders are well organized!</p>
              </div>
            </div>
          ) : (
            <div className="flex-1 overflow-y-auto p-3 space-y-2">
              {folders.map((folder, i) => (
                <div
                  key={i}
                  onClick={() => handleFolderClick(folder)}
                  className={`p-3 bg-card border border-border rounded-lg cursor-pointer transition-all ${
                    selectedFolder?.path === folder.path
                      ? 'border-primary bg-primary/5'
                      : 'hover:border-primary/50 hover:bg-accent/50'
                  }`}
                >
                  <div className="flex items-start justify-between gap-2 mb-2">
                    <div className="flex-1 min-w-0">
                      <p className="font-medium truncate">{folder.name}</p>
                      <p className="text-xs text-muted-foreground truncate">{folder.path}</p>
                    </div>
                    <div className={`px-2 py-0.5 rounded text-xs font-mono ${folder.score > 0.7 ? 'bg-red-500/10 text-red-500' : folder.score > 0.4 ? 'bg-yellow-500/10 text-yellow-500' : 'bg-green-500/10 text-green-500'}`}>
                      {(folder.score * 100).toFixed(0)}%
                    </div>
                  </div>
                  <div className="flex flex-wrap gap-1 text-xs text-muted-foreground">
                    <span>{folder.file_count} files</span>
                    <span>•</span>
                    <span>{formatBytes(folder.total_size)}</span>
                    <span>•</span>
                    <span>{folder.extension_count} types</span>
                    {folder.duplicate_count > 0 && (
                      <>
                        <span>•</span>
                        <span className="text-orange-500">{folder.duplicate_count} duplicates</span>
                      </>
                    )}
                  </div>
                  <div className="flex flex-wrap gap-1 mt-2">
                    {folder.reasons.slice(0, 3).map((reason, j) => (
                      <span key={j} className="px-1.5 py-0.5 bg-muted rounded text-[10px]">{reason}</span>
                    ))}
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
        
        {/* Right panel - Suggestions */}
        <div className="flex-1 flex flex-col overflow-hidden">
          {selectedFolder ? (
            <>
              <div className="p-4 border-b border-border bg-muted/50">
                <div className="flex items-center justify-between">
                  <div>
                    <h3 className="font-medium">Analyzing: {selectedFolder.name}</h3>
                    <p className="text-sm text-muted-foreground">
                      {selectedFolder.file_count} files • {formatBytes(selectedFolder.total_size)}
                    </p>
                  </div>
                  <div className="flex items-center gap-2">
                    <span className={`px-2 py-0.5 rounded text-xs font-mono ${getActionColor(selectedSuggestions.size > 0 ? 'move' : 'keep')}`}>
                      {selectedSuggestions.size} selected
                    </span>
                    {selectedSuggestions.size > 0 && (
                      <button 
                        onClick={() => setShowExecuteDialog(true)}
                        className="px-3 py-1 bg-primary text-primary-foreground rounded text-sm flex items-center gap-1"
                      >
                        <Zap className="w-4 h-4" /> Apply
                      </button>
                    )}
                  </div>
                </div>
              </div>
              
              {suggestionsLoading ? (
                <div className="flex-1 flex items-center justify-center text-muted-foreground">
                  <RefreshCw className="w-8 h-8 animate-spin" />
                </div>
              ) : suggestions.length === 0 ? (
                <div className="flex-1 flex items-center justify-center text-muted-foreground p-4">
                  <div className="text-center">
                    <Check className="w-12 h-12 mx-auto mb-4 opacity-50 text-green-500" />
                    <p>No actions needed for this folder</p>
                    <p className="text-sm">All files are well organized!</p>
                  </div>
                </div>
              ) : (
                <div className="flex-1 overflow-y-auto p-4">
                  <div className="space-y-2 max-h-[calc(100%-120px)]">
                    {suggestions.map((suggestion, i) => (
                      <div
                        key={i}
                        onClick={() => toggleSuggestion(i)}
                        className={`p-3 bg-card border border-border rounded-lg cursor-pointer transition-all ${
                          selectedSuggestions.has(i)
                            ? 'border-primary bg-primary/5 ring-1 ring-primary'
                            : 'hover:border-primary/50 hover:bg-accent/50'
                        }`}
                      >
                        <div className="flex items-start justify-between gap-3">
                          <div className="flex items-center gap-3 flex-1 min-w-0">
                            <div className={`p-1.5 rounded ${getActionColor(suggestion.action)}`}>
                              {getActionIcon(suggestion.action)}
                            </div>
                            <div className="min-w-0">
                              <p className="font-medium truncate">{suggestion.file_name}</p>
                              <p className="text-xs text-muted-foreground truncate">{suggestion.file_path}</p>
                              <div className="flex items-center gap-2 mt-1 text-xs text-muted-foreground">
                                <span>{formatBytes(suggestion.file_size)}</span>
                                {suggestion.target_folder && (
                                  <span className={`px-1.5 py-0.5 rounded ${getActionColor(suggestion.action)}`}>
                                    → {suggestion.target_folder}
                                  </span>
                                )}
                              </div>
                            </div>
                          </div>
                          <div className="flex items-center gap-2 text-right">
                            <span className={`px-2 py-0.5 rounded text-xs font-mono ${getActionColor(suggestion.action)}`}>
                              {(suggestion.confidence * 100).toFixed(0)}%
                            </span>
                            <input
                              type="checkbox"
                              checked={selectedSuggestions.has(i)}
                              onClick={(e) => e.stopPropagation()}
                              onChange={() => toggleSuggestion(i)}
                              className="w-4 h-4 rounded border-input text-primary focus:ring-primary"
                            />
                          </div>
                        </div>
                        <p className="text-xs text-muted-foreground mt-2 ml-9">{suggestion.reason}</p>
                      </div>
                    ))}
                  </div>
                </div>
              )}
            </>
          ) : (
            <div className="flex-1 flex items-center justify-center text-muted-foreground p-4">
              <div className="text-center">
                <Zap className="w-12 h-12 mx-auto mb-4 opacity-50" />
                <p>Select a folder to analyze</p>
                <p className="text-sm">Click on a messy folder from the left panel</p>
              </div>
            </div>
          )}
        </div>
      </div>
      
      {/* Execute confirmation dialog */}
      {showExecuteDialog && selectedSuggestions.size > 0 && (
        <div className="fixed inset-0 bg-black/50 flex items-center justify-center z-50">
          <div className="bg-card rounded-lg p-6 w-full max-w-md mx-4">
            <h3 className="text-lg font-semibold mb-4 flex items-center gap-2">
              <AlertTriangle className="w-5 h-5 text-yellow-500" />
              Confirm Actions
            </h3>
            <p className="text-sm text-muted-foreground mb-4">
              Apply {selectedSuggestions.size} action(s) to {selectedFolder?.name}?
            </p>
            <div className="max-h-48 overflow-y-auto mb-4 space-y-2">
              {Array.from(selectedSuggestions).map(i => {
                const s = suggestions[i]
                return (
                  <div key={i} className="flex items-center justify-between p-2 bg-muted rounded text-sm">
                    <span className={`flex items-center gap-2 ${getActionColor(s.action)}`}>
                      {getActionIcon(s.action)}
                      {s.action}
                    </span>
                    <span className="truncate flex-1 mx-2">{s.file_name}</span>
                    {s.target_folder && <span className="text-xs text-muted-foreground">→ {s.target_folder}</span>}
                  </div>
                )
              })}
            </div>
            <div className="flex justify-end gap-2">
              <button 
                onClick={() => setShowExecuteDialog(false)}
                className="px-4 py-2 bg-secondary text-secondary-foreground rounded"
              >
                Cancel
              </button>
              <button 
                onClick={handleExecute}
                className="px-4 py-2 bg-primary text-primary-foreground rounded"
              >
                Apply Actions
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  )
}

function SettingsView({ 
  settings, 
  loading, 
  error, 
  onSave, 
  mlStatus, 
  onInitMl, 
  onReindex,
  settingsTab,
  onSettingsTabChange,
}: { 
  settings: SettingsType | null
  loading: boolean
  error: string | null
  onSave: (request: Partial<SettingsType>) => Promise<void>
  mlStatus: MlPipelineStatus | null
  onInitMl: () => void
  onReindex: () => void
  settingsTab: 'general' | 'diagnostics'
  onSettingsTabChange: (tab: 'general' | 'diagnostics') => void
}) {
  const [modelProfile, setModelProfile] = useState(settings?.model_profile || 'standard')
  const [ocrEnabled, setOcrEnabled] = useState(settings?.ocr_enabled || false)
  const [llmEndpoint, setLlmEndpoint] = useState(settings?.local_llm_endpoint || '')
  const [excludedFolders, setExcludedFolders] = useState(settings?.excluded_folders?.join('\n') || '')
  const [explorerIntegration, setExplorerIntegration] = useState<{ registered: boolean; portable_mode: boolean } | null>(null)
  const [explorerLoading, setExplorerLoading] = useState(false)

  useEffect(() => {
    if (settings) {
      setModelProfile(settings.model_profile || 'standard')
      setOcrEnabled(settings.ocr_enabled || false)
      setLlmEndpoint(settings.local_llm_endpoint || '')
      setExcludedFolders(settings.excluded_folders?.join('\n') || '')
    }
  }, [settings])

  // Fetch explorer integration status
  useEffect(() => {
    const fetchStatus = async () => {
      setExplorerLoading(true)
      try {
        const status = await getExplorerIntegrationStatus()
        setExplorerIntegration(status)
      } catch (e) {
        console.error('Failed to fetch explorer integration status:', e)
      } finally {
        setExplorerLoading(false)
      }
    }
    fetchStatus()
  }, [])

  const handleExplorerToggle = async (enabled: boolean) => {
    setExplorerLoading(true)
    try {
      const status = await setExplorerIntegrationApi(enabled)
      setExplorerIntegration(status)
    } catch (e) {
      console.error('Failed to toggle explorer integration:', e)
    } finally {
      setExplorerLoading(false)
    }
  }

  const tabClass = (tab: 'general' | 'diagnostics') =>
    `px-3 py-2 rounded-sm text-sm font-medium transition-colors ${
      settingsTab === tab
        ? 'bg-primary text-primary-foreground'
        : 'text-muted-foreground hover:bg-accent'
    }`
  
  if (settingsTab === 'diagnostics') {
    return (
      <div className="flex-1 flex flex-col overflow-hidden">
        <div className="p-4 border-b border-border flex items-center justify-between">
          <div className="flex items-center gap-2">
            <button onClick={() => onSettingsTabChange('general')} className={tabClass('general')}>
              General
            </button>
            <button onClick={() => onSettingsTabChange('diagnostics')} className={tabClass('diagnostics')}>
              Diagnostics
            </button>
          </div>
        </div>
        <div className="flex-1 overflow-y-auto p-4 max-w-4xl">
          <DiagnosticsPanel />
        </div>
      </div>
    )
  }
  
  const handleSave = async () => {
    await onSave({
      model_profile: modelProfile,
      ocr_enabled: ocrEnabled,
      local_llm_endpoint: llmEndpoint || undefined,
      excluded_folders: excludedFolders.split('\n').filter((f: string) => f.trim()),
    })
  }
  
  return (
    <div className="flex-1 flex flex-col overflow-hidden">
      <div className="p-4 border-b border-border flex items-center justify-between">
        <h2 className="text-lg font-semibold">Settings</h2>
      </div>
      
      {error && (
        <div className="mx-4 mt-4 p-3 bg-destructive/10 border border-destructive/20 rounded text-sm text-destructive">
          {error}
        </div>
      )}
      
      <div className="flex-1 overflow-y-auto p-4 max-w-2xl">
        <div className="flex items-center gap-2 mb-4 border-b border-border pb-2">
          <button onClick={() => onSettingsTabChange('general')} className={tabClass('general')}>
            General
          </button>
          <button onClick={() => onSettingsTabChange('diagnostics')} className={tabClass('diagnostics')}>
            Diagnostics
          </button>
        </div>
        <div className="space-y-6">
          <div className="bg-card border border-border rounded-lg p-6">
            <h3 className="font-semibold mb-4">ML Pipeline</h3>
            <div className="space-y-4">
              <div>
                <label className="block text-sm font-medium mb-1">Model Profile</label>
                <select
                  value={modelProfile}
                  onChange={(e) => setModelProfile(e.target.value)}
                  className="w-full px-3 py-2 bg-input border border-input rounded-lg text-sm focus:outline-none focus:ring-2 focus:ring-ring"
                >
                  <option value="lite">Lite (Fast, lower quality)</option>
                  <option value="standard">Standard (Balanced)</option>
                  <option value="pro">Pro (Best quality, slower)</option>
                </select>
              </div>
              
              <div className="flex items-center gap-2">
                <input
                  type="checkbox"
                  id="ocr"
                  checked={ocrEnabled}
                  onChange={(e) => setOcrEnabled(e.target.checked)}
                  className="w-4 h-4 rounded border-input"
                />
                <label htmlFor="ocr" className="text-sm">Enable OCR</label>
              </div>
              
              <div>
                <label className="block text-sm font-medium mb-1">Local LLM Endpoint (optional)</label>
                <input
                  type="text"
                  value={llmEndpoint}
                  onChange={(e) => setLlmEndpoint(e.target.value)}
                  placeholder="http://localhost:11434"
                  className="w-full px-3 py-2 bg-input border border-input rounded-lg text-sm focus:outline-none focus:ring-2 focus:ring-ring"
                />
              </div>
              
              <div>
                <label className="block text-sm font-medium mb-1">ML Pipeline Status</label>
                <div className="flex items-center gap-3 p-3 bg-muted rounded">
                  <span className={mlStatus?.initialized ? 'text-green-500' : 'text-yellow-500'}>●</span>
                  <span>{mlStatus?.initialized ? 'Initialized' : 'Not Initialized'}</span>
                  {mlStatus && <span className="text-muted-foreground">({mlStatus.model_profile}, {mlStatus.embedding_dim}D)</span>}
                </div>
              </div>
              
              <div className="flex gap-2">
                {!mlStatus?.initialized && (
                  <button onClick={onInitMl} disabled={loading} className="px-4 py-2 bg-primary text-primary-foreground rounded">
                    Initialize ML Pipeline
                  </button>
                )}
                <button onClick={onReindex} disabled={!mlStatus?.initialized || loading} className="px-4 py-2 bg-secondary text-secondary-foreground rounded">
                  Re-index All Files
                </button>
              </div>
            </div>
          </div>
          
          <div className="bg-card border border-border rounded-lg p-6">
            <h3 className="font-semibold mb-4">Windows Explorer Integration</h3>
            <div className="space-y-4">
              <div>
                <label className="block text-sm font-medium mb-1">Context Menu Integration</label>
                <div className="flex items-center gap-3">
                  <input
                    type="checkbox"
                    id="explorer-integration"
                    checked={explorerIntegration?.registered || false}
                    onChange={(e) => handleExplorerToggle(e.target.checked)}
                    disabled={explorerLoading}
                    className="w-4 h-4 rounded border-input"
                  />
                  <label htmlFor="explorer-integration" className="text-sm">
                    {explorerIntegration?.registered ? 'Registered' : 'Not registered'}
                    {explorerIntegration?.portable_mode && <span className="ml-2 px-1.5 py-0.5 text-[10px] bg-amber-500/10 text-amber-500 rounded">Portable Mode</span>}
                  </label>
                </div>
                <p className="text-xs text-muted-foreground mt-1">
                  Adds "Search with FileMind", "Organize with FileMind", and "Inspect in FileMind" 
                  to Windows Explorer right-click menus (under "Show more options" on Windows 11).
                  Uses per-user registry (HKCU) — no admin required.
                </p>
              </div>
              
              <div className="flex items-center gap-3 p-3 bg-muted rounded">
                <span className={explorerLoading ? 'text-blue-500 animate-pulse' : explorerIntegration?.registered ? 'text-green-500' : 'text-yellow-500'}>●</span>
                <span>
                  {explorerLoading 
                    ? 'Checking status...' 
                    : explorerIntegration?.registered 
                      ? 'Context menu is active' 
                      : 'Context menu is not registered'}
                </span>
                {explorerIntegration?.portable_mode && (
                  <span className="ml-2 px-1.5 py-0.5 text-[10px] bg-amber-500/10 text-amber-500 rounded">
                    Portable Mode Detected
                  </span>
                )}
              </div>
              
              {explorerIntegration?.registered && (
                <p className="text-xs text-muted-foreground">
                  To unregister, uncheck the box above. All HKCU keys will be cleanly removed.
                </p>
              )}
            </div>
          </div>
          
          <div className="bg-card border border-border rounded-lg p-6">
            <h3 className="font-semibold mb-4">Excluded Folders</h3>
            <textarea
              value={excludedFolders}
              onChange={(e) => setExcludedFolders(e.target.value)}
              placeholder="node_modules&#10;.git&#10;target&#10;dist&#10;build"
              rows={6}
              className="w-full px-3 py-2 bg-input border border-input rounded-lg text-sm font-mono focus:outline-none focus:ring-2 focus:ring-ring"
            />
            <p className="text-xs text-muted-foreground mt-1">One folder pattern per line (glob patterns supported)</p>
          </div>
          
          <div className="flex justify-end gap-2">
            <button onClick={handleSave} disabled={loading} className="px-4 py-2 bg-primary text-primary-foreground rounded">
              {loading ? 'Saving...' : 'Save Settings'}
            </button>
          </div>
        </div>
      </div>
    </div>
  )
}

function formatBytes(bytes: number): string {
  if (bytes === 0) return '0 B'
  const k = 1024
  const sizes = ['B', 'KB', 'MB', 'GB', 'TB']
  const i = Math.floor(Math.log(bytes) / Math.log(k))
  return parseFloat((bytes / Math.pow(k, i)).toFixed(1)) + ' ' + sizes[i]
}

function RenderView({
  activeView,
  // Watched Folders
  folders, foldersLoading, scanStatus, scanProgress, foldersError, onAddFolder, onUpdateFolder, onRemoveFolder, onStartScan, onPauseScan, onResumeScan,
  // Search
  searchQuery, searchMode, onSearchModeChange, onSearch, searchResults, searchLoading, searchError,
  // Duplicates
  duplicateGroups, duplicatesLoading, duplicatesError, onRefreshDuplicates,
  // Storage
  storageStats, storageLoading, storageError, onRefreshStorage,
  // Clusters
  clusters, clustersLoading, clustersError, onRefreshClusters, onExploreCluster,
  // History
  history, historyLoading, historyError, onRefreshHistory,
  // Settings
  settings, settingsLoading, settingsError, onSaveSettings,
  settingsTab, onSettingsTabChange,
  // ML
  mlStatus, onInitMl, onReindex,
  // Triage
  triageFolders, triageLoading, triageError, onRefreshTriage, onAnalyzeTriage, triageSuggestions, triageSuggestionsLoading, onExecuteTriage,
}: {
  activeView: ViewId
  // Watched Folders
  folders: WatchedFolder[]
  foldersLoading: boolean
  scanStatus: 'idle' | 'scanning' | 'paused'
  scanProgress: { root_id: number; files_scanned: number; files_total?: number | null; bytes_scanned: number; percent?: number; phase?: string; current_path?: string | null; errors: number } | null
  foldersError: string | null
  onAddFolder: (path: string, label?: string) => Promise<void>
  onUpdateFolder: (id: number, path: string, label?: string) => Promise<void>
  onRemoveFolder: (id: number) => Promise<void>
  onStartScan: () => Promise<void>
  onPauseScan: () => Promise<void>
  onResumeScan: () => Promise<void>
  // Search
  searchQuery: string
  searchMode: SearchMode
  onSearchModeChange: (mode: SearchMode) => void
  onSearch: (query: string) => void
  searchResults: SearchResult[]
  searchLoading: boolean
  searchError: string | null
  // Duplicates
  duplicateGroups: DuplicateGroup[]
  duplicatesLoading: boolean
  duplicatesError: string | null
  onRefreshDuplicates: () => void
  // Storage
  storageStats: StorageStats | null
  storageLoading: boolean
  storageError: string | null
  onRefreshStorage: () => void
  // Clusters
  clusters: ClusterInfo[]
  clustersLoading: boolean
  clustersError: string | null
  onRefreshClusters: () => void
  onExploreCluster: (cluster: ClusterInfo) => void
  // History
  history: ActionHistoryEntry[]
  historyLoading: boolean
  historyError: string | null
  onRefreshHistory: () => void
  // Settings
  settings: SettingsType | null
  settingsLoading: boolean
  settingsError: string | null
  onSaveSettings: (req: UpdateSettingsRequest) => Promise<void>
  settingsTab: 'general' | 'diagnostics'
  onSettingsTabChange: (tab: 'general' | 'diagnostics') => void
  // ML
  mlStatus: MlPipelineStatus | null
  onInitMl: () => Promise<void>
  onReindex: () => Promise<MlReindexResult>
  // Triage
  triageFolders: TriageFolder[]
  triageLoading: boolean
  triageError: string | null
  onRefreshTriage: () => Promise<void>
  onAnalyzeTriage: (path: string) => Promise<void>
  triageSuggestions: TriageSuggestion[]
  triageSuggestionsLoading: boolean
  onExecuteTriage: (actions: TriageAction[]) => Promise<void>
  // Browse Files
  inspectFilePath?: string | null
}) {
  switch (activeView) {
    case 'watched':
      return (
        <WatchedFoldersView
          folders={folders}
          loading={foldersLoading}
          scanStatus={scanStatus}
          scanProgress={scanProgress}
          error={foldersError}
          onAdd={onAddFolder}
          onUpdate={onUpdateFolder}
          onRemove={onRemoveFolder}
          onStartScan={onStartScan}
          onPauseScan={onPauseScan}
          onResumeScan={onResumeScan}
        />
      )
    case 'browse':
      return (
        <DirectoryBrowserView
          onFileSelect={() => {
            // File selected in browse view - inspector will show via FileInspectorStore
          }}
        />
      )
    case 'virtual':
      return (
        <ClustersView
          clusters={clusters}
          loading={clustersLoading}
          error={clustersError}
          mlInitialized={Boolean(mlStatus?.initialized)}
          onRefresh={onRefreshClusters}
          onReindex={onReindex}
          onExplore={onExploreCluster}
        />
      )
    case 'storage':
      return (
        <StorageView
          stats={storageStats}
          loading={storageLoading}
          error={storageError}
          onRefresh={onRefreshStorage}
        />
      )
    case 'duplicates':
      return (
        <DuplicatesView
          groups={duplicateGroups}
          loading={duplicatesLoading}
          error={duplicatesError}
          onRefresh={onRefreshDuplicates}
        />
      )
    case 'triage':
      return (
        <TriageView
          folders={triageFolders}
          loading={triageLoading}
          error={triageError}
          onRefresh={onRefreshTriage}
          onAnalyze={onAnalyzeTriage}
          suggestions={triageSuggestions}
          suggestionsLoading={triageSuggestionsLoading}
          onExecute={onExecuteTriage}
        />
      )
    case 'history':
      return (
        <HistoryView
          history={history}
          loading={historyLoading}
          error={historyError}
          onRefresh={onRefreshHistory}
        />
      )
    case 'settings':
      return (
        <SettingsView
          settings={settings}
          loading={settingsLoading}
          error={settingsError}
          onSave={onSaveSettings}
          mlStatus={mlStatus}
          onInitMl={onInitMl}
          onReindex={onReindex}
          settingsTab={settingsTab}
          onSettingsTabChange={onSettingsTabChange}
        />
      )
    case 'import':
      return <SmartImportView />
    default:
      return (
        <SearchView
          query={searchQuery}
          mode={searchMode}
          onModeChange={onSearchModeChange}
          onSearch={onSearch}
          results={searchResults}
          loading={searchLoading}
          error={searchError}
        />
      )
  }
}

export default function App() {
  const [activeView, setActiveView] = useState<ViewId>('watched')
  const [inspectFilePath, setInspectFilePath] = useState<string | null>(null)
  
  // Watched Folders
  const { folders, loading: foldersLoading, scanStatus, scanProgress, error: foldersError, fetch: fetchFolders, add: addFolder, update: updateFolder, remove: removeFolder, startScan, pauseScan, resumeScan, setScanProgress, setScanPaused, setScanCompleted } = useWatchedFoldersStore()
  
  // Search
  const { query: searchQuery, mode: searchMode, setQuery: setSearchQuery, setMode: setSearchMode, results: searchResults, loading: searchLoading, error: searchError, search: doSearch } = useSearchStore()
  
  // Duplicates
  const { groups: duplicateGroups, loading: duplicatesLoading, error: duplicatesError, fetch: fetchDuplicates } = useDuplicatesStore()
  
  // Storage
  const { stats: storageStats, loading: storageLoading, error: storageError, fetch: fetchStorage } = useStorageStore()
  
  // Clusters
  const { clusters, loading: clustersLoading, error: clustersError, fetch: fetchClusters } = useClustersStore()
  
  // History
  const { history, loading: historyLoading, error: historyError, fetch: fetchHistory } = useHistoryStore()
  
  // Settings
  const { settings, loading: settingsLoading, error: settingsError, fetch: fetchSettings, update: updateSettings } = useSettingsStore()
  
  // Diagnostics
  const { fetch: fetchDiagnostics } = useDiagnosticsStore()
  
  // ML Pipeline
  const { status: mlStatus, fetchStatus: fetchMlStatus, initPipeline, reindex, setReindexProgress } = useMlPipelineStore()
  
  // Triage
  const { 
    folders: triageFolders, 
    loading: triageLoading, 
    error: triageError, 
    fetchFolders: fetchTriageFolders,
    suggestions: triageSuggestions,
    suggestionsLoading: triageSuggestionsLoading,
    fetchSuggestions: fetchTriageSuggestions,
    execute: executeTriage
  } = useTriageStore()
  
  const [settingsTab, setSettingsTab] = useState<'general' | 'diagnostics'>('general')
  
  // Handle deep actions from Windows Explorer integration
  const handleDeepAction = useCallback(async (payload: DeepActionPayload) => {
    switch (payload.action) {
      case 'search_folder':
        setActiveView('search')
        // The search will be triggered with folder filter
        if (payload.path) {
          setSearchQuery(`folder:${payload.path}`)
          doSearch()
        }
        break
      case 'triage_folder':
        setActiveView('triage')
        if (payload.path) {
          await fetchTriageSuggestions(payload.path)
        }
        break
      case 'inspect_file':
        setActiveView('browse')
        setInspectFilePath(payload.path)
        break
    }
  }, [doSearch, fetchTriageSuggestions, setSearchQuery])
  
  // Consume pending deep action on mount
  useEffect(() => {
    const consume = async () => {
      const action = await consumePendingDeepAction()
      if (action) {
        handleDeepAction(action)
      }
    }
    consume()
    
    // Listen for deep action events from single-instance
    let unlisten: (() => void) | null = null
    const setupListener = async () => {
      const { listen } = await import('@tauri-apps/api/event')
      unlisten = await listen('filemind://deep-action', (event) => {
        const payload = event.payload as DeepActionPayload
        handleDeepAction(payload)
      })
    }
    setupListener()
    
    return () => {
      if (unlisten) {
        unlisten()
      }
    }
  }, [handleDeepAction])
  
  // Initialize all data on mount
  useEffect(() => {
    fetchFolders()
    fetchDuplicates()
    fetchStorage()
    fetchClusters()
    fetchHistory()
    fetchSettings()
    fetchMlStatus()
    fetchTriageFolders()
    fetchDiagnostics()
  }, [fetchFolders, fetchDuplicates, fetchStorage, fetchClusters, fetchHistory, fetchSettings, fetchMlStatus, fetchTriageFolders, fetchDiagnostics])

  // Subscribe to backend scan & reindex progress/completion events
  useEffect(() => {
    let unlistenProgress: (() => void) | null = null
    let unlistenPaused: (() => void) | null = null
    let unlistenResumed: (() => void) | null = null
    let unlistenCompleted: (() => void) | null = null
    let unlistenReindex: (() => void) | null = null
    const setupScanListeners = async () => {
      try {
        const { listen } = await import('@tauri-apps/api/event')
        unlistenReindex = await listen('reindex_progress', (event) => {
          const payload = event.payload as {
            processed: number
            total: number
            percent: number
            phase: 'indexing' | 'clustering' | 'completed'
            current_file?: string | null
            elapsed_ms: number
            eta_ms?: number | null
          }
          if (payload.phase === 'completed') {
            setReindexProgress(null)
          } else {
            setReindexProgress(payload)
          }
        })
        unlistenProgress = await listen('scan_progress', (event) => {
          const payload = event.payload as {
            root_id: number
            files_scanned: number
            files_total?: number | null
            bytes_scanned: number
            percent: number
            phase?: string
            current_path?: string | null
            errors: number
          }
          setScanProgress(payload)
        })
        unlistenPaused = await listen('scan_paused', () => {
          setScanPaused(true)
        })
        unlistenResumed = await listen('scan_resumed', () => {
          setScanPaused(false)
        })
        unlistenCompleted = await listen('scan_completed', (event) => {
          const payload = event.payload as { all_done?: boolean }
          setScanCompleted(Boolean(payload?.all_done))
          if (payload?.all_done) {
            fetchFolders()
            fetchStorage()
            fetchDuplicates()
            fetchClusters()
            fetchTriageFolders()
            fetchDiagnostics()
          }
        })
      } catch (err) {
        if (typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window) {
          console.error('Failed to setup scan event listeners:', err)
        }
      }
    }
    setupScanListeners()
    return () => {
      if (unlistenProgress) unlistenProgress()
      if (unlistenPaused) unlistenPaused()
      if (unlistenResumed) unlistenResumed()
      if (unlistenCompleted) unlistenCompleted()
      if (unlistenReindex) unlistenReindex()
    }
  }, [setScanProgress, setScanPaused, setScanCompleted, setReindexProgress, fetchFolders, fetchStorage, fetchDuplicates, fetchClusters, fetchTriageFolders, fetchDiagnostics])

  // Fallback polling while scan is active/paused so UI never gets stuck if an event is missed
  useEffect(() => {
    if (scanStatus === 'idle') return
    let cancelled = false
    const timer = setInterval(async () => {
      try {
        const { getScanStatus } = await import('./hooks/useTauriApi')
        const st = await getScanStatus()
        if (cancelled) return
        if (!st.is_scanning && !st.is_paused) {
          setScanCompleted(true)
          fetchFolders()
          fetchStorage()
          fetchDuplicates()
          fetchClusters()
          fetchTriageFolders()
          fetchDiagnostics()
        } else if (st.is_paused && scanStatus !== 'paused') {
          setScanPaused(true)
        }
      } catch {
        // Ignore in non-Tauri test environments
      }
    }, 500)
    return () => {
      cancelled = true
      clearInterval(timer)
    }
  }, [scanStatus, setScanCompleted, setScanPaused, fetchFolders, fetchStorage, fetchDuplicates, fetchClusters, fetchTriageFolders, fetchDiagnostics])

  const handleRemoveFolder = async (id: number) => {
    await removeFolder(id)
    useFileInspectorStore.getState().selectFile(null)
    if (searchQuery.trim()) {
      doSearch()
    } else {
      useSearchStore.getState().clear()
    }
    fetchStorage()
    fetchDuplicates()
    fetchClusters()
    fetchTriageFolders()
    fetchDiagnostics()
  }
  
  const handleSearch = (query: string) => {
    setSearchQuery(query)
    setActiveView('search' as ViewId)
    doSearch()
  }

  const handleReindex = async () => {
    const res = await reindex()
    fetchFolders()
    fetchStorage()
    fetchDuplicates()
    fetchClusters()
    fetchTriageFolders()
    fetchDiagnostics()
    return res
  }

  const handleExploreCluster = (cluster: ClusterInfo) => {
    const q = cluster.keywords.slice(0, 3).join(' ') || cluster.label
    handleSearch(q)
  }
  
  return (
    <div className="h-screen w-screen flex bg-background text-foreground">
      <Sidebar activeView={activeView} onViewChange={setActiveView} />
      <div className="flex-1 flex flex-col overflow-hidden">
        <Header
          onSearch={handleSearch}
          mode={searchMode}
          onModeChange={setSearchMode}
          mlStatus={mlStatus}
          onInitMl={initPipeline}
          onReindex={handleReindex}
          onOpenSettings={() => setActiveView('settings')}
        />
        <MlDegradationBanner
          mlStatus={mlStatus}
          onOpenSettings={() => {
            setActiveView('settings')
            setSettingsTab('general')
          }}
        />
        <div className="flex-1 flex overflow-hidden">
          <ErrorBoundary
            fallback={({ error, reset }) => (
              <div className="flex-1 flex flex-col overflow-hidden p-6">
                <div className="bg-destructive/10 border border-destructive/20 rounded-lg p-6">
                  <h2 className="font-semibold text-destructive">Workspace view crashed</h2>
                  <p className="text-sm text-muted-foreground">{error.message}</p>
                  <button onClick={reset} className="mt-3 px-3 py-1 bg-secondary text-secondary-foreground rounded text-sm">
                    Restore workspace
                  </button>
                </div>
              </div>
            )}
          >
            <RenderView
              activeView={activeView}
            // Watched Folders
            folders={folders}
            foldersLoading={foldersLoading}
            scanStatus={scanStatus}
            scanProgress={scanProgress}
            foldersError={foldersError}
            onAddFolder={addFolder}
            onUpdateFolder={updateFolder}
            onRemoveFolder={handleRemoveFolder}
            onStartScan={startScan}
            onPauseScan={pauseScan}
            onResumeScan={resumeScan}
            // Search
            searchQuery={searchQuery}
            searchMode={searchMode}
            onSearchModeChange={setSearchMode}
            onSearch={handleSearch}
            searchResults={searchResults}
            searchLoading={searchLoading}
            searchError={searchError}
            // Duplicates
            duplicateGroups={duplicateGroups}
            duplicatesLoading={duplicatesLoading}
            duplicatesError={duplicatesError}
            onRefreshDuplicates={fetchDuplicates}
            // Storage
            storageStats={storageStats}
            storageLoading={storageLoading}
            storageError={storageError}
            onRefreshStorage={fetchStorage}
            // Clusters
            clusters={clusters}
            clustersLoading={clustersLoading}
            clustersError={clustersError}
            onRefreshClusters={fetchClusters}
            onExploreCluster={handleExploreCluster}
            // History
            history={history}
            historyLoading={historyLoading}
            historyError={historyError}
            onRefreshHistory={fetchHistory}
            // Settings
            settings={settings}
            settingsLoading={settingsLoading}
            settingsError={settingsError}
            onSaveSettings={updateSettings}
            settingsTab={settingsTab}
            onSettingsTabChange={setSettingsTab}
            // ML
            mlStatus={mlStatus}
            onInitMl={initPipeline}
            onReindex={handleReindex}
            // Triage
            triageFolders={triageFolders}
            triageLoading={triageLoading}
            triageError={triageError}
            onRefreshTriage={fetchTriageFolders}
            onAnalyzeTriage={fetchTriageSuggestions}
            triageSuggestions={triageSuggestions}
            triageSuggestionsLoading={triageSuggestionsLoading}
            onExecuteTriage={executeTriage}
            // Browse Files
            inspectFilePath={inspectFilePath}
          />
          </ErrorBoundary>
        </div>
      </div>
    </div>
  )
}