// La première fois (D-117) : un ordinateur neuf, le serveur installé, personne encore. L'école se
// crée depuis l'application, sans commande ni clé à recopier ; puis chaque écran du menu s'ouvre.
// Le même parcours sert dans un navigateur (scripts/essai-premiere.sh) et dans la vraie
// application sous Windows (.github/workflows/installation.yml).
//
//   PIGMENT_URL       l'interface (vite preview), ou bien
//   PIGMENT_CDP       la vraie application : l'adresse d'inspection de sa fenêtre (WebView2)
//   PIGMENT_CAPTURES  dossier des captures (facultatif)
//   PIGMENT_SCENARIO  « directeur » (il est là, il choisit son mot de passe), « code » (un
//                     technicien installe) ou « retour » (l'application réinstallée sur le serveur)

import { createRequire } from "node:module";
import { mkdirSync } from "node:fs";
import assert from "node:assert/strict";
import { boitesTropPleines, textesIllisibles } from "./lisible.mjs";

const { chromium } = createRequire(import.meta.url)("playwright");
const { PIGMENT_URL: url, PIGMENT_CDP: cdp, PIGMENT_CAPTURES: captures } = process.env;
const scenario = process.env.PIGMENT_SCENARIO ?? "directeur";
assert.ok(url || cdp, "PIGMENT_URL ou PIGMENT_CDP");
if (captures) mkdirSync(captures, { recursive: true });

const navigateur = cdp ? await chromium.connectOverCDP(cdp) : await chromium.launch({ args: ["--lang=fr-FR"] });
const page = cdp
  ? (navigateur.contexts()[0].pages()[0] ?? (await navigateur.contexts()[0].waitForEvent("page")))
  : await navigateur.newPage({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: captures ? 2 : 1, locale: "fr-FR" });
// Sans animation : un bouton qui s'allume se mesurerait à moitié éteint. Ici, pour que la vraie
// application le reçoive aussi (E-277).
await page.emulateMedia({ colorScheme: "light", reducedMotion: "reduce" });
page.setDefaultTimeout(20_000);
const erreurs = [];
page.on("pageerror", (e) => erreurs.push(e.message));
const etape = (texte) => console.log(`- ${texte}`);
const defauts = [];
let numero = 0;
const capture = async (nom) => {
  const trop = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  if (trop > 0) defauts.push(`${nom} : la page dépasse de ${trop} px`);
  for (const t of await page.evaluate(boitesTropPleines)) defauts.push(`${nom} : ${t}`);
  for (const t of await page.evaluate(textesIllisibles)) defauts.push(`${nom} : ${t}`);
  if (captures) await page.screenshot({ path: `${captures}/${scenario}-${String(++numero).padStart(2, "0")}-${nom}.png` });
};
const bouton = (nom) => page.getByRole("button", { name: nom, exact: true });
const titre = (nom) => page.getByRole("heading", { name: nom });
const MOT_DE_PASSE = "rentree2026";

async function l_ecole() {
  await titre("Créer votre école").waitFor({ timeout: 60_000 });
  assert.ok(await bouton("Continuer").isDisabled(), "rien n'est encore rempli");
  await capture("ecole-vide");
  await page.getByLabel("Nom de l'école").fill("Groupe scolaire Kaloum");
  await bouton("Privée").click();
  await page.getByRole("checkbox", { name: /Primaire/ }).check();
  await page.getByRole("checkbox", { name: /Collège/ }).check();
  await capture("ecole");
  await bouton("Continuer").click();
  await titre("Qui dirige l'école").waitFor();
  await page.getByLabel("Prénom").fill("Mamadou");
  await page.getByLabel("Nom", { exact: true }).fill("Bah");
}

