import { useEffect, useState } from 'react';

/**
 * Compute live broadcast duration in whole seconds from an RFC3339 `startedAt`
 * timestamp, falling back to an HLS/player-supplied `fallbackSecs` estimate.
 */
export function computeUptimeSeconds(
  startedAt?: string | null,
  fallbackSecs?: number | null,
  nowMs: number = Date.now()
): number {
  if (startedAt) {
    const startMs = Date.parse(startedAt);
    if (Number.isFinite(startMs) && startMs > 0) {
      const diff = Math.floor((nowMs - startMs) / 1000);
      if (diff >= 0 && diff < 7 * 86400) {
        return diff;
      }
    }
  }
  if (typeof fallbackSecs === 'number' && Number.isFinite(fallbackSecs) && fallbackSecs >= 0) {
    return Math.floor(fallbackSecs);
  }
  return 0;
}

/**
 * Format seconds as `HH:MM:SS` (when >= 1h) or `MM:SS` for player HUD and tooltips.
 */
export function formatDurationClock(totalSecs: number): string {
  const s = Math.max(0, Math.floor(Number.isFinite(totalSecs) ? totalSecs : 0));
  const hours = Math.floor(s / 3600);
  const mins = Math.floor((s % 3600) / 60);
  const secs = s % 60;
  const mm = String(mins).padStart(2, '0');
  const ss = String(secs).padStart(2, '0');
  if (hours > 0) {
    return `${String(hours).padStart(2, '0')}:${mm}:${ss}`;
  }
  return `${mm}:${ss}`;
}

/**
 * Format broadcast duration compactly in Turkish for cards and drawers (`2s 39dk`, `42dk`, `<1dk`).
 */
export function formatUptimeCompact(totalSecs: number): string {
  const s = Math.max(0, Math.floor(Number.isFinite(totalSecs) ? totalSecs : 0));
  const totalMins = Math.floor(s / 60);
  if (totalMins < 1) return '<1dk';
  const hours = Math.floor(totalMins / 60);
  const mins = totalMins % 60;
  if (hours === 0) return `${mins}dk`;
  if (mins === 0) return `${hours}s`;
  return `${hours}s ${mins}dk`;
}

/**
 * Shared wall-clock ticker hook that fires every `intervalMs` only while `enabled` is true.
 */
export function useNowTick(enabled: boolean, intervalMs: number = 1000): number {
  const [nowMs, setNowMs] = useState(() => Date.now());

  useEffect(() => {
    if (!enabled) return;
    setNowMs(Date.now());
    const id = window.setInterval(() => {
      setNowMs(Date.now());
    }, intervalMs);
    return () => window.clearInterval(id);
  }, [enabled, intervalMs]);

  return nowMs;
}
