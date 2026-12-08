import { useEffect, useRef, useState, type DragEvent } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";

export function useFileDrop<T extends HTMLElement>(busy: boolean, addFiles: (paths: string[]) => void) {
  const targetRef = useRef<T>(null);
  const [active, setActive] = useState(false);
  useEffect(() => {
    if (!("__TAURI_INTERNALS__" in window)) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void getCurrentWindow().onDragDropEvent(({ payload }) => {
      if (payload.type === "leave") { setActive(false); return; }
      const bounds = targetRef.current?.getBoundingClientRect();
      const scale = window.devicePixelRatio || 1;
      const x = payload.position.x / scale;
      const y = payload.position.y / scale;
      const inside = !!bounds && x >= bounds.left && x <= bounds.right && y >= bounds.top && y <= bounds.bottom;
      if (payload.type === "enter" || payload.type === "over") { setActive(!busy && inside); return; }
      setActive(false);
      if (!busy && inside) addFiles(payload.paths);
    }).then((cleanup) => { if (disposed) cleanup(); else unlisten = cleanup; }).catch(() => undefined);
    return () => { disposed = true; unlisten?.(); };
  }, [busy, addFiles]);

  return {
    ref: targetRef,
    active,
    onDragEnter: (event: DragEvent<T>) => { event.preventDefault(); if (!busy) setActive(true); },
    onDragOver: (event: DragEvent<T>) => event.preventDefault(),
    onDragLeave: (event: DragEvent<T>) => { if (!(event.relatedTarget instanceof Node) || !event.currentTarget.contains(event.relatedTarget)) setActive(false); },
    onDrop: (event: DragEvent<T>) => {
      event.preventDefault();
      setActive(false);
      const paths = Array.from(event.dataTransfer.files).map((file) => (file as File & { path?: string }).path).filter((path): path is string => Boolean(path));
      if (!busy) addFiles(paths);
    },
  };
}
