import {
  useCallback,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type PointerEventHandler,
} from 'react';

const MIN_MAIN_WIDTH = 320;

function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), max);
}

function readStoredWidth(key: string, fallback: number, min: number, max: number): number {
  try {
    const raw = window.localStorage.getItem(key);
    if (raw !== null) {
      const n = Number(raw);
      if (Number.isFinite(n) && n >= min && n <= max) return n;
    }
  } catch {
    // ignore storage errors
  }
  return fallback;
}

function persistWidth(key: string, value: number): void {
  try {
    window.localStorage.setItem(key, String(Math.round(value)));
  } catch {
    // ignore storage errors
  }
}

export interface ResizableDrawerHandleProps {
  onPointerDown: PointerEventHandler<HTMLDivElement>;
  onPointerMove: PointerEventHandler<HTMLDivElement>;
  onPointerUp: PointerEventHandler<HTMLDivElement>;
  onPointerCancel: PointerEventHandler<HTMLDivElement>;
}

export interface ResizableDrawerResult {
  width: number;
  style: CSSProperties;
  handleProps: ResizableDrawerHandleProps;
}

export function useResizableDrawer(
  storageKey: string,
  defaultWidth: number,
  minWidth = 320,
  maxWidth = 900,
): ResizableDrawerResult {
  const [width, setWidth] = useState(() =>
    readStoredWidth(storageKey, defaultWidth, minWidth, maxWidth),
  );
  const widthRef = useRef(width);
  widthRef.current = width;
  const dragRef = useRef<{ pointerId: number; startX: number; startWidth: number } | null>(null);

  const onPointerDown = useCallback<PointerEventHandler<HTMLDivElement>>((e) => {
    if (e.pointerType === 'mouse' && e.button !== 0) return;
    e.preventDefault();
    try {
      e.currentTarget.setPointerCapture(e.pointerId);
    } catch {
      // ignore capture errors
    }
    dragRef.current = {
      pointerId: e.pointerId,
      startX: e.clientX,
      startWidth: widthRef.current,
    };
  }, []);

  const onPointerMove = useCallback<PointerEventHandler<HTMLDivElement>>(
    (e) => {
      const drag = dragRef.current;
      if (!drag || drag.pointerId !== e.pointerId) return;
      e.preventDefault();
      const maxAllowed = Math.max(
        minWidth,
        Math.min(maxWidth, window.innerWidth - MIN_MAIN_WIDTH),
      );
      const next = clamp(drag.startWidth - (e.clientX - drag.startX), minWidth, maxAllowed);
      widthRef.current = next;
      setWidth(next);
    },
    [minWidth, maxWidth],
  );

  const onPointerEnd = useCallback<PointerEventHandler<HTMLDivElement>>(
    (e) => {
      const drag = dragRef.current;
      if (!drag || drag.pointerId !== e.pointerId) return;
      dragRef.current = null;
      try {
        e.currentTarget.releasePointerCapture(e.pointerId);
      } catch {
        // ignore release errors
      }
      persistWidth(storageKey, widthRef.current);
    },
    [storageKey],
  );

  const style = useMemo(
    () => ({ '--drawer-w': `${width}px` }) as CSSProperties,
    [width],
  );

  return {
    width,
    style,
    handleProps: {
      onPointerDown,
      onPointerMove,
      onPointerUp: onPointerEnd,
      onPointerCancel: onPointerEnd,
    },
  };
}
