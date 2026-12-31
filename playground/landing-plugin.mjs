import { existsSync, readFileSync, statSync } from "node:fs";
import { extname, join, normalize } from "node:path";

const siteRoot = decodeURIComponent(new URL("../site", import.meta.url).pathname);

const contentTypes = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".txt": "text/plain; charset=utf-8",
  ".xml": "application/xml",
  ".sh": "text/plain; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
};

// Files that scripts/build-site.sh copies into the site root from elsewhere in the repository.
const copied = {
  "/favicon.svg": new URL("./public/favicon.svg", import.meta.url).pathname,
  "/apple-touch-icon.png": new URL("./public/apple-touch-icon.png", import.meta.url).pathname,
  "/social-preview.png": new URL("../docs/images/social-preview.png", import.meta.url).pathname,
};

// In development `npm run dev` also serves the landing page (site/) at `/`, as the deployed site
// does (scripts/build-site.sh), so both can be seen without building. Anything under the
// playground's base, or not a file of site/ (or one of the copied ones below), is left to Vite.
// A plain .mjs file: the project has no Node type definitions to check this against.
export function landingPage() {
  return {
    name: "inflexible-landing-page",
    configureServer(server) {
      server.middlewares.use((request, response, next) => {
        const path = (request.url ?? "/").split("?")[0];
        if (path.startsWith("/playground")) {
          next();
          return;
        }
        const source = copied[path];
        if (source !== undefined) {
          response.setHeader("Content-Type", contentTypes[extname(source)]);
          response.end(readFileSync(source));
          return;
        }
        const name = path === "/" ? "index.html" : normalize(path).replace(/^(\.\.[/\\])+/, "");
        const file = join(siteRoot, name);
        if (!file.startsWith(siteRoot) || !existsSync(file) || !statSync(file).isFile()) {
          next();
          return;
        }
        response.setHeader("Content-Type", contentTypes[extname(file)] ?? "application/octet-stream");
        response.end(readFileSync(file));
      });
    },
  };
}
