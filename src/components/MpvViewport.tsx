import React, { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { tauriApi } from '../lib/tauri';

interface MpvViewportProps {
  slotId?: string;
  visible: boolean;
  aboveParent?: boolean;
  className?: string;
  onClick?: () => void;
  onDoubleClick?: () => void;
  onMouseMove?: () => void;
  onMouseLeave?: () => void;
  onWheel?: (event: React.WheelEvent<HTMLDivElement>) => void;
  children?: React.ReactNode;
}

let transparentHolders = 0;

function acquireTransparentBackdrop(): void {
  transparentHolders += 1;
  document.documentElement.classList.add('mpv-transparent');
}

function releaseTransparentBackdrop(): void {
  transparentHolders = Math.max(0, transparentHolders - 1);
  if (transparentHolders === 0) {
    document.documentElement.classList.remove('mpv-transparent');
  }
}

/**
 * Transparent DOM hole over the Win32 native `libmpv` child HWND.
 * Tracks container coordinates with `ResizeObserver` + DPI scale factor and forwards
 * physical pixel geometry to Rust's `SetWindowPos` without flooding IPC.
 */
export const MpvViewport: React.FC<MpvViewportProps> = ({
  slotId = 'main',
  visible,
  aboveParent = false,
  className = '',
  onClick,
  onDoubleClick,
  onMouseMove,
  onMouseLeave,
  onWheel,
  children,
}) => {
  const containerRef = useRef<HTMLDivElement>(null);
  const lastSentRef = useRef<{
    x: number;
    y: number;
    w: number;
    h: number;
    scale: number;
    aboveParent: boolean;
  } | null>(null);
  const [surfaceReady, setSurfaceReady] = useState(false);
  const visibleRef = useRef(visible);
  visibleRef.current = visible;
  const aboveParentRef = useRef(aboveParent);
  aboveParentRef.current = aboveParent;
  const surfaceReadyRef = useRef(surfaceReady);
  surfaceReadyRef.current = surfaceReady;
  const revealSeqRef = useRef(0);
  const revealInFlightRef = useRef(false);

  const punchThrough = visible && !aboveParent && surfaceReady;

  // Enable WebView2 background transparency ONLY AFTER native behind-parent HWND is positioned & shown
  useLayoutEffect(() => {
    if (!punchThrough) return;
    acquireTransparentBackdrop();
    return () => {
      releaseTransparentBackdrop();
    };
  }, [punchThrough]);

  // Strictly order bounds -> show -> punch-through transparency on visibility or mode changes
  useLayoutEffect(() => {
    let cancelled = false;
    const seq = ++revealSeqRef.current;
    revealInFlightRef.current = false;
    setSurfaceReady(false);

    if (!visible) {
      void tauriApi.mpvSetVisible(false, slotId, false).catch(() => {});
      return () => {
        cancelled = true;
      };
    }

    const el = containerRef.current;
    if (!el) {
      return () => {
        cancelled = true;
      };
    }

    const rect = el.getBoundingClientRect();
    const dpr = window.devicePixelRatio || 1;
    const x = Math.round(rect.left * 100) / 100;
    const y = Math.round(rect.top * 100) / 100;
    const w = Math.max(0, Math.round(rect.width * 100) / 100);
    const h = Math.max(0, Math.round(rect.height * 100) / 100);
    const targetAbove = Boolean(aboveParent);

    if (w <= 0 || h <= 0) {
      return () => {
        cancelled = true;
      };
    }

    lastSentRef.current = { x, y, w, h, scale: dpr, aboveParent: targetAbove };
    revealInFlightRef.current = true;

    void (async () => {
      try {
        await tauriApi.mpvSetBounds(x, y, w, h, dpr, slotId, targetAbove);
        if (cancelled || seq !== revealSeqRef.current) return;
        await tauriApi.mpvSetVisible(true, slotId, targetAbove);
        if (!cancelled && seq === revealSeqRef.current && !targetAbove) {
          setSurfaceReady(true);
        }
      } catch {
        /* keep opaque fallback if native host placement fails */
      } finally {
        if (seq === revealSeqRef.current) {
          revealInFlightRef.current = false;
        }
      }
    })();

    return () => {
      cancelled = true;
    };
  }, [visible, slotId, aboveParent]);

  // Synchronize bounding rect -> Win32 SetWindowPos with rAF throttling
  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;

    let rafId: number | null = null;
    let unmounted = false;

    const pushBounds = () => {
      rafId = null;
      if (unmounted || !containerRef.current) return;

      const rect = containerRef.current.getBoundingClientRect();
      const dpr = window.devicePixelRatio || 1;
      const x = Math.round(rect.left * 100) / 100;
      const y = Math.round(rect.top * 100) / 100;
      const w = Math.max(0, Math.round(rect.width * 100) / 100);
      const h = Math.max(0, Math.round(rect.height * 100) / 100);
      const targetAbove = Boolean(aboveParentRef.current);
      const isVisible = Boolean(visibleRef.current);

      const prev = lastSentRef.current;
      const boundsMatch =
        prev &&
        prev.x === x &&
        prev.y === y &&
        prev.w === w &&
        prev.h === h &&
        prev.scale === dpr &&
        prev.aboveParent === targetAbove;

      if (w <= 0 || h <= 0) {
        if (surfaceReadyRef.current) {
          setSurfaceReady(false);
        }
        if (boundsMatch) return;
        lastSentRef.current = { x, y, w, h, scale: dpr, aboveParent: targetAbove };
        void tauriApi.mpvSetBounds(x, y, w, h, dpr, slotId, targetAbove).catch(() => {});
        return;
      }

      const needsReadyReveal = isVisible && !targetAbove && !surfaceReadyRef.current;

      if (boundsMatch && (!needsReadyReveal || revealInFlightRef.current)) {
        return;
      }

      lastSentRef.current = { x, y, w, h, scale: dpr, aboveParent: targetAbove };

      if (needsReadyReveal) {
        const seq = ++revealSeqRef.current;
        revealInFlightRef.current = true;
        void (async () => {
          try {
            await tauriApi.mpvSetBounds(x, y, w, h, dpr, slotId, false);
            if (
              unmounted ||
              seq !== revealSeqRef.current ||
              !visibleRef.current ||
              aboveParentRef.current
            ) {
              return;
            }
            await tauriApi.mpvSetVisible(true, slotId, false);
            if (
              !unmounted &&
              seq === revealSeqRef.current &&
              visibleRef.current &&
              !aboveParentRef.current
            ) {
              setSurfaceReady(true);
            }
          } catch {
            /* keep opaque backdrop on IPC failure */
          } finally {
            if (seq === revealSeqRef.current) {
              revealInFlightRef.current = false;
            }
          }
        })();
        return;
      }

      void tauriApi.mpvSetBounds(x, y, w, h, dpr, slotId, targetAbove).catch(() => {});
    };

    const scheduleSync = () => {
      if (unmounted || rafId !== null) return;
      rafId = window.requestAnimationFrame(pushBounds);
    };

    // Force immediate first measurement + follow layout transitions
    scheduleSync();

    const resizeObserver = new ResizeObserver(scheduleSync);
    resizeObserver.observe(el);
    if (el.parentElement) resizeObserver.observe(el.parentElement);
    const mainEl = el.closest('main');
    if (mainEl) resizeObserver.observe(mainEl);
    resizeObserver.observe(document.documentElement);

    window.addEventListener('resize', scheduleSync);
    window.addEventListener('scroll', scheduleSync, true);

    let unlistenDpi: (() => void) | undefined;
    void tauriApi
      .onWindowDpiChanged(() => {
        lastSentRef.current = null;
        scheduleSync();
      })
      .then((fn) => {
        if (unmounted) fn();
        else unlistenDpi = fn;
      })
      .catch(() => {});

    return () => {
      unmounted = true;
      if (rafId !== null) window.cancelAnimationFrame(rafId);
      resizeObserver.disconnect();
      window.removeEventListener('resize', scheduleSync);
      window.removeEventListener('scroll', scheduleSync, true);
      unlistenDpi?.();
      lastSentRef.current = null;
      revealInFlightRef.current = false;
      void tauriApi.mpvSetVisible(false, slotId, false).catch(() => {});
    };
  }, [slotId]);

  return (
    <div
      ref={containerRef}
      onClick={onClick}
      onDoubleClick={onDoubleClick}
      onMouseMove={onMouseMove}
      onMouseLeave={onMouseLeave}
      onWheel={onWheel}
      className={`relative w-full h-full ${
        punchThrough ? 'bg-transparent' : 'bg-[#0B0D11]'
      } ${className}`}
    >
      {children}
    </div>
  );
};
