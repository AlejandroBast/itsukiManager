import { useEffect, useRef } from "react";
import chewingUrl from "../assets/images/itsuki/chewing.webp";
import blinkUrl from "../assets/images/itsuki/blink.webp";
import finishUrl from "../assets/images/itsuki/finish_chewing.webp";
import smileUrl from "../assets/images/itsuki/smile.webp";

/**
 * Itsuki masticando mientras dura un trabajo. Máquina de estados de la guía de
 * animación: `chewing` en bucle (a veces un ciclo de `blink`); al terminar bien,
 * acaba el ciclo en curso, pasa a `finish_chewing` y `smile`, y se queda en el
 * último cuadro. Los cuadros salen del tiempo transcurrido (no de temporizadores),
 * así que si el navegador salta alguno, los límites de ciclo se respetan igual.
 */

type State = "chewing" | "blink" | "finish_chewing" | "smile";

const FRAME_MS = 1000 / 24;
const COLS = 8; // columnas de cada hoja (scripts/itsuki_sprites.py)
const SHEETS: Record<State, { url: string; count: number }> = {
  chewing: { url: chewingUrl, count: 40 },
  blink: { url: blinkUrl, count: 29 },
  finish_chewing: { url: finishUrl, count: 32 },
  smile: { url: smileUrl, count: 31 },
};
/** Tras la sonrisa, cuánto se mantiene antes de avisar de que ha terminado. */
const SMILE_HOLD_MS = 450;

// Precarga: al abrir la app las hojas ya están decodificadas cuando hacen falta.
for (const { url } of Object.values(SHEETS)) {
  const img = new Image();
  img.src = url;
  void img.decode().catch(() => undefined);
}

function reducedMotion(): boolean {
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/** Ciclos de `chewing` hasta el próximo parpadeo (varía para no ser repetitivo). */
function nextBlink(): number {
  return 2 + Math.floor(Math.random() * 3);
}

function paint(el: HTMLElement, state: State, frame: number) {
  const { url, count } = SHEETS[state];
  const rows = Math.ceil(count / COLS);
  const col = frame % COLS;
  const row = Math.floor(frame / COLS);
  el.style.backgroundImage = `url(${url})`;
  el.style.backgroundSize = `${COLS * 100}% ${rows * 100}%`;
  el.style.backgroundPosition = `${(col / (COLS - 1)) * 100}% ${rows > 1 ? (row / (rows - 1)) * 100 : 0}%`;
}

export function ItsukiLoader({ done, onFinished }: { done: boolean; onFinished?: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const doneRef = useRef(done);
  const finishedRef = useRef(onFinished);
  doneRef.current = done;
  finishedRef.current = onFinished;

  useEffect(() => {
    const el = ref.current;
    if (!el) return;

    if (reducedMotion()) {
      // Sin movimiento: cara quieta y, al acabar, directamente la sonrisa.
      let timer = 0;
      const check = () => {
        if (doneRef.current) {
          paint(el, "smile", SHEETS.smile.count - 1);
          timer = window.setTimeout(() => finishedRef.current?.(), SMILE_HOLD_MS);
        } else {
          paint(el, "chewing", 0);
          timer = window.setTimeout(check, 100);
        }
      };
      check();
      return () => clearTimeout(timer);
    }

    let state: State = "chewing";
    let start = performance.now();
    let first = 0; // primer cuadro del estado (1 si se omite el duplicado de la unión)
    let untilBlink = nextBlink();
    let finishedAt = 0;
    let raf = 0;
    let shown = "";

    const enter = (next: State, at: number, skipFirst = false) => {
      state = next;
      start = at;
      first = skipFirst ? 1 : 0;
    };

    const tick = (now: number) => {
      // Recorre todos los límites de ciclo vencidos aunque se hayan saltado cuadros.
      for (;;) {
        const count = SHEETS[state].count - first;
        const end = start + count * FRAME_MS;
        if (state === "smile" || now < end) break;
        if (state === "finish_chewing") {
          // Su último cuadro es el primero de `smile`: se omite para no pausar.
          enter("smile", end, true);
        } else if (doneRef.current) {
          enter("finish_chewing", end);
        } else if (state === "chewing" && --untilBlink <= 0) {
          untilBlink = nextBlink();
          enter("blink", end);
        } else {
          enter("chewing", end);
        }
      }

      const count = SHEETS[state].count;
      const frame = Math.min(count - 1, first + Math.floor((now - start) / FRAME_MS));
      const key = `${state}:${frame}`;
      if (key !== shown) {
        paint(el, state, frame);
        shown = key;
      }

      if (state === "smile" && frame === count - 1) {
        if (!finishedAt) finishedAt = now;
        if (now - finishedAt >= SMILE_HOLD_MS) {
          finishedRef.current?.();
          return; // se queda en el último cuadro
        }
      }
      raf = requestAnimationFrame(tick);
    };

    paint(el, "chewing", 0);
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, []);

  return <div ref={ref} className="itsuki-loader" aria-hidden="true" />;
}