async function le_directeur() {
  await l_ecole();
  await page.getByLabel("Téléphone").fill("622 00 01 1");
  await page.getByLabel("Mot de passe", { exact: true }).fill(MOT_DE_PASSE);
  await page.getByLabel("Le même, encore une fois").fill("rentree");
  assert.ok(await bouton("Créer l'école").isDisabled(), "deux mots de passe différents");
  await page.getByLabel("Le même, encore une fois").fill(MOT_DE_PASSE);
  await bouton("Créer l'école").click();
  await page.getByRole("alert").filter({ hasText: /téléphone/i }).waitFor();
  await capture("directeur-refus");
  // Revenir ne perd rien.
  await bouton("Revenir à l'école").click();
  assert.equal(await page.getByLabel("Nom de l'école").inputValue(), "Groupe scolaire Kaloum");
  await bouton("Continuer").click();
  await page.getByLabel("Téléphone").fill("622 00 01 11");
  await bouton("Créer l'école").click();
  await page.getByRole("button", { name: "Mon profil" }).waitFor();
  etape("école créée, poste relié et directeur connecté, d'un seul geste");
}

async function menu() {
  await page.getByText("Groupe scolaire Kaloum").first().waitFor();
  await page.waitForLoadState("networkidle").catch(() => undefined);
  await capture("aujourdhui");
}

async function deconnecter() {
  await page.getByRole("button", { name: "Mon profil" }).click();
  await page.getByRole("button", { name: "Se déconnecter" }).click();
  await titre("Connexion").waitFor();
}

async function entrer() {
  await page.getByLabel("Identifiant").fill("622000111");
  await page.getByLabel("Mot de passe").fill(MOT_DE_PASSE);
  await bouton("Entrer").click();
  await page.getByRole("button", { name: "Mon profil" }).waitFor();
}

