// 列表拖拽排序 (Pointer Events 实现)
//
// 为什么不用 HTML5 draggable: Tauri/WebView2 在 Windows 上会接管原生拖放,
// dragstart/dragover/drop 全部收不到, 表现为「拖不动」。
// 这里用 pointerdown/move/up 自己算, 不依赖浏览器 DnD, 也支持触摸。
import { useRef, useState } from "react";

export function useDragSort<T>(
  items: T[],
  onReorder: (next: T[]) => void,
  enabled = true,
) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const [dragIndex, setDragIndex] = useState<number | null>(null);
  const [overIndex, setOverIndex] = useState<number | null>(null);
  const overRef = useRef<number | null>(null);

  /** 找出鼠标 y 落在哪一行 (data-drag-idx) */
  function rowAt(y: number): number | null {
    const rows = containerRef.current?.querySelectorAll<HTMLElement>("[data-drag-idx]");
    if (!rows || rows.length === 0) return null;
    const list = Array.from(rows);
    for (const r of list) {
      const b = r.getBoundingClientRect();
      if (y >= b.top && y < b.bottom) return Number(r.dataset.dragIdx);
    }
    // 落在空白处: 取最近的 (限 48px 内)
    let best: number | null = null;
    let bestDist = Infinity;
    for (const r of list) {
      const b = r.getBoundingClientRect();
      const d = Math.min(Math.abs(y - b.top), Math.abs(y - b.bottom));
      if (d < bestDist) {
        bestDist = d;
        best = Number(r.dataset.dragIdx);
      }
    }
    return bestDist <= 48 ? best : null;
  }

  /** 最近的可滚动祖先 (拖到边缘时自动滚动) */
  function scrollerOf(el: Element | null): HTMLElement | null {
    let n = el as HTMLElement | null;
    while (n) {
      const st = getComputedStyle(n);
      if (
        /(auto|scroll)/.test(st.overflowY) &&
        n.scrollHeight > n.clientHeight + 4
      ) {
        return n;
      }
      n = n.parentElement;
    }
    return document.querySelector<HTMLElement>(".main-scroll");
  }

  /** 在行上 onPointerDown 时调用 */
  function start(from: number, e: React.PointerEvent) {
    if (!enabled || e.button !== 0) return;
    // 点在按钮/输入框上时交给它们自己处理 (播放、删除等)
    const target = e.target as HTMLElement;
    if (target.closest("button, input, select, textarea, a")) return;

    const startY = e.clientY;
    let active = false;
    let lastY = startY;
    let raf = 0;
    const scroller = scrollerOf(
      containerRef.current ?? (e.target as HTMLElement),
    );

    /** 拖到滚动容器上下边缘时持续滚动 (否则指到顶也只能停在原地) */
    const tick = () => {
      if (!active || !scroller) return;
      const r = scroller.getBoundingClientRect();
      const EDGE = 96;
      let dy = 0;
      if (lastY < r.top + EDGE) {
        dy = -Math.ceil((r.top + EDGE - lastY) / 2.4);
      } else if (lastY > r.bottom - EDGE) {
        dy = Math.ceil((lastY - (r.bottom - EDGE)) / 2.4);
      }
      if (dy !== 0) {
        const before = scroller.scrollTop;
        scroller.scrollTop = before + dy;
        if (scroller.scrollTop !== before) {
          const idx = rowAt(lastY);
          overRef.current = idx;
          setOverIndex(idx);
        }
      }
      raf = requestAnimationFrame(tick);
    };

    const onMove = (ev: PointerEvent) => {
      if (!active) {
        if (Math.abs(ev.clientY - startY) < 5) return; // 5px 阈值, 区分点击
        active = true;
        setDragIndex(from);
        document.body.classList.add("drag-sorting");
        raf = requestAnimationFrame(tick);
      }
      lastY = ev.clientY;
      const idx = rowAt(ev.clientY);
      overRef.current = idx;
      setOverIndex(idx);
      ev.preventDefault();
    };

    const finish = () => {
      if (raf) cancelAnimationFrame(raf);
      raf = 0;
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", finish);
      window.removeEventListener("pointercancel", finish);
      document.body.classList.remove("drag-sorting");
      if (active) {
        const to = overRef.current;
        if (to !== null && to !== from) {
          const next = [...items];
          const [moved] = next.splice(from, 1);
          next.splice(to, 0, moved);
          onReorder(next);
        }
        setDragIndex(null);
        setOverIndex(null);
        overRef.current = null;
      }
    };

    window.addEventListener("pointermove", onMove, { passive: false });
    window.addEventListener("pointerup", finish);
    window.addEventListener("pointercancel", finish);
  }

  return { containerRef, dragIndex, overIndex, enabled, start };
}
