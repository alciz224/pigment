// Essai de bout en bout de l'application du bureau (D-059), dans un vrai navigateur, contre un
// vrai serveur d'école : relier le poste, refus en français, connexion, « Aujourd'hui », menu.
// Il prend aussi les captures (PIGMENT_CAPTURES). Lancé par scripts/essai-bureau.sh.
//
//   PIGMENT_URL      adresse de l'interface (vite preview)       http://127.0.0.1:4173
//   PIGMENT_CLE      clé du poste (serveur-ecole inscrire-poste)
//   PIGMENT_IDENTIFIANT, PIGMENT_MOT_DE_PASSE
//   PIGMENT_CAPTURES dossier des captures (facultatif)
//   PIGMENT_CARTE    une carte attendue sur « Aujourd'hui » (facultatif)

import { createRequire } from "node:module";
import { mkdirSync } from "node:fs";
import assert from "node:assert/strict";

// Playwright est celui de la machine (installé globalement), pas une dépendance du projet.
const { chromium } = createRequire(import.meta.url)("playwright");

const url = process.env.PIGMENT_URL ?? "http://127.0.0.1:4173";
const cle = process.env.PIGMENT_CLE;
const identifiant = process.env.PIGMENT_IDENTIFIANT;
const motDePasse = process.env.PIGMENT_MOT_DE_PASSE;
const captures = process.env.PIGMENT_CAPTURES;
assert.ok(cle && identifiant && motDePasse, "PIGMENT_CLE, PIGMENT_IDENTIFIANT, PIGMENT_MOT_DE_PASSE");
if (captures) mkdirSync(captures, { recursive: true });

const navigateur = await chromium.launch();
const page = await navigateur.newPage({
  viewport: { width: 1280, height: 800 },
  deviceScaleFactor: captures ? 2 : 1,
  locale: "fr-FR",
});
const erreurs = [];
page.on("pageerror", (e) => erreurs.push(e.message));
const capture = async (nom) => {
  if (captures) await page.screenshot({ path: `${captures}/${nom}.png` });
};
const etape = (texte) => console.log(`- ${texte}`);

try {
  await page.goto(url);

  // 1. Relier le poste : sans clé, une phrase ; puis la vraie clé.
  await page.getByRole("heading", { name: "Relier ce poste à l'école" }).waitFor();
  await page.getByLabel("Adresse du serveur de l'école").fill("192.168.1.10:8080");
  await capture("1-relier-le-poste");
  await page.getByRole("button", { name: "Relier le poste" }).click();
  await page.getByRole("alert").filter({ hasText: "Donner la clé du poste" }).waitFor();
  etape("poste sans clé : refus en français");
  await page.getByLabel("Clé du poste").fill(cle);
  await page.getByRole("button", { name: "Relier le poste" }).click();

  // 2. Connexion : un mauvais mot de passe est refusé par le moteur, en français.
  await page.getByRole("heading", { name: "Connexion" }).waitFor();
  await page.getByLabel("Identifiant").fill(identifiant);
  await page.getByLabel("Mot de passe").fill("pas-le-bon");
  await page.getByRole("button", { name: "Entrer" }).click();
  const refus = page.getByRole("alert");
  await refus.waitFor();
  const texteRefus = await refus.innerText();
  assert.match(texteRefus, /[a-zéèà]/, "le refus est une phrase");
  assert.doesNotMatch(texteRefus, /[A-Z_]{6,}/, "pas de code technique à l'écran");
  etape(`mauvais mot de passe : « ${texteRefus} »`);
  await capture("2-connexion-refusee");
  await page.getByLabel("Mot de passe").fill(motDePasse);
  await page.getByRole("button", { name: "Entrer" }).click();

  // 3. « Aujourd'hui » : la salutation, la date, des cartes données par le moteur.
  await page.getByRole("heading", { name: /^Bonjour / }).waitFor();
  await page.locator(".carte").first().waitFor();
  const cartes = await page.locator(".carte").evaluateAll((l) => l.map((c) => c.dataset.carte));
  assert.ok(cartes.length > 0, "au moins une carte");
  if (process.env.PIGMENT_CARTE) {
    assert.ok(cartes.includes(process.env.PIGMENT_CARTE), `carte ${process.env.PIGMENT_CARTE} : ${cartes}`);
  }
  const page_texte = await page.locator("body").innerText();
  assert.doesNotMatch(page_texte, /ecole_id|\/bureau\/|[0-9a-f]{8}-[0-9a-f]{4}-/, "rien de technique visible");
  etape(`Aujourd'hui : ${cartes.length} carte${cartes.length > 1 ? "s" : ""} (${cartes.join(", ")})`);
  await capture("3-aujourdhui");

  // 4. Le menu vient du moteur ; une carte ouvre son écran.
  await page.getByRole("navigation", { name: "Menu" }).getByRole("button", { name: "Élèves" }).waitFor();
  await page.locator(".carte").first().click();
  await page.getByText("Cet écran arrive bientôt").waitFor();
  etape("une carte ouvre son écran");
  await capture("4-ecran-a-venir");

  // 5. Se déconnecter ramène à la connexion.
  await page.getByRole("button", { name: "Se déconnecter" }).click();
  await page.getByRole("heading", { name: "Connexion" }).waitFor();
  etape("déconnexion");

  assert.deepEqual(erreurs, [], "aucune erreur dans la page");
  console.log("PARCOURS DU BUREAU RÉUSSI");
} catch (e) {
  await capture("echec").catch(() => undefined);
  console.error(e);
  process.exitCode = 1;
} finally {
  await navigateur.close();
}
