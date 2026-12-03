import { FolderOpen, Search, Settings as SettingsIcon, HardDrive, Copy, History, Brain, RefreshCw, Play, Pause, Plus, Trash2, ChevronRight, Zap, Check, AlertTriangle, Archive, Tag, Move } from 'lucide-react'
import { useState, useEffect } from 'react'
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
import { executeActionPlan, rollbackAction } from './hooks/useTauriApi'
import { ErrorBoundary } from './components/ErrorBoundary'
import { MlDegradationBanner } from './components/MlDegradationBanner'
import { DiagnosticsPanel } from './components/DiagnosticsPanel'
import { SmartImportView } from './components/SmartImportView'
import { FileInspectorCard } from './components/FileInspectorCard'
import type { WatchedFolder, SearchResult, DuplicateGroup, StorageStats, ClusterInfo, ActionHistoryEntry, Settings as SettingsType, MlPipelineStatus, TriageFolder, TriageSuggestion, TriageAction, UpdateSettingsRequest, MlReindexResult } from './types/tauri'

const navItems = [
  { id: 'watched', label: 'Watched Folders', icon: FolderOpen },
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

function WatchedFoldersView({ folders, loading, error, onAdd, onRemove, onStartScan, onPauseScan, onResumeScan }: {
  folders: WatchedFolder[]
  loading: boolean
  error: string | null
  onAdd: (path: string, label?: string) => Promise<void>
  onRemove: (id: number) => Promise<void>
  onStartScan: () => Promise<void>
  onPauseScan: () => Promise<void>
  onResumeScan: () => Promise<void>
}) {
  const [showAddDialog, setShowAddDialog] = useState(false)
  const [newPath, setNewPath] = useState('')
  const [newLabel, setNewLabel] = useState('')
  
  const handleAdd = async () => {
    if (!newPath.trim()) return
    await onAdd(newPath, newLabel || undefined)
    setShowAddDialog(false)
    setNewPath('')
    setNewLabel('')
  }
  
  return (
    <div className="flex-1 flex flex-col overflow-hidden">
      <div className="p-4 border-b border-border flex items-center justify-between">
        <h2 className="text-lg font-semibold">Watched Folders</h2>
        <div className="flex gap-2">
          <button onClick={() => setShowAddDialog(true)} className="px-3 py-1 bg-primary text-primary-foreground rounded text-sm flex items-center gap-1">
            <Plus className="w-4 h-4" /> Add Folder
          </button>
          <button onClick={onStartScan} disabled={loading} className="px-3 py-1 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1">
            <Play className="w-4 h-4" /> Scan
          </button>
          <button onClick={onPauseScan} disabled={loading} className="px-3 py-1 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1">
            <Pause className="w-4 h-4" /> Pause
          </button>
          <button onClick={onResumeScan} disabled={loading} className="px-3 py-1 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1">
            <RefreshCw className="w-4 h-4" /> Resume
          </button>
        </div>
      </div>
      
      {error && (
        <div className="mx-4 mb-4 p-3 bg-destructive/10 border border-destructive/20 rounded text-sm text-destructive">
          {error}
        </div>
      )}
      
      <div className="flex-1 overflow-y-auto p-4">
        {folders.length === 0 ? (
          <div className="text-center text-muted-foreground py-12">
            <FolderOpen className="w-12 h-12 mx-auto mb-4 opacity-50" />
            <p>No watched folders yet</p>
            <p className="text-sm">Click "Add Folder" to start monitoring</p>
          </div>
        ) : (
          <div className="space-y-2">
            {folders.map(folder => (
              <div key={folder.id} className="flex items-center justify-between p-3 bg-card border border-border rounded-lg">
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
                  <button onClick={() => onRemove(folder.id)} className="p-1 hover:bg-destructive/10 text-destructive rounded">
                    <Trash2 className="w-4 h-4" />
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
      
      {showAddDialog && (
        <div className="fixed inset-0 bg-black/50 flex items-center justify-center z-50">
          <div className="bg-card rounded-lg p-6 w-full max-w-md mx-4">
            <h3 className="text-lg font-semibold mb-4">Add Watched Folder</h3>
            <div className="space-y-4">
              <div>
                <label className="block text-sm font-medium mb-1">Folder Path</label>
                <input
                  type="text"
                  value={newPath}
                  onChange={(e) => setNewPath(e.target.value)}
                  placeholder="C:\\Users\\Documents or /home/user/documents"
                  className="w-full px-3 py-2 bg-input border border-input rounded-lg text-sm focus:outline-none focus:ring-2 focus:ring-ring"
                />
              </div>
              <div>
                <label className="block text-sm font-medium mb-1">Label (optional)</label>
                <input
                  type="text"
                  value={newLabel}
                  onChange={(e) => setNewLabel(e.target.value)}
                  placeholder="My Documents"
                  className="w-full px-3 py-2 bg-input border border-input rounded-lg text-sm focus:outline-none focus:ring-2 focus:ring-ring"
                />
              </div>
            </div>
            <div className="flex justify-end gap-2 mt-6">
              <button onClick={() => setShowAddDialog(false)} className="px-4 py-2 bg-secondary text-secondary-foreground rounded">
                Cancel
              </button>
              <button onClick={handleAdd} className="px-4 py-2 bg-primary text-primary-foreground rounded">
                Add Folder
              </button>
            </div>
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
  return (
    <div className="flex-1 flex flex-col overflow-hidden">
      <div className="p-4 border-b border-border">
        <div className="flex items-center gap-4">
          <SearchBar onSearch={onSearch} mode={mode} onModeChange={onModeChange} />
        </div>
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
        <button onClick={onRefresh} disabled={loading} className="px-3 py-1 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1">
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
        <button onClick={onRefresh} disabled={loading} className="px-3 py-1 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1">
          <RefreshCw className="w-4 h-4" /> Refresh
        </button>
      </div>
      
      {error && (
        <div className="mx-4 mb-4 p-3 bg-destructive/10 border border-destructive/20 rounded text-sm text-destructive">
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

function ClustersView({ clusters, loading, error, onRefresh, onExplore }: {
  clusters: ClusterInfo[]
  loading: boolean
  error: string | null
  onRefresh: () => void
  onExplore: (cluster: ClusterInfo) => void
}) {
  return (
    <div className="flex-1 flex flex-col overflow-hidden">
      <div className="p-4 border-b border-border flex items-center justify-between">
        <h2 className="text-lg font-semibold">Smart Folders (Clusters)</h2>
        <button onClick={onRefresh} disabled={loading} className="px-3 py-1 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1">
          <RefreshCw className="w-4 h-4" /> Refresh
        </button>
      </div>
      
      {error && (
        <div className="mx-4 mb-4 p-3 bg-destructive/10 border border-destructive/20 rounded text-sm text-destructive">
          {error}
        </div>
      )}
      
      <div className="flex-1 overflow-y-auto p-4">
        {loading ? (
          <div className="text-center py-12 text-muted-foreground">Loading clusters...</div>
        ) : clusters.length === 0 ? (
          <div className="text-center text-muted-foreground py-12">
            <Brain className="w-12 h-12 mx-auto mb-4 opacity-50" />
            <p>No clusters found</p>
            <p className="text-sm">Run ML indexing to create smart folders</p>
          </div>
        ) : (
          <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-4">
            {clusters.map((cluster, i) => (
              <div key={i} className="bg-card border border-border rounded-lg p-4 hover:border-primary/50 transition-colors">
                <div className="flex items-start justify-between mb-3">
                  <h3 className="font-semibold">{cluster.label || `Cluster ${cluster.id}`}</h3>
                  {cluster.is_user_renamed && <span className="px-1.5 py-0.5 bg-primary/10 text-primary text-xs rounded">Custom</span>}
                </div>
                <p className="text-sm text-muted-foreground mb-3">{cluster.file_count} files</p>
                <div className="flex flex-wrap gap-1 mb-3">
                  {cluster.keywords.slice(0, 5).map((keyword, j) => (
                    <span key={j} className="px-2 py-0.5 bg-secondary rounded text-xs">{keyword}</span>
                  ))}
                </div>
                <button onClick={() => onExplore(cluster)} className="w-full px-3 py-1 bg-primary text-primary-foreground rounded text-sm hover:bg-primary/90">
                  Explore
                </button>
              </div>
            ))}
          </div>
        )}
      </div>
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
        <button onClick={onRefresh} disabled={loading} className="px-3 py-1 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1">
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
    await onExecute(actions)
    setShowExecuteDialog(false)
    setSelectedSuggestions(new Set())
    setSelectedFolder(null)
    onRefresh()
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
        <button onClick={onRefresh} disabled={loading} className="px-3 py-1 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1">
          <RefreshCw className="w-4 h-4" /> Refresh
        </button>
      </div>
      
      {error && (
        <div className="mx-4 mb-4 p-3 bg-destructive/10 border border-destructive/20 rounded text-sm text-destructive">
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

  useEffect(() => {
    if (settings) {
      setModelProfile(settings.model_profile || 'standard')
      setOcrEnabled(settings.ocr_enabled || false)
      setLlmEndpoint(settings.local_llm_endpoint || '')
      setExcludedFolders(settings.excluded_folders?.join('\n') || '')
    }
  }, [settings])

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
        <div className="mx-4 mb-4 p-3 bg-destructive/10 border border-destructive/20 rounded text-sm text-destructive">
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
  folders, foldersLoading, foldersError, onAddFolder, onRemoveFolder, onStartScan, onPauseScan, onResumeScan,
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
  foldersError: string | null
  onAddFolder: (path: string, label?: string) => Promise<void>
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
}) {
  switch (activeView) {
    case 'watched':
      return (
        <WatchedFoldersView
          folders={folders}
          loading={foldersLoading}
          error={foldersError}
          onAdd={onAddFolder}
          onRemove={onRemoveFolder}
          onStartScan={onStartScan}
          onPauseScan={onPauseScan}
          onResumeScan={onResumeScan}
        />
      )
    case 'virtual':
      return (
        <ClustersView
          clusters={clusters}
          loading={clustersLoading}
          error={clustersError}
          onRefresh={onRefreshClusters}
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
  const [searchQuery, setSearchQuery] = useState('')
  const [searchMode, setSearchMode] = useState<SearchMode>('hybrid')
  
  // Watched Folders
  const { folders, loading: foldersLoading, error: foldersError, fetch: fetchFolders, add: addFolder, remove: removeFolder, startScan, pauseScan, resumeScan } = useWatchedFoldersStore()
  
  // Search
  const { results: searchResults, loading: searchLoading, error: searchError, search: doSearch } = useSearchStore()
  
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
  const { status: mlStatus, fetchStatus: fetchMlStatus, initPipeline, reindex } = useMlPipelineStore()
  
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
  
  const handleSearch = (query: string) => {
    setSearchQuery(query)
    setActiveView('search' as ViewId)
    doSearch()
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
          onReindex={reindex}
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
            foldersError={foldersError}
            onAddFolder={addFolder}
            onRemoveFolder={removeFolder}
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
            onReindex={reindex}
            // Triage
            triageFolders={triageFolders}
            triageLoading={triageLoading}
            triageError={triageError}
            onRefreshTriage={fetchTriageFolders}
            onAnalyzeTriage={fetchTriageSuggestions}
            triageSuggestions={triageSuggestions}
            triageSuggestionsLoading={triageSuggestionsLoading}
            onExecuteTriage={executeTriage}
          />
          </ErrorBoundary>
        </div>
      </div>
    </div>
  )
}