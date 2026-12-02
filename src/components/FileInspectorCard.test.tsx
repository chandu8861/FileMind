import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { render, screen, fireEvent, waitFor, act } from '@testing-library/react'
import { FileInspectorCard } from './FileInspectorCard'
import { useFileInspectorStore } from '../stores'
import {
  getSemanticLinksForFile,
  getFolderRecommendations,
  recordUserFeedback,
} from '../hooks/useTauriApi'
import type { SearchResult, SemanticLink, FolderRecommendation } from '../types/tauri'

vi.mock('../hooks/useTauriApi', () => ({
  getSemanticLinksForFile: vi.fn(),
  getFolderRecommendations: vi.fn(),
  recordUserFeedback: vi.fn().mockResolvedValue({ recorded: true, file_id: 42, action: 'accept' }),
}))

const file: SearchResult = {
  file_id: 42,
  name: 'quarterly-report.pdf',
  path: '/Users/me/Documents/quarterly-report.pdf',
  size: 1024 * 880,
  extension: 'pdf',
  modified: Date.now(),
  tags: ['finance'],
  score: 0.91,
  is_duplicate: false,
}

const links: SemanticLink[] = [
  {
    id: 1,
    source_type: 'file',
    source_id: 42,
    target_type: 'file',
    target_id: 99,
    link_type: 'semantic',
    strength: 0.87,
    provenance: 'embedding',
    metadata_json: undefined,
    created_at: 0,
    updated_at: 0,
  },
  {
    id: 2,
    source_type: 'file',
    source_id: 42,
    target_type: 'file',
    target_id: 100,
    link_type: 'semantic',
    strength: 0.63,
    created_at: 0,
    updated_at: 0,
  },
]

const recommendations: FolderRecommendation[] = [
  {
    folder_path: '/Users/me/Documents/Finance',
    folder_name: 'Finance',
    confidence: 0.92,
    explanation: 'Contains similar financial reports',
  },
  {
    folder_path: '/Users/me/Documents/2024',
    folder_name: '2024',
    confidence: 0.61,
    explanation: 'Files from this time period',
  },
]

describe('FileInspectorCard', () => {
  const setupStore = (overrides = {}) => {
    useFileInspectorStore.setState({
      selectedFile: file,
      links,
      recommendations,
      feedback: new Map(),
      loading: false,
      error: null,
      ...overrides,
    })
  }

  beforeEach(() => {
    vi.mocked(getSemanticLinksForFile).mockResolvedValue(links)
    vi.mocked(getFolderRecommendations).mockResolvedValue(recommendations)
    vi.mocked(recordUserFeedback).mockResolvedValue({ recorded: true, file_id: 42, action: 'accept' })
    setupStore()
  })

  afterEach(() => {
    useFileInspectorStore.setState({ selectedFile: null, links: [], recommendations: [], feedback: new Map() })
  })

  it('shows file name, path and OS action buttons', () => {
    setupStore()
    render(<FileInspectorCard file={file} />)
    expect(screen.getByText('quarterly-report.pdf')).toBeInTheDocument()
    expect(screen.getByText('/Users/me/Documents/quarterly-report.pdf')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Open File/ })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Reveal in Explorer/ })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Copy Path/ })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Copy Summary/ })).toBeInTheDocument()
  })

  it('displays related files with similarity percent', () => {
    setupStore({ links })
    render(<FileInspectorCard file={file} />)
    expect(screen.getByText(/87%/)).toBeInTheDocument()
    expect(screen.getByText(/63%/)).toBeInTheDocument()
  })

  it('displays top-3 suggested folders with confidence, reason and Accept/Dismiss', () => {
    setupStore({ recommendations })
    render(<FileInspectorCard file={file} />)
    expect(screen.getByText(/92%/)).toBeInTheDocument()
    expect(screen.getByText('Finance')).toBeInTheDocument()
    expect(screen.getByText('Contains similar financial reports')).toBeInTheDocument()
    expect(screen.getAllByRole('button', { name: /Accept/ }).length).toBeGreaterThan(0)
    expect(screen.getAllByRole('button', { name: /Dismiss/ }).length).toBeGreaterThan(0)
  })

  it('records accept feedback via record_user_feedback', async () => {
    setupStore({ recommendations })
    render(<FileInspectorCard file={file} />)
    await waitFor(() => expect(screen.getByText(/92%/)).toBeInTheDocument())
    const acceptButtons = screen.getAllByRole('button', { name: /Accept/ })
    act(() => {
      fireEvent.click(acceptButtons[0])
    })
    await waitFor(() =>
      expect(vi.mocked(recordUserFeedback)).toHaveBeenCalledWith({
        file_id: 42,
        action: 'accept',
        folder_path: '/Users/me/Documents/Finance',
        confidence: 0.92,
      }),
    )
  })

  it('records dismiss feedback', async () => {
    setupStore({ recommendations })
    render(<FileInspectorCard file={file} />)
    await waitFor(() => expect(screen.getByText(/61%/)).toBeInTheDocument())
    const dismissButtons = await screen.findAllByRole('button', { name: /Dismiss/ })
    act(() => {
      fireEvent.click(dismissButtons[0])
    })
    await waitFor(() =>
      expect(vi.mocked(recordUserFeedback)).toHaveBeenCalledWith({
        file_id: 42,
        action: 'dismiss',
        folder_path: undefined,
        confidence: undefined,
      }),
    )
  })

  it('shows empty state when no file is selected', () => {
    setupStore({ selectedFile: null })
    render(<FileInspectorCard file={null} />)
    expect(screen.getByText('Select a file to inspect')).toBeInTheDocument()
  })
})