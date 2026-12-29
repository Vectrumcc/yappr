// The large dot display. Rust says how every dot looks (crates/yappr-dots, as
// WebAssembly), so it moves exactly like the one on the desktop.

import { useEffect, useRef } from "react";
import url from "./dots.wasm?url";
import { levels } from "./phone";

const SCENES = { idle: 0, voice: 1, writing: 2, failed: 3, link: 4 };
export type Scene = keyof typeof SCENES;

const WIDTH = 57;
const HEIGHT = 13;
const CURSOR = 35;
const FPS = 16;
const BLEND = 220;

interface Exports {
  memory: WebAssembly.Memory;
  input(): number;
  large(scene: number, frame: number, part: number, levels: number): number;
}

const loaded = fetch(url)
  .then((r) => r.arrayBuffer())
  .then((bytes) => WebAssembly.instantiate(bytes))
  .then((w) => w.instance.exports as unknown as Exports);

const colours = () =>
  getComputedStyle(document.documentElement)
    .getPropertyValue("--dots")
    .trim()
    .split(/\s+/)
    .map(Number);

export const Dots = ({ scene, height }: { scene: Scene; height: number }) => {
  const canvas = useRef<HTMLCanvasElement>(null);
  const wanted = useRef(scene);
  wanted.current = scene;

  useEffect(() => {
    let stopped = false;
    let heard: number[] = [];
    let count = -1;
    let since = 0;
    let asking = false;
    const still = matchMedia("(prefers-reduced-motion: reduce)");
    const light = matchMedia("(prefers-color-scheme: light)");
    let inks = colours();
    const repaint = () => (inks = colours());
    light.addEventListener("change", repaint);

    let shown: Float32Array | null = null;
    let before: Float32Array | null = null;
    let current = wanted.current;
    let started = performance.now();
    let changed = -BLEND;

    const listenAlong = () => {
      if (asking) return;
      asking = true;
      void levels()
        .then((now) => {
          if (now.count !== count) {
            count = now.count;
            heard = now.levels.slice(0, 64);
            since = performance.now();
          }
        })
        .finally(() => (asking = false));
    };

    void loaded.then((dots) => {
      const draw = (now: number) => {
        if (stopped) return;
        requestAnimationFrame(draw);
        const c = canvas.current;
        const pen = c?.getContext("2d");
        if (!c || !pen || c.clientWidth === 0) return;
        if (wanted.current !== current) {
          before = shown;
          current = wanted.current;
          started = changed = now;
        }
        if (current === "voice") listenAlong();

        const loop = current === "link" ? 96 : 64;
        const rest = current === "link" ? 16 : 5;
        const frame = still.matches
          ? rest
          : (((now - started) / 1000) * FPS) % loop;
        const part = Math.min(((now - since) / 1000) * FPS, 1);
        const input = new Float32Array(dots.memory.buffer, dots.input(), 79);
        input.set(inks.slice(0, 15));
        input.set(heard, 15);
        const at = dots.large(SCENES[current], frame, part, heard.length);
        // Copied: the memory may move with the next call.
        const grid = new Float32Array(
          dots.memory.buffer,
          at,
          WIDTH * HEIGHT * 5,
        ).slice();
        const blend = (now - changed) / BLEND;
        if (before && blend < 1) {
          for (let i = 0; i < grid.length; i++)
            grid[i] = before[i] + (grid[i] - before[i]) * blend;
        }
        shown = grid;

        const scale = devicePixelRatio;
        const [w, h] = [c.clientWidth * scale, c.clientHeight * scale];
        if (c.width !== Math.round(w) || c.height !== Math.round(h)) {
          c.width = Math.round(w);
          c.height = Math.round(h);
        }
        pen.clearRect(0, 0, c.width, c.height);
        // As many columns as fit, around the cursor.
        const pitch = h / HEIGHT;
        const columns = Math.min(WIDTH, Math.floor(w / pitch));
        const first =
          current === "link"
            ? Math.floor((WIDTH - columns) / 2)
            : Math.max(
                0,
                Math.min(
                  WIDTH - columns,
                  Math.floor(CURSOR + 1 - columns * 0.62),
                ),
              );
        const left = (w - columns * pitch) / 2;
        for (let y = 0; y < HEIGHT; y++) {
          for (let x = 0; x < columns; x++) {
            const i = (y * WIDTH + first + x) * 5;
            const edge = Math.min(x, columns - 1 - x);
            pen.globalAlpha = grid[i + 1] * Math.min(1, (edge + 1) / 4);
            pen.fillStyle = `rgb(${grid[i + 2] * 255} ${grid[i + 3] * 255} ${grid[i + 4] * 255})`;
            pen.beginPath();
            pen.arc(
              left + (x + 0.5) * pitch,
              (y + 0.5) * pitch,
              grid[i] * pitch,
              0,
              Math.PI * 2,
            );
            pen.fill();
          }
        }
      };
      requestAnimationFrame(draw);
    });
    return () => {
      stopped = true;
      light.removeEventListener("change", repaint);
    };
  }, []);

  return (
    <canvas ref={canvas} className="dots" style={{ height }} aria-hidden />
  );
};