try {
  if (url) await page.goto(url);

  if (scenario === "directeur") {
    await le_directeur();
    await menu();
    await deconnecter();
    assert.equal(await page.getByText("Première fois sur cet ordinateur").count(), 0, "le poste est relié");
    await entrer();
    etape("déconnexion, puis connexion ordinaire");
  } else if (scenario === "code") {
    // Une autre fenêtre, ouverte au même moment : elle arrivera trop tard.
    const autre = url && (await (await navigateur.newContext({ locale: "fr-FR" })).newPage());
    if (autre) {
      await autre.goto(url);
      await autre.getByLabel("Nom de l'école").fill("Une autre école");
      await autre.getByRole("button", { name: "Publique" }).click();
      await autre.getByRole("checkbox", { name: /Lycée/ }).check();
      await autre.getByRole("button", { name: "Continuer" }).click();
      await autre.getByLabel("Prénom").fill("Aïssata");
      await autre.getByLabel("Nom", { exact: true }).fill("Diallo");
      await autre.getByLabel("Téléphone").fill("622 00 02 22");
      await autre.getByRole("checkbox", { name: /n'est pas là/ }).check();
    }
    await l_ecole();
    await page.getByLabel("Téléphone").fill("622 00 01 11");
    await page.getByRole("checkbox", { name: /n'est pas là/ }).check();
    assert.equal(await page.getByLabel("Mot de passe", { exact: true }).count(), 0, "plus de mot de passe à choisir");
    await capture("directeur-absent");
    await bouton("Créer l'école").click();
    await page.getByText("À noter et à remettre en main propre").waitFor();
    const premier = (await page.locator(".personnel-code").innerText()).trim();
    assert.match(premier, /^[A-Z0-9]{4} [A-Z0-9]{4}$/);
    await capture("code");
    if (autre) {
      await autre.getByRole("button", { name: "Créer l'école" }).click();
      await autre.getByRole("heading", { name: "Première connexion" }).waitFor();
      await autre.getByText("Ce serveur est déjà installé").waitFor();
      await autre.close();
      etape("l'école créée entre-temps par une autre fenêtre : il reste à se connecter");
    }
    await bouton("C'est noté").click();
    await titre("Première connexion").waitFor();
    assert.equal(await page.getByLabel("Identifiant").inputValue(), "622 00 01 11", "le numéro est déjà là");
    await capture("premiere-connexion");
    // Le papier est perdu : un autre code, et l'ancien ne vaut plus.
    await bouton("Le code est perdu : en faire un autre").click();
    await titre("Un autre code").waitFor();
    const second = (await page.locator(".personnel-code").innerText()).trim();
    assert.notEqual(premier, second);
    await bouton("C'est noté").click();
    await page.getByLabel("Code remis par l'école").fill(premier);
    await page.getByLabel("Nouveau mot de passe").fill(MOT_DE_PASSE);
    await page.getByLabel("Le même, encore une fois").fill(MOT_DE_PASSE);
    await bouton("Entrer").click();
    await page.getByRole("alert").filter({ hasText: "Code d'activation incorrect" }).waitFor();
    await page.getByLabel("Code remis par l'école").fill(second);
    await bouton("Entrer").click();
    await page.getByRole("button", { name: "Mon profil" }).waitFor();
    etape("un technicien installe ; le code perdu se refait ; le directeur choisit son mot de passe");
    await deconnecter();
    assert.equal(await bouton("Le code est perdu : en faire un autre").count(), 0, "il est entré : plus de code à refaire");
  } else {
    // L'école est là, mais ce poste a perdu sa clé (application réinstallée).
    if (url) {
      await page.evaluate(() => localStorage.clear());
      await page.reload();
    }
    await titre("Connexion").waitFor({ timeout: 60_000 });
    await page.getByText("Première fois sur cet ordinateur").waitFor();
    await capture("poste-a-relier");
    await bouton("Relier ce poste avec un code").click();
    await titre("Relier ce poste à l'école").waitFor();
    await bouton("Revenir").click();
    await entrer();
    etape("le poste du serveur se relie avec la première connexion");
    await deconnecter();
    assert.equal(await page.getByText("Première fois sur cet ordinateur").count(), 0, "relié une fois pour toutes");
    await entrer();
    // Chaque écran du menu s'ouvre dans une école vide : une phrase, jamais une panne.
    const noms = [];
    const ouvrir = async (lien) => {
      const nom = (await lien.innerText()).trim();
      await lien.click();
      await page.waitForLoadState("networkidle").catch(() => undefined);
      await page.waitForTimeout(250);
      assert.ok(await page.getByRole("button", { name: "Mon profil" }).isVisible(), `${nom} : toujours connecté`);
      assert.equal(await page.getByText("Une erreur inattendue").count(), 0, nom);
      await capture(nom.normalize("NFD").replace(/\p{M}/gu, "").replace(/[^A-Za-z]+/g, "-").toLowerCase());
      noms.push(nom);
    };
    const espaces = page.locator("nav.menu button.espace");
    await espaces.first().waitFor(); // compter n'attend pas que le menu soit là
    const combien = await espaces.count();
    for (let i = 0; i < combien; i++) {
      await ouvrir(espaces.nth(i));
      const sous = page.locator("nav.menu .ecrans button");
      const n = await sous.count();
      for (let j = 0; j < n; j++) await ouvrir(sous.nth(j));
    }
    assert.ok(combien >= 8 && noms.length >= 45, `${combien} espaces, ${noms.length} écrans : ${noms.join(", ")}`);
    etape(`${combien} espaces, ${noms.length} écrans ouverts dans une école vide`);
  }
  assert.deepEqual(erreurs, [], "aucune erreur dans la page");
  assert.deepEqual(defauts, [], "tout se lit et rien ne dépasse");
  console.log(`PREMIÈRE INSTALLATION RÉUSSIE (${scenario})`);
} catch (e) {
  if (captures) await page.screenshot({ path: `${captures}/echec.png` }).catch(() => undefined);
  console.log((await page.locator("body").innerText().catch(() => "")).slice(0, 1500));
  throw e;
} finally {
  if (!cdp) await navigateur.close();
}
process.exit(0);
