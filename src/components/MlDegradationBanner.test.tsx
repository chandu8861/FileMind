import { describe, it, expect, vi } from 'vitest'
import { render, screen, fireEvent } from '@testing-library/react'
import { MlDegradationBanner } from './MlDegradationBanner'

describe('MlDegradationBanner', () => {
  it('renders nothing when ML is healthy', () => {
    const { container } = render(
      <MlDegradationBanner
        mlStatus={{ initialized: true, model_profile: 'standard', embedding_dim: 384, status: 'healthy' }}
        onOpenSettings={vi.fn()}
      />,
    )
    expect(container.firstChild).toBeNull()
    expect(screen.queryByText('ML Engine Degraded')).not.toBeInTheDocument()
  })

  it('renders nothing when ML status is not degraded', () => {
    render(
      <MlDegradationBanner
        mlStatus={{ initialized: false, model_profile: 'lite', embedding_dim: 384 }}
        onOpenSettings={vi.fn()}
      />,
    )
    expect(screen.queryByText('ML Engine Degraded')).not.toBeInTheDocument()
  })

  it('shows the degraded banner with engine, model hash and settings link', () => {
    const onOpenSettings = vi.fn()
    render(
      <MlDegradationBanner
        mlStatus={{
          initialized: true,
          model_profile: 'standard',
          embedding_dim: 384,
          status: 'degraded',
          engine: 'ort',
          model_sha256: 'e3b0c44298fc1c149afbf4c8996fb924',
        }}
        onOpenSettings={onOpenSettings}
      />,
    )
    expect(screen.getByText('ML Engine Degraded')).toBeInTheDocument()
    expect(screen.getByText(/ort/)).toBeInTheDocument()
    expect(screen.getByText(/e3b0c44298fc1c14/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Open Model Manager/ })).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: /Open Model Manager/ }))
    expect(onOpenSettings).toHaveBeenCalledTimes(1)
  })
})
