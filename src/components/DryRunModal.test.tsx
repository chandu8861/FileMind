import { describe, it, expect, vi, beforeEach } from 'vitest'
import { render, screen, fireEvent, waitFor } from '@testing-library/react'
import { DryRunModal } from './DryRunModal'
import { useDryRunStore } from '../stores'
import { executeActionPlan } from '../hooks/useTauriApi'

vi.mock('../hooks/useTauriApi', () => ({
  executeActionPlan: vi.fn().mockResolvedValue(undefined),
}))

describe('DryRunModal', () => {
  beforeEach(() => {
    useDryRunStore.setState({
      mode: 'shortcut',
      plan: null,
      dryRun: null,
      executing: false,
      error: null,
    })
    vi.mocked(executeActionPlan).mockResolvedValue(undefined)
  })

  it('renders the modal and defaults to virtual shortcut mode', () => {
    render(<DryRunModal open={true} onClose={vi.fn()} />)
    expect(screen.getByText('Dry Run — Action Plan')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Virtual Smart Folder/ })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Move Files on Disk/ })).toBeInTheDocument()
    expect(useDryRunStore.getState().mode).toBe('shortcut')
  })

  it('toggles to move-on-disk mode', () => {
    render(<DryRunModal open={true} onClose={vi.fn()} />)
    fireEvent.click(screen.getByRole('button', { name: /Move Files on Disk/ }))
    expect(useDryRunStore.getState().mode).toBe('move')
    expect(screen.getByText(/Physical move/)).toBeInTheDocument()
  })

  it('shows before/after tree diff for planned operations', () => {
    useDryRunStore.setState({
      plan: {
        operations: [
          { op_type: 'move', source_path: '/a/old.txt', target_path: '/a/new.txt', reason: 'rename' },
          { op_type: 'create_shortcut', source_path: '/b/file.pdf', target_path: '/c/shortcut.lnk', reason: 'virtual ref' },
        ],
        mode: 'shortcut',
      },
    })
    render(<DryRunModal open={true} onClose={vi.fn()} />)
    expect(screen.getByText('Before (on disk)')).toBeInTheDocument()
    expect(screen.getByText('/a/old.txt')).toBeInTheDocument()
    expect(screen.getByText('/b/file.pdf')).toBeInTheDocument()
    expect(screen.getByText('After (planned)')).toBeInTheDocument()
    expect(screen.getByText('/a/new.txt')).toBeInTheDocument()
    expect(screen.getByText('/c/shortcut.lnk')).toBeInTheDocument()
  })

  it('runs a dry run and shows disk impact', async () => {
    vi.mocked(executeActionPlan).mockResolvedValueOnce({
      tx_id: 'tx-1',
      operations: [],
      affected_files: 2,
      reclaimed_space: 1024 * 1024,
      warnings: [],
    })
    useDryRunStore.setState({
      plan: { operations: [], mode: 'shortcut' },
    })
    render(<DryRunModal open={true} onClose={vi.fn()} />)
    fireEvent.click(screen.getByRole('button', { name: /Run Dry Run/ }))
    await waitFor(() => expect(screen.getByText('2')).toBeInTheDocument())
    expect(
      screen.getByText((_, el) => el?.tagName === 'P' && (el.textContent ?? '').includes('1 MB')),
    ).toBeInTheDocument()
    expect(executeActionPlan).toHaveBeenCalledWith(
      { operations: [], mode: 'shortcut' },
      true,
    )
  })

  it('is hidden when open is false', () => {
    render(<DryRunModal open={false} onClose={vi.fn()} />)
    expect(screen.queryByText('Dry Run — Action Plan')).not.toBeInTheDocument()
  })
})
