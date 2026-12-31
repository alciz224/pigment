// Met des images côte à côte, chacune sous son nom, pour comparer un écran à son modèle.
//   node cote-a-cote.mjs sortie.png "Modèle=a.png" "Chez nous=b.png" [...]
// Playwright est celui de la machine, comme pour bureau/essais/parcours.mjs.
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";

const [sortie, ...paires] = process.argv.slice(2);
if (!sortie || !paires.length || paires.some((p) => !p.includes("="))) {
  console.error('usage : cote-a-cote.mjs sortie.png "Nom=image.png" "Nom=image.png"');
  process.exit(2);
}
const propre = (t) => t.replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);
const figures = paires.map((p) => {
  const [nom, chemin] = [p.slice(0, p.indexOf("=")), p.slice(p.indexOf("=") + 1)];
  const type = /\.jpe?g$/i.test(chemin) ? "jpeg" : "png";
  return `<figure><figcaption>${propre(nom)}</figcaption><img src="data:image/${type};base64,${readFileSync(chemin).toString("base64")}"></figure>`;
});

const { chromium } = createRequire(import.meta.url)("playwright");
const navigateur = await chromium.launch();
try {
  const page = await navigateur.newPage({ viewport: { width: 760 * paires.length, height: 400 }, deviceScaleFactor: 2 });
  await page.setContent(`<style>
    body { margin: 0; padding: 16px; display: flex; gap: 16px; align-items: flex-start; background: #64748b; font: 600 18px sans-serif; color: #fff; }
    figure { margin: 0; flex: 1; min-width: 0; } figcaption { padding: 0 0 8px; } img { width: 100%; display: block; }
  </style>${figures.join("")}`);
  await page.evaluate(() => Promise.all([...document.images].map((i) => i.decode())));
  await page.screenshot({ path: sortie, fullPage: true });
  console.log(sortie);
} finally {
  await navigateur.close();
}
