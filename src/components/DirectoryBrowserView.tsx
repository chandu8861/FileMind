import { useState, useEffect, useCallback } from 'react'
import {
  FolderOpen,
  File,
  Search as SearchIcon,
  ChevronLeft,
  ChevronRight,
  ExternalLink,
  Play,
  Copy,
  Home,
  HardDrive,
  RefreshCw,
  Loader2,
  Check,
} from 'lucide-react'
import { useFileInspectorStore, useWatchedFoldersStore } from '../stores'
import { openFileInOs, revealInOsExplorer, listDirectoryContents, searchFilesystem, listUserFolders } from '../hooks/useTauriApi'
import type { DirectoryEntry, DirectoryListing, SearchResult, UserFolderEntry } from '../types/tauri'

function formatBytes(bytes: number): string {
  if (bytes === 0) return '0 B'
  const k = 1024
  const sizes = ['B', 'KB', 'MB', 'GB', 'TB']
  const i = Math.floor(Math.log(bytes) / Math.log(k))
  return parseFloat((bytes / Math.pow(k, i)).toFixed(1)) + ' ' + sizes[i]
}

function formatDate(timestamp: number): string {
  if (timestamp === 0) return ''
  return new Date(timestamp).toLocaleString()
}

function getFileIcon(entry: DirectoryEntry): React.ReactNode {
  if (entry.is_dir) {
    return <FolderOpen className="w-5 h-5 text-yellow-500" />
  }
  
  const ext = entry.extension?.toLowerCase()
  if (!ext) return <File className="w-5 h-5 text-muted-foreground" />
  
  // Image files
  if (['jpg', 'jpeg', 'png', 'gif', 'webp', 'bmp', 'svg', 'ico'].includes(ext)) {
    return <File className="w-5 h-5 text-green-500" />
  }
  // Video files
  if (['mp4', 'mkv', 'mov', 'avi', 'webm', 'flv', 'wmv'].includes(ext)) {
    return <File className="w-5 h-5 text-purple-500" />
  }
  // Audio files
  if (['mp3', 'wav', 'flac', 'ogg', 'm4a', 'aac'].includes(ext)) {
    return <File className="w-5 h-5 text-orange-500" />
  }
  // Code files
  if (['ts', 'tsx', 'js', 'jsx', 'py', 'rs', 'go', 'java', 'cpp', 'c', 'h', 'cs', 'php', 'rb', 'swift', 'kt', 'scala', 'clj', 'hs', 'ml', 'fs', 'vue', 'svelte', 'html', 'css', 'scss', 'json', 'xml', 'yaml', 'yml', 'toml', 'ini', 'cfg', 'conf', 'sh', 'bash', 'zsh', 'fish', 'ps1', 'bat', 'cmd', 'dockerfile', 'makefile', 'cmake'].includes(ext)) {
    return <File className="w-5 h-5 text-blue-500" />
  }
  // Document files
  if (['pdf', 'doc', 'docx', 'txt', 'md', 'rtf', 'odt', 'tex'].includes(ext)) {
    return <File className="w-5 h-5 text-red-500" />
  }
  // Spreadsheet files
  if (['xls', 'xlsx', 'csv', 'tsv', 'ods'].includes(ext)) {
    return <File className="w-5 h-5 text-emerald-500" />
  }
  // Archive files
  if (['zip', 'rar', '7z', 'tar', 'gz', 'bz2', 'xz', 'tgz'].includes(ext)) {
    return <File className="w-5 h-5 text-amber-500" />
  }
  // Executable files
  if (['exe', 'msi', 'app', 'dmg', 'pkg', 'deb', 'rpm', 'apk', 'jar'].includes(ext)) {
    return <File className="w-5 h-5 text-gray-500" />
  }
  
  return <File className="w-5 h-5 text-muted-foreground" />
}

interface DirectoryBrowserViewProps {
  onFileSelect: (file: SearchResult) => void
  onCloseInspector?: () => void
  initialPath?: string
  inspectFilePath?: string
  // Picker mode: when true, allows selecting a folder and returns the path via onFolderPick
  mode?: 'browse' | 'pick-folder'
  onFolderPick?: (path: string) => void
}

