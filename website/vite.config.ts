import { defineConfig, loadEnv } from "vite";
import { fileURLToPath } from "node:url";
import react from "@vitejs/plugin-react";
import tailwind from "@tailwindcss/vite";

export default defineConfig(({ mode }) => {
  const url = loadEnv(mode, process.cwd()).VITE_SITE_URL;
  const base = url ? new URL(url).href.replace(/\/$/, "") : "";
  return {
    build: {
      rolldownOptions: {
        output: {
          codeSplitting: {
            groups: [
              {
                name: "react-runtime",
                test: /node_modules[\\/](react|react-dom|scheduler)[\\/]/,
              },
              { name: "timelines", test: /node_modules[\\/]gsap[\\/]/ },
            ],
          },
        },
      },
    },
    resolve: {
      alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) },
    },
    plugins: [
      react(),
      tailwind(),
      {
        name: "site-metadata",
        transformIndexHtml: (html) => html.replaceAll("__SITE__", base),
        generateBundle() {
          if (base)
            this.emitFile({
              type: "asset",
              fileName: "sitemap.xml",
              source:
                '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"><url><loc>' +
                base +
                "/</loc></url></urlset>",
            });
          this.emitFile({
            type: "asset",
            fileName: "robots.txt",
            source:
              "User-agent: *\nAllow: /\n" +
              (base ? "Sitemap: " + base + "/sitemap.xml\n" : ""),
          });
        },
      },
    ],
  };
});
