import { Component, ReactNode, ErrorInfo } from 'react'

interface ErrorBoundaryProps {
  children: ReactNode
  fallback?: (props: { error: Error; reset: () => void }) => ReactNode
}

interface ErrorBoundaryState {
  hasError: boolean
  error: Error | null
}

export class ErrorBoundary extends Component<ErrorBoundaryProps, ErrorBoundaryState> {
  constructor(props: ErrorBoundaryProps) {
    super(props)
    this.state = { hasError: false, error: null }
  }

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return { hasError: true, error }
  }

  componentDidCatch(_error: Error, _errorInfo: ErrorInfo) {
    // noop: error is rendered via getDerivedStateFromError
  }

  reset = () => {
    this.setState({ hasError: false, error: null })
  }

  render() {
    if (this.state.hasError) {
      const Fallback = this.props.fallback
      if (Fallback) {
        return Fallback({ error: this.state.error!, reset: this.reset })
      }
      return (
        <div className="p-6 bg-destructive text-destructive-foreground rounded-lg border border-destructive/30">
          <h2 className="font-semibold mb-2">Something went wrong</h2>
          <p className="text-sm mb-4">{this.state.error?.message || 'An unexpected error occurred'}</p>
          <button onClick={this.reset} className="px-3 py-1 bg-secondary text-secondary-foreground rounded text-sm">
            Try again
          </button>
        </div>
      )
    }
    return this.props.children
  }
}
