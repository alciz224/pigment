import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { gzipSync } from "node:zlib";
import { defineConfig, type Plugin } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// Pour écrire un écran : `npm run dev`, relié à un vrai serveur cloud (PIGMENT_CLOUD). En
// service, c'est le cloud lui-même qui donne ces pages (D-114) : une seule adresse.
const cloud = process.env.PIGMENT_CLOUD ?? "http://127.0.0.1:8090";

/** Chaque fichier de texte est aussi écrit serré (.gz) : le cloud le donne tel quel. */
function serrer(): Plugin {
  return {
    name: "serrer",
    apply: "build",
    closeBundle() {
      const dossier = join(import.meta.dirname, "dist");
      for (const e of readdirSync(dossier, { recursive: true, withFileTypes: true })) {
        if (!e.isFile() || !/\.(js|css|html|svg|webmanifest)$/.test(e.name)) continue;
        const chemin = join(e.parentPath, e.name);
        writeFileSync(`${chemin}.gz`, gzipSync(readFileSync(chemin), { level: 9 }));
      }
    },
  };
}

export default defineConfig({
  plugins: [svelte(), serrer()],
  clearScreen: false,
  server: {
    port: 5174,
    strictPort: true,
    proxy: { "/portail": { target: cloud, changeOrigin: true } },
    // Les couleurs viennent du bureau (theme.css).
    fs: { allow: [".."] },
  },
  // Des téléphones qui ont quelques années.
  build: { target: ["es2020", "chrome87", "safari14", "firefox78"], assetsInlineLimit: 0 },
});
