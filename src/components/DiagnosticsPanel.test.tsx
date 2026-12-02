import { describe, it, expect, vi, beforeEach } from 'vitest'
import { render, screen, fireEvent, act } from '@testing-library/react'
import { DiagnosticsPanel } from './DiagnosticsPanel'
import { useDiagnosticsStore } from '../stores'

vi.mock('../hooks/useTauriApi', () => ({
  getIndexHealth: vi.fn(),
  getIndexProgress: vi.fn(),
  getFilesToResume: vi.fn(),
  optimizeDatabase: vi.fn().mockResolvedValue(undefined),
  exportDiagnosticBundle: vi.fn().mockResolvedValue('{}'),
}))

const health = {
  db_size_bytes: 50 * 1024 * 1024,
  file_count: 1234,
  chunk_count: 5678,
  vector_count: 1000,
  fts_size: 500,
  orphan_chunks: 3,
  integrity_ok: true,
  model_id: 'filemind-lite-v1',
  model_sha256: 'e3b0c44298fc1c149afbf4c8996fb924',
  embedding_dim: 384,
  wal_size_bytes: 64 * 1024,
  ml_engine_status: 'healthy' as const,
  last_checkpoint_at: Date.now(),
}

const progress = {
  total_files: 2000,
  discovered: 1244,
  extracting: 0,
  embedding: 0,
  indexed: 1234,
  error: 0,
}

describe('DiagnosticsPanel', () => {
  const setupStore = (overrides = {}) => {
    useDiagnosticsStore.setState({
      health,
      progress,
      filesToResume: [],
      loading: false,
      error: null,
      optimizeResult: null,
      exportResult: null,
      bundle: null,
      ...overrides,
    })
  }

  beforeEach(() => {
    setupStore()
  })

  it('renders total, indexed, pending and error counts', () => {
    setupStore()
    render(<DiagnosticsPanel />)
    expect(screen.getByText('Index Health Diagnostics')).toBeInTheDocument()
    expect(screen.getByText('2,000')).toBeInTheDocument()
    expect(screen.getByText('1,234')).toBeInTheDocument()
    expect(screen.getByText('10')).toBeInTheDocument() // pending = discovered + extracting + embedding - indexed
    expect(screen.getByText('No errors')).toBeInTheDocument()
  })

  it('renders db size, wal size, orphaned chunks and integrity', () => {
    setupStore()
    render(<DiagnosticsPanel />)
    expect(screen.getByText(/47.7 MB|50 MB/)).toBeInTheDocument()
    expect(screen.getByText('3')).toBeInTheDocument()
    expect(screen.getByText('PRAGMA integrity_check passed')).toBeInTheDocument()
  })

  it('renders model SHA-256 and ML engine status', () => {
    setupStore()
    render(<DiagnosticsPanel />)
    expect(screen.getByText(/e3b0c44298fc1c14/)).toBeInTheDocument()
    expect(screen.getByText(/healthy/)).toBeInTheDocument()
  })

  it('lists files to resume when present', async () => {
    setupStore({
      filesToResume: [
        {
          file_id: 7,
          state: 'extracting',
          current_step: 'chunking',
          progress_percent: 45,
          error_msg: null,
          updated_at: Date.now(),
          created_at: Date.now(),
        },
      ],
    })
    render(<DiagnosticsPanel />)
    expect(screen.getByText('Files to Resume (crash recovery)')).toBeInTheDocument()
    expect(screen.getByText('7')).toBeInTheDocument()
    expect(screen.getByText('45%')).toBeInTheDocument()
  })

  it('shows optimize button and updates state on click', async () => {
    setupStore()
    render(<DiagnosticsPanel />)
    expect(screen.getByRole('button', { name: /Optimize & Compact DB/ })).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: /Optimize & Compact DB/ }))
    act(() => {
      useDiagnosticsStore.setState({ optimizeResult: 'ok' })
    })
    expect(screen.getByText('VACUUM + ANALYZE complete')).toBeInTheDocument()
  })

  it('shows export button and updates state on click', async () => {
    setupStore()
    render(<DiagnosticsPanel />)
    expect(screen.getByRole('button', { name: /Export Diagnostic Bundle/ })).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: /Export Diagnostic Bundle/ }))
    act(() => {
      useDiagnosticsStore.setState({ exportResult: 'ok', bundle: '{}' })
    })
    expect(screen.getByText('Bundle downloaded')).toBeInTheDocument()
  })
})