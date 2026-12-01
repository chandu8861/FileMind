import { renderHook, act } from '@testing-library/react';
import { useMlPipelineStore } from '../stores';

describe('useMlPipelineStore', () => {
  beforeEach(() => {
    useMlPipelineStore.setState({
      status: null,
      loading: false,
      error: null,
    });
  });

  it('should initialize with empty state', () => {
    const { result } = renderHook(() => useMlPipelineStore());
    expect(result.current.status).toBeNull();
    expect(result.current.loading).toBe(false);
    expect(result.current.error).toBeNull();
  });

  it('should have all required methods', () => {
    const { result } = renderHook(() => useMlPipelineStore());
    expect(typeof result.current.fetchStatus).toBe('function');
    expect(typeof result.current.initPipeline).toBe('function');
    expect(typeof result.current.embedText).toBe('function');
    expect(typeof result.current.reindex).toBe('function');
  });
});