import { defineConfig } from "vite";
import { landingPage } from "./landing-plugin.mjs";

const monacoEsmRoot = decodeURIComponent(
  new URL("./node_modules/monaco-editor/esm/vs", import.meta.url).pathname,
);

export default defineConfig({
  plugins: [landingPage()],
  // The playground is served from https://inflexible.dev/playground/; the landing page owns the
  // root (see scripts/build-site.sh and docs/DEPLOY.md). Vite prefixes every asset URL with it,
  // and `npm run dev` serves http://localhost:5173/playground/.
  base: "/playground/",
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
