import { renderHook, act } from '@testing-library/react';
import { useSettingsStore } from '../stores';

describe('useSettingsStore', () => {
  beforeEach(() => {
    useSettingsStore.setState({
      settings: null,
      loading: false,
      error: null,
    });
  });

  it('should initialize with empty state', () => {
    const { result } = renderHook(() => useSettingsStore());
    expect(result.current.settings).toBeNull();
    expect(result.current.loading).toBe(false);
    expect(result.current.error).toBeNull();
  });

  it('should have all required methods', () => {
    const { result } = renderHook(() => useSettingsStore());
    expect(typeof result.current.fetch).toBe('function');
    expect(typeof result.current.update).toBe('function');
  });
});