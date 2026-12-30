import { defineConfig } from "vite";

const monacoEsmRoot = decodeURIComponent(
  new URL("./node_modules/monaco-editor/esm/vs", import.meta.url).pathname,
);

export default defineConfig({
  resolve: {
    alias: {
      // Deep imports into Monaco's ESM tree, used by src/monaco.ts to load only editor features.
      "monaco-esm": monacoEsmRoot,
    },
  },
  worker: {
    // The run worker (src/runWorker.ts) loads the WebAssembly module with `import.meta.url`,
    // which needs a module worker.
    format: "es",
  },
  build: {
    // Monaco's editor core is a single ~4 MB chunk (~1 MB gzip); expected for this app.
    chunkSizeWarningLimit: 4500,
  },
  server: {
    // The examples are imported from ../examples, outside the playground folder.
    fs: { allow: [".."] },
  },
});
