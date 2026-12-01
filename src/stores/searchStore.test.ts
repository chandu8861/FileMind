import { renderHook, act } from '@testing-library/react';
import { useSearchStore } from '../stores';

describe('useSearchStore', () => {
  beforeEach(() => {
    useSearchStore.setState({
      query: '',
      mode: 'hybrid',
      results: [],
      loading: false,
      error: null,
    });
  });

  it('should set query', () => {
    const { result } = renderHook(() => useSearchStore());
    act(() => {
      result.current.setQuery('test query');
    });
    expect(result.current.query).toBe('test query');
  });

  it('should set mode', () => {
    const { result } = renderHook(() => useSearchStore());
    act(() => {
      result.current.setMode('semantic');
    });
    expect(result.current.mode).toBe('semantic');
  });

  it('should clear results and query', () => {
    const { result } = renderHook(() => useSearchStore());
    act(() => {
      result.current.setQuery('test');
      result.current.setMode('keyword');
    });
    act(() => {
      result.current.clear();
    });
    expect(result.current.query).toBe('');
    expect(result.current.results).toEqual([]);
    expect(result.current.error).toBeNull();
  });
});