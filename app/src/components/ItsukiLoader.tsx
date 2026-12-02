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
 *
 * Se dibuja en un canvas con las hojas ya decodificadas: cambiar el
 * `background-image` de una hoja a otra hacía que Chromium la decodificara de
 * forma asíncrona y pintara un cuadro vacío (parpadeo) en cada cambio de estado.
 */

type State = "chewing" | "blink" | "finish_chewing" | "smile";

const FRAME_MS = 1000 / 24;
const COLS = 8; // columnas de cada hoja (scripts/itsuki_sprites.py)
const CELL = 256; // lado de cada cuadro en la hoja, en píxeles
const SHEETS: Record<State, { img: HTMLImageElement; count: number }> = {
  chewing: { img: sheet(chewingUrl), count: 40 },
  blink: { img: sheet(blinkUrl), count: 29 },
  finish_chewing: { img: sheet(finishUrl), count: 32 },
  smile: { img: sheet(smileUrl), count: 31 },
};
/** Tras la sonrisa, cuánto se mantiene antes de avisar de que ha terminado. */
const SMILE_HOLD_MS = 450;

/** Precarga al abrir la app: las hojas ya están decodificadas cuando hacen falta. */
function sheet(url: string): HTMLImageElement {
  const img = new Image();
  img.src = url;
  void img.decode().catch(() => undefined);
  return img;
}

function reducedMotion(): boolean {
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/** Ciclos de `chewing` hasta el próximo parpadeo (varía para no ser repetitivo). */
function nextBlink(): number {
  return 2 + Math.floor(Math.random() * 3);
}

/** Dibuja el cuadro; devuelve false si la hoja aún no ha cargado (se reintenta en el siguiente). */
function paint(canvas: HTMLCanvasElement, state: State, frame: number): boolean {
  const { img } = SHEETS[state];
  const ctx = canvas.getContext("2d");
  if (!ctx || !img.complete || img.naturalWidth === 0) return false;
  // Resolución real del canvas = tamaño en pantalla × escala de Windows.
  const side = Math.max(1, Math.round(canvas.clientWidth * window.devicePixelRatio));
  if (canvas.width !== side || canvas.height !== side) {
    canvas.width = side;
    canvas.height = side;
  }
  ctx.imageSmoothingQuality = "high";
  ctx.clearRect(0, 0, side, side);
  ctx.drawImage(img, (frame % COLS) * CELL, Math.floor(frame / COLS) * CELL, CELL, CELL, 0, 0, side, side);
  canvas.dataset.frame = `${state}:${frame}`; // para depurar
  return true;
}

export function ItsukiLoader({ done, onFinished }: { done: boolean; onFinished?: () => void }) {
  const ref = useRef<HTMLCanvasElement>(null);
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
    // El reloj arranca en el primer cuadro: la marca de tiempo de requestAnimationFrame
    // puede ser anterior a performance.now() del efecto y daría el cuadro -1 (vacío).
    let start = -1;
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
      if (start < 0) start = now;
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
      const frame = Math.min(count - 1, first + Math.max(0, Math.floor((now - start) / FRAME_MS)));
      const key = `${state}:${frame}`;
      if (key !== shown && paint(el, state, frame)) shown = key;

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

  return <canvas ref={ref} className="itsuki-loader" aria-hidden="true" />;
}
