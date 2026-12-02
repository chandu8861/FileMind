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
    // The child throws while `broken` is true (so React's render retry still
    // throws and the fallback appears). The reset button clears `broken` and
    // resets the boundary, allowing children to render.
    let broken = true
    function Conditional() {
      if (broken) throw new Error('kaboom')
      return <span data-testid="children">recovered content</span>
    }
    render(
      <ErrorBoundary
        fallback={({ error, reset }) => (
          <div data-testid="fallback">
            <span data-testid="error-message">{error.message}</span>
            <button data-testid="reset" onClick={() => { broken = false; reset() }}>
              Restore workspace
            </button>
          </div>
        )}
      >
        <Conditional />
      </ErrorBoundary>,
    )
    expect(screen.getByTestId('error-message')).toHaveTextContent('kaboom')
    fireEvent.click(screen.getByTestId('reset'))
    expect(screen.queryByTestId('fallback')).not.toBeInTheDocument()
    expect(screen.getByTestId('children')).toHaveTextContent('recovered content')
  })
})
