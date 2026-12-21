import { defineConfig } from "vite";
import tailwindcss from "@tailwindcss/vite";

// Cross-origin isolation lets WebAssembly threads (SharedArrayBuffer) work: without these
// headers the simulation worker falls back to the single-threaded build.
const isolation = {
  "Cross-Origin-Opener-Policy": "same-origin",
  "Cross-Origin-Embedder-Policy": "require-corp",
};

export default defineConfig({
  plugins: [tailwindcss()],
  server: { headers: isolation, fs: { allow: [".."] } },
  preview: { headers: isolation },
  build: {
    target: "es2022",
    // Two pages: the operator answer (index.html) and the research view.
    rollupOptions: { input: { main: "index.html", research: "research.html" } },
  },
  // Module workers: the simulation worker, and the thread pool's nested workers.
  worker: { format: "es" },
});
