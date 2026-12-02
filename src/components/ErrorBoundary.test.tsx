import { describe, it, expect, vi } from 'vitest'
import { render, screen, fireEvent } from '@testing-library/react'
import { ErrorBoundary } from './ErrorBoundary'

function Boom({ message }: { message: string }) {
  throw new Error(message)
}

describe('ErrorBoundary', () => {
  it('renders children normally when no error occurs', () => {
    render(
      <ErrorBoundary fallback={({ error }) => <div data-testid="fallback">{error.message}</div>}>
        <span data-testid="children">workspace content</span>
      </ErrorBoundary>,
    )
    expect(screen.getByTestId('children')).toBeInTheDocument()
    expect(screen.queryByTestId('fallback')).not.toBeInTheDocument()
  })

  it('shows fallback when a child throws', () => {
    render(
      <ErrorBoundary
        fallback={({ error, reset }) => (
          <div data-testid="fallback">
            <span data-testid="error-message">{error.message}</span>
            <button data-testid="reset" onClick={reset}>
              Restore workspace
            </button>
          </div>
        )}
      >
        <Boom message="kaboom" />
      </ErrorBoundary>,
    )
    expect(screen.getByTestId('error-message')).toHaveTextContent('kaboom')
    expect(screen.queryByTestId('children')).not.toBeInTheDocument()
  })

  it('resets and re-renders children after reset', () => {
    render(
      <ErrorBoundary
        fallback={({ error, reset }) => (
          <div data-testid="fallback">
            <span data-testid="error-message">{error.message}</span>
            <button data-testid="reset" onClick={reset}>
              Restore workspace
            </button>
          </div>
        )}
      >
        <Boom message="kaboom" />
      </ErrorBoundary>,
    )
    expect(screen.getByTestId('error-message')).toHaveTextContent('kaboom')
    fireEvent.click(screen.getByTestId('reset'))
    expect(screen.queryByTestId('fallback')).not.toBeInTheDocument()
  })
})
