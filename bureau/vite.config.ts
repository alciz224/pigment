import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// Hors de Tauri (essais, captures), le navigateur passe par ce relais vers un vrai serveur
// d'école : PIGMENT_SERVEUR, par défaut http://127.0.0.1:8080.
const serveur = process.env.PIGMENT_SERVEUR ?? "http://127.0.0.1:8080";
const relais = {
  "/bureau": { target: serveur, changeOrigin: true },
  "/appareil": { target: serveur, changeOrigin: true },
};

export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  server: { port: 5173, strictPort: true, proxy: relais },
  preview: { port: 4173, strictPort: true, proxy: relais },
  build: { target: "es2022" },
});
