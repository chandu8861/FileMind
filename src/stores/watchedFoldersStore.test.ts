import { renderHook, act } from '@testing-library/react';
import { useWatchedFoldersStore } from '../stores';

describe('useWatchedFoldersStore', () => {
  beforeEach(() => {
    useWatchedFoldersStore.setState({
      folders: [],
      loading: false,
      error: null,
    });
  });

  it('should initialize with empty state', () => {
    const { result } = renderHook(() => useWatchedFoldersStore());
    expect(result.current.folders).toEqual([]);
    expect(result.current.loading).toBe(false);
    expect(result.current.error).toBeNull();
  });

  it('should have all required methods', () => {
    const { result } = renderHook(() => useWatchedFoldersStore());
    expect(typeof result.current.fetch).toBe('function');
    expect(typeof result.current.add).toBe('function');
    expect(typeof result.current.remove).toBe('function');
    expect(typeof result.current.startScan).toBe('function');
    expect(typeof result.current.pauseScan).toBe('function');
    expect(typeof result.current.resumeScan).toBe('function');
  });
});