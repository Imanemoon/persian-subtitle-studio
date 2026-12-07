import { useEffect, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";

/**
 * رها کردن فایل/پوشه در پنجرهٔ Tauri.
 *
 * WebView ویندوز رویداد HTML5 drag & drop را تحویل نمی‌دهد؛ منبع حقیقت
 * `onDragDropEvent` خود Tauri است که مسیرهای واقعی دیسک را می‌دهد. همین
 * مکانیزم برای فایل، چند فایل و پوشه یکسان کار می‌کند.
 */
export function useNativeFileDrop(onDrop: (paths: string[]) => void): boolean {
  const [dragging, setDragging] = useState(false);
  const onDropRef = useRef(onDrop);

  useEffect(() => {
    onDropRef.current = onDrop;
  }, [onDrop]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;

    (async () => {
      try {
        const un = await getCurrentWebview().onDragDropEvent((event) => {
          const payload = event.payload;
          if (payload.type === "enter" || payload.type === "over") {
            setDragging(true);
            return;
          }
          if (payload.type === "leave") {
            setDragging(false);
            return;
          }
          setDragging(false);
          if (payload.paths.length > 0) onDropRef.current(payload.paths);
        });
        if (disposed) un();
        else unlisten = un;
      } catch {
        // پیش‌نمایش مرورگر / محیط بدون Tauri — بدون drag & drop بومی
      }
    })();

    // اگر پنجره فوکوسش را از دست بدهد، حالت drag گیر نمی‌کند.
    const clear = () => setDragging(false);
    window.addEventListener("blur", clear);

    return () => {
      disposed = true;
      unlisten?.();
      window.removeEventListener("blur", clear);
    };
  }, []);

  return dragging;
}
