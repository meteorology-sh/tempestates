import { defineConfig } from "vite";

// Cross-origin isolation is what lets WebAssembly threads (SharedArrayBuffer) work later.
// The skeleton is single-threaded and does not need it, but the dev server and preview
// send the headers so the constraint is exercised from the start.
const isolation = {
  "Cross-Origin-Opener-Policy": "same-origin",
  "Cross-Origin-Embedder-Policy": "require-corp",
};

export default defineConfig({
  server: { headers: isolation, fs: { allow: [".."] } },
  preview: { headers: isolation },
  build: { target: "es2022" },
});