export function DirectoryBrowserView({ 
  onFileSelect, 
  onCloseInspector,
  initialPath,
  inspectFilePath,
  mode = 'browse',
  onFolderPick
}: DirectoryBrowserViewProps) {
  const [currentPath, setCurrentPath] = useState<string>(initialPath || '')
  const [listing, setListing] = useState<DirectoryListing | null>(null)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [filter, setFilter] = useState('')
  const [selectedEntry, setSelectedEntry] = useState<DirectoryEntry | null>(null)
  const [showHidden, setShowHidden] = useState(false)
  const [searchSubfolders, setSearchSubfolders] = useState(false)
  const [subfolderResults, setSubfolderResults] = useState<SearchResult[] | null>(null)
  const [searchingSubfolders, setSearchingSubfolders] = useState(false)
  const [indexingFolder, setIndexingFolder] = useState(false)
  const [quickAccessFolders, setQuickAccessFolders] = useState<UserFolderEntry[]>([])
  const { selectFile } = useFileInspectorStore()
  const { folders: watchedFolders, add: addWatchedFolder, startScan } = useWatchedFoldersStore()

  useEffect(() => {
    listUserFolders()
      .then(setQuickAccessFolders)
      .catch(() => {})
  }, [])

  useEffect(() => {
    if (!searchSubfolders || !filter.trim() || !currentPath) {
      setSubfolderResults(null)
      return
    }
    let cancelled = false
    const timer = setTimeout(async () => {
      setSearchingSubfolders(true)
      try {
        const res = await searchFilesystem(filter.trim(), currentPath, 100)
        if (!cancelled) setSubfolderResults(res)
      } catch (e) {
        if (!cancelled) setError(String(e))
      } finally {
        if (!cancelled) setSearchingSubfolders(false)
      }
    }, 250)
    return () => {
      cancelled = true
      clearTimeout(timer)
    }
  }, [searchSubfolders, filter, currentPath])

  const isCurrentWatched = watchedFolders.some(
    (f) => f.path.toLowerCase() === currentPath.toLowerCase()
  )

  const handleWatchCurrentFolder = async () => {
    if (!currentPath || indexingFolder) return
    setIndexingFolder(true)
    try {
      if (!isCurrentWatched) {
        await addWatchedFolder(currentPath)
      }
      await startScan()
    } catch (e) {
      setError(String(e))
    } finally {
      setIndexingFolder(false)
    }
  }

  // Load initial directory
  useEffect(() => {
    if (initialPath) {
      loadDirectory(initialPath)
    } else {
      // Load default paths (user home, drives on Windows)
      loadDefaultRoots()
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [initialPath])

  // Handle inspect file path from deep action
  useEffect(() => {
    if (inspectFilePath) {
      const parentDir = inspectFilePath.substring(0, inspectFilePath.lastIndexOf('\\') > inspectFilePath.lastIndexOf('/') 
        ? inspectFilePath.lastIndexOf('\\') 
        : inspectFilePath.lastIndexOf('/'))
      if (parentDir) {
        loadDirectory(parentDir).then(() => {
          // Select the file after loading completes
          if (listing) {
            const entry = listing.entries.find(e => e.path === inspectFilePath)
            if (entry) {
              handleEntryClick(entry)
            }
          }
        })
      }
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [inspectFilePath])

  const loadDefaultRoots = async () => {
    // On Windows, show drives; on others, show home directory
    if (typeof window !== 'undefined' && navigator.userAgent.includes('Windows')) {
      // We'll show common Windows paths
      setCurrentPath('C:\\')
      await loadDirectory('C:\\')
    } else {
      const homeDir = '/home'
      setCurrentPath(homeDir)
      await loadDirectory(homeDir)
    }
  }

  const loadDirectory = async (path: string) => {
    setLoading(true)
    setError(null)
    try {
      const result = await listDirectoryContents(path)
      setListing(result)
      setCurrentPath(path)
      setSelectedEntry(null)
    } catch (e) {
      setError(String(e))
      setListing(null)
    } finally {
      setLoading(false)
    }
  }

  const handleEntryClick = useCallback((entry: DirectoryEntry) => {
    if (entry.is_dir) {
      if (mode === 'pick-folder') {
        // In picker mode, selecting a folder returns its path
        onFolderPick?.(entry.path)
      } else {
        loadDirectory(entry.path)
      }
    } else {
      setSelectedEntry(entry)
      // Convert to SearchResult for FileInspectorCard
      const searchResult: SearchResult = {
        file_id: entry.file_id ?? 0,
        path: entry.path,
        name: entry.name,
        size: entry.size,
        extension: entry.extension,
        modified: entry.modified,
        category: entry.category,
        tags: entry.tags,
        summary: entry.summary,
        score: 1.0,
        is_duplicate: false,
      }
      selectFile(searchResult)
      onFileSelect(searchResult)
    }
  }, [onFileSelect, onFolderPick, mode, selectFile])

  const handleNavigateUp = () => {
    if (listing?.parent_path) {
      loadDirectory(listing.parent_path)
    }
  }

  const handleQuickAccess = (path: string) => {
    loadDirectory(path)
  }

  const filteredEntries = listing?.entries.filter(entry => {
    if (!showHidden && entry.name.startsWith('.')) return false
    if (!filter) return true
    const lowerFilter = filter.toLowerCase()
    return entry.name.toLowerCase().includes(lowerFilter)
  }) || []

  // Get Windows quick access paths
  const getQuickAccessPaths = () => {
    if (quickAccessFolders.length > 0) {
      return quickAccessFolders.map((f) => ({
        name: f.name,
        path: f.path,
        icon: f.is_drive ? <HardDrive className="w-4 h-4" /> : <Home className="w-4 h-4" />,
      }))
    }
    return []
  }

  if (!currentPath && !initialPath) {
    return (
      <div className="flex-1 flex flex-col overflow-hidden">
        <div className="p-4 border-b border-border">
          <h2 className="text-lg font-semibold flex items-center gap-2">
            <HardDrive className="w-5 h-5" />
            Browse Files
          </h2>
        </div>
        <div className="flex-1 flex items-center justify-center text-muted-foreground">
          <div className="text-center">
            <HardDrive className="w-12 h-12 mx-auto mb-4 opacity-50" />
            <p>Click a quick access folder or enter a path to start browsing</p>
          </div>
        </div>
      </div>
    )
  }

  return (
    <div className="flex-1 flex flex-col overflow-hidden">
      {/* Toolbar */}
      <div className="p-3 border-b border-border bg-card">
        <div className="flex items-center gap-3 flex-wrap">
          {/* Navigation */}
          <div className="flex items-center gap-1">
            <button 
              onClick={handleNavigateUp} 
              disabled={!listing?.parent_path}
              className="p-2 rounded hover:bg-accent transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
              title="Go up"
            >
              <ChevronLeft className="w-4 h-4" />
            </button>
            <button 
              onClick={() => loadDirectory(currentPath)}
              className="p-2 rounded hover:bg-accent transition-colors"
              title="Refresh"
            >
              <RefreshCw className="w-4 h-4" />
            </button>
          </div>

          {/* Path breadcrumb / input */}
          <div className="flex-1 min-w-0 flex items-center gap-2">
            <input
              type="text"
              value={currentPath}
              onChange={(e) => {
                const path = e.target.value
                setCurrentPath(path)
              }}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  loadDirectory(currentPath)
                }
              }}
              className="flex-1 px-3 py-1.5 bg-input border border-input rounded-lg text-sm font-mono focus:outline-none focus:ring-2 focus:ring-ring"
              placeholder="Enter directory path..."
              title={currentPath}
            />
            <label className="flex items-center gap-1 text-sm text-muted-foreground cursor-pointer">
              <input
                type="checkbox"
                checked={showHidden}
                onChange={(e) => setShowHidden(e.target.checked)}
                className="w-4 h-4 rounded border-input"
              />
              Hidden
            </label>
          </div>

          {/* Filter & Subfolder Search */}
          <div className="flex items-center gap-2 flex-1 max-w-md">
            <div className="relative flex-1">
              <SearchIcon className="absolute left-2 top-1/2 -translate-y-1/2 w-4 h-4 text-muted-foreground" />
              <input
                type="text"
                value={filter}
                onChange={(e) => setFilter(e.target.value)}
                placeholder={searchSubfolders ? 'Search subfolders recursively...' : 'Filter current folder...'}
                className="w-full pl-8 pr-3 py-1.5 bg-input border border-input rounded-lg text-sm focus:outline-none focus:ring-2 focus:ring-ring"
              />
            </div>
            <label className="flex items-center gap-1 text-xs text-muted-foreground cursor-pointer whitespace-nowrap" title="Search all subfolders recursively">
              <input
                type="checkbox"
                checked={searchSubfolders}
                onChange={(e) => setSearchSubfolders(e.target.checked)}
                className="w-3.5 h-3.5 rounded border-input"
              />
              Subfolders
            </label>
            {/* Picker mode: Select Current Folder button */}
            {mode === 'pick-folder' && currentPath && (
              <button
                onClick={() => onFolderPick?.(currentPath)}
                className="px-3 py-1.5 bg-primary text-primary-foreground rounded-lg text-sm font-medium hover:bg-primary/90 whitespace-nowrap"
                title="Select this folder"
              >
                <Check className="w-4 h-4 mr-1" /> Select Folder
              </button>
            )}
            {currentPath && mode === 'browse' && (
              <button
                onClick={handleWatchCurrentFolder}
                disabled={indexingFolder}
                className="px-2.5 py-1.5 bg-secondary text-secondary-foreground rounded-lg text-xs font-medium hover:bg-secondary/90 disabled:opacity-50 whitespace-nowrap"
                title={isCurrentWatched ? 'Re-scan this watched folder' : 'Add to Watched Folders & Scan'}
              >
                {indexingFolder ? 'Scanning...' : isCurrentWatched ? 'Scan Folder' : 'Watch & Index'}
              </button>
            )}
          </div>
        </div>
      </div>

      {error && (
        <div className="mx-3 mt-3 p-3 bg-destructive/10 border border-destructive/20 rounded text-sm text-destructive">
          {error}
        </div>
      )}

      {/* Quick Access Sidebar */}
      <div className="border-b border-border bg-muted/50">
        <div className="px-3 py-2 text-xs font-medium text-muted-foreground uppercase tracking-wider">
          Quick Access
        </div>
        <div className="px-2 pb-2 flex flex-wrap gap-1">
          {getQuickAccessPaths().map((item) => (
            <button
              key={`${item.name}-${item.path}`}
              onClick={() => handleQuickAccess(item.path)}
              className={`px-2 py-1 text-xs rounded transition-colors flex items-center gap-1 ${
                currentPath.startsWith(item.path) 
                  ? 'bg-primary text-primary-foreground' 
                  : 'text-muted-foreground hover:bg-accent hover:text-accent-foreground'
              }`}
              title={item.path}
            >
              {item.icon}
              {item.name}
            </button>
          ))}
        </div>
      </div>

      {/* Main Content */}
      <div className="flex-1 flex overflow-hidden">
        {/* Directory Tree / File List */}
        <div className="flex-1 overflow-y-auto border-r border-border">
          {loading || searchingSubfolders ? (
            <div className="flex items-center justify-center h-full">
              <Loader2 className="w-8 h-8 animate-spin text-primary" />
            </div>
          ) : searchSubfolders && subfolderResults ? (
            <div className="p-2">
              {subfolderResults.length === 0 ? (
                <div className="text-center text-muted-foreground py-12">
                  <FolderOpen className="w-12 h-12 mx-auto mb-4 opacity-50" />
                  <p>No files match "{filter}" in subfolders</p>
                </div>
              ) : (
                <div className="space-y-1">
                  {subfolderResults.map((res) => (
                    <div
                      key={res.path}
                      onClick={() => {
                        selectFile(res)
                        onFileSelect(res)
                      }}
                      className="flex items-center justify-between p-2 rounded-lg cursor-pointer transition-colors hover:bg-accent"
                    >
                      <div className="flex items-center gap-3 flex-1 min-w-0">
                        <File className="w-5 h-5 text-muted-foreground shrink-0" />
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center gap-2">
                            <p className="font-medium truncate text-sm">{res.name}</p>
                            {res.category && (
                              <span className="px-1.5 py-0.5 text-xs bg-blue-500/10 text-blue-600 rounded">
                                {res.category}
                              </span>
                            )}
                          </div>
                          <p className="text-xs text-muted-foreground truncate">{res.path}</p>
                        </div>
                      </div>
                      <span className="text-xs text-muted-foreground">{formatBytes(res.size)}</span>
                    </div>
                  ))}
                </div>
              )}
            </div>
          ) : (
            <div className="p-2">
              {filteredEntries.length === 0 ? (
                <div className="text-center text-muted-foreground py-12">
                  <FolderOpen className="w-12 h-12 mx-auto mb-4 opacity-50" />
                  <p>{filter ? 'No files match filter' : 'Directory is empty'}</p>
                </div>
              ) : (
                <div className="space-y-1">
                  {filteredEntries.map((entry) => (
                    <div
                      key={entry.path}
                      onClick={() => handleEntryClick(entry)}
                      onDoubleClick={() => {
                        if (entry.is_dir && mode !== 'pick-folder') loadDirectory(entry.path)
                      }}
                      className={`flex items-center gap-3 px-2 py-2 rounded-lg cursor-pointer transition-colors ${
                        selectedEntry?.path === entry.path
                          ? 'bg-primary/10 border border-primary'
                          : 'hover:bg-accent/50'
                      }`}
                    >
                      {getFileIcon(entry)}
                      <div className="flex-1 min-w-0">
                        <p className={`font-medium truncate ${entry.indexed ? 'text-primary' : ''}`}>
                          {entry.name}
                          {entry.indexed && <span className="ml-1 px-1.5 py-0.5 text-[10px] bg-primary/10 text-primary rounded">Indexed</span>}
                        </p>
                        <p className="text-xs text-muted-foreground truncate flex items-center gap-2">
                          {entry.is_dir ? 'Folder' : formatBytes(entry.size)}
                          {entry.extension && !entry.is_dir && <span>• .{entry.extension}</span>}
                          {entry.modified && <span>• Modified: {formatDate(entry.modified)}</span>}
                          {entry.category && <span className="px-1.5 py-0.5 text-[10px] bg-secondary rounded">{entry.category}</span>}
                        </p>
                      </div>
                      {entry.is_dir && mode === 'pick-folder' ? (
                        <button
                          onClick={(e) => {
                            e.stopPropagation()
                            onFolderPick?.(entry.path)
                          }}
                          className="px-2 py-1 bg-primary text-primary-foreground rounded text-xs font-medium hover:bg-primary/90"
                          title="Select this folder"
                        >
                          <Check className="w-3 h-3 mr-1" /> Select
                        </button>
                      ) : !entry.is_dir && (
                        <div className="flex items-center gap-1">
                          <button
                            onClick={(e) => {
                              e.stopPropagation()
                              openFileInOs(entry.path).catch(() => {})
                            }}
                            className="p-1.5 rounded hover:bg-accent transition-colors"
                            title="Open file"
                          >
                            <Play className="w-3 h-3" />
                          </button>
                          <button
                            onClick={(e) => {
                              e.stopPropagation()
                              revealInOsExplorer(entry.path).catch(() => {})
                            }}
                            className="p-1.5 rounded hover:bg-accent transition-colors"
                            title="Reveal in Explorer"
                          >
                            <ExternalLink className="w-3 h-3" />
                          </button>
                          <button
                            onClick={(e) => {
                              e.stopPropagation()
                              navigator.clipboard.writeText(entry.path)
                            }}
                            className="p-1.5 rounded hover:bg-accent transition-colors"
                            title="Copy path"
                          >
                            <Copy className="w-3 h-3" />
                          </button>
                        </div>
                      )}
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}
        </div>

        {/* File Inspector Panel */}
        {selectedEntry && (
          <div className="w-96 border-l border-border bg-card overflow-y-auto">
            <div className="p-4 border-b border-border">
              <div className="flex items-start justify-between gap-4 mb-4">
                <div className="flex-1 min-w-0">
                  <div className="flex items-center gap-2 mb-2">
                    {getFileIcon(selectedEntry)}
                    <h3 className="font-semibold truncate">{selectedEntry.name}</h3>
                  </div>
                  <p className="text-sm text-muted-foreground truncate mb-3">{selectedEntry.path}</p>
                  <div className="flex items-center gap-4 text-xs text-muted-foreground flex-wrap">
                    <span>{formatBytes(selectedEntry.size)}</span>
                    {selectedEntry.extension && <span>• .{selectedEntry.extension}</span>}
                    <span>• Modified: {formatDate(selectedEntry.modified)}</span>
                    {selectedEntry.category && <span className="px-1.5 py-0.5 bg-secondary rounded">{selectedEntry.category}</span>}
                  </div>
                  {selectedEntry.tags.length > 0 && (
                    <div className="flex flex-wrap gap-1 mt-2">
                      {selectedEntry.tags.map(tag => (
                        <span key={tag} className="px-2 py-0.5 bg-primary/10 text-primary text-xs rounded">{tag}</span>
                      ))}
                    </div>
                  )}
                  {selectedEntry.summary && (
                    <p className="text-sm text-muted-foreground mt-2 line-clamp-3">{selectedEntry.summary}</p>
                  )}
                </div>
                <div className="flex gap-2 flex-wrap">
                  <button onClick={() => openFileInOs(selectedEntry.path).catch(() => {})} className="px-3 py-1.5 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1 hover:bg-secondary/90">
                    <Play className="w-3 h-3" /> Open
                  </button>
                  <button onClick={() => revealInOsExplorer(selectedEntry.path).catch(() => {})} className="px-3 py-1.5 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1 hover:bg-secondary/90">
                    <ExternalLink className="w-3 h-3" /> Reveal
                  </button>
                  <button onClick={() => navigator.clipboard.writeText(selectedEntry.path)} className="px-3 py-1.5 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1 hover:bg-secondary/90">
                    <Copy className="w-3 h-3" /> Copy Path
                  </button>
                  <button onClick={() => { setSelectedEntry(null); onCloseInspector?.() }} className="px-3 py-1.5 bg-secondary text-secondary-foreground rounded text-sm flex items-center gap-1 hover:bg-secondary/90">
                    <ChevronRight className="w-3 h-3" /> Close
                  </button>
                </div>
              </div>
            </div>
            
            {/* Related Files / Folder Suggestions would go here using FileInspectorCard */}
            <div className="p-4">
              <FileInspectorCardWrapper file={selectedEntry} />
            </div>
          </div>
        )}
      </div>
    </div>
  )
}

// Wrapper to use FileInspectorCard with DirectoryEntry
function FileInspectorCardWrapper({ file }: { file: DirectoryEntry }) {
  // We'll render a simplified version inline since FileInspectorCard expects SearchResult
  return (
    <div className="space-y-4">
      <div className="bg-card border border-border rounded-lg p-4">
        <h3 className="font-semibold mb-3 flex items-center gap-2">
          <File className="w-4 h-4" />
          File Details
        </h3>
        <div className="space-y-2 text-sm">
          <div className="flex justify-between">
            <span className="text-muted-foreground">Path</span>
            <span className="truncate max-w-[200px] font-mono">{file.path}</span>
          </div>
          <div className="flex justify-between">
            <span className="text-muted-foreground">Size</span>
            <span>{formatBytes(file.size)}</span>
          </div>
          <div className="flex justify-between">
            <span className="text-muted-foreground">Modified</span>
            <span>{formatDate(file.modified)}</span>
          </div>
          {file.category && (
            <div className="flex justify-between">
              <span className="text-muted-foreground">Category</span>
              <span className="px-1.5 py-0.5 bg-secondary rounded">{file.category}</span>
            </div>
          )}
        </div>
      </div>
      
      {file.summary && (
        <div className="bg-card border border-border rounded-lg p-4">
          <h3 className="font-semibold mb-2">Summary</h3>
          <p className="text-sm text-muted-foreground">{file.summary}</p>
        </div>
      )}
      
      {file.tags.length > 0 && (
        <div className="bg-card border border-border rounded-lg p-4">
          <h3 className="font-semibold mb-2">Tags</h3>
          <div className="flex flex-wrap gap-1">
            {file.tags.map(tag => (
              <span key={tag} className="px-2 py-0.5 bg-primary/10 text-primary text-xs rounded">{tag}</span>
            ))}
          </div>
        </div>
      )}
    </div>
  )
}