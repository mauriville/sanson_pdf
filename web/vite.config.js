import { writeFileSync } from "node:fs";
import { defineConfig } from "vite";

export default defineConfig({
  base: "/sanson_pdf/",
  build: {
    outDir: "../docs",
    emptyOutDir: true,
  },
  plugins: [{
    name: "github-pages",
    closeBundle() {
      const docs = new URL("../docs/", import.meta.url);
      writeFileSync(new URL(".nojekyll", docs), "");
    },
  }],
});
