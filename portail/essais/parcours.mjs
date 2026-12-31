// Essai de bout en bout du portail web (D-114), dans un vrai navigateur à la taille d'un
// téléphone, contre un vrai cloud relié à une petite école. Lancé par scripts/essai-portail.sh.
//
//   PIGMENT_URL        adresse du cloud, qui sert aussi le portail
//   PIGMENT_PAPIER     « nom de connexion » et « code » remis par l'école
//   PIGMENT_JOURNAL    journal du cloud : les codes des SMS simulés s'y lisent
//   PIGMENT_BASE_CLOUD base du cloud, pour avancer l'heure d'une session
//   PIGMENT_CLOUD_PID  le cloud, pour le mettre en pause (réseau coupé)
//   PIGMENT_CAPTURES   dossier des captures (facultatif)

import { createRequire } from "node:module";
import { mkdirSync, readFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import assert from "node:assert/strict";
import { boitesTropPleines, textesIllisibles } from "../../bureau/essais/lisible.mjs";

const { chromium } = createRequire(import.meta.url)("playwright");
const url = process.env.PIGMENT_URL;
const [nomPapier, codePapier] = process.env.PIGMENT_PAPIER.split(" ");
const captures = process.env.PIGMENT_CAPTURES;
if (captures) for (const d of ["", "/sombre", "/large"]) mkdirSync(captures + d, { recursive: true });

const navigateur = await chromium.launch({ args: ["--lang=fr-FR"], env: { ...process.env, LC_ALL: "C.UTF-8", LANGUAGE: "fr" } });
// Un petit téléphone Android : 360 pixels de large, le doigt.
const TELEPHONE = { viewport: { width: 360, height: 740 }, isMobile: true, hasTouch: true };
const contexte = (plus = {}) =>
  navigateur.newContext({ ...TELEPHONE, deviceScaleFactor: captures ? 2 : 1, locale: "fr-FR", colorScheme: "light", reducedMotion: "reduce", ...plus });
const problemes = [];
const ouvrirPage = async (c) => {
  const p = await c.newPage();
  p.on("pageerror", (e) => problemes.push(`erreur : ${e.message}`));
  // Un refus de la politique de sécurité se lit dans la console.
  p.on("console", (m) => /Content.Security|Refused/i.test(m.text()) && problemes.push(`console : ${m.text()}`));
  // Rien ne vient d'ailleurs, et rien ne part ailleurs.
  p.on("request", (r) => r.url().startsWith(url) || r.url().startsWith("data:") || problemes.push(`demande au dehors : ${r.url()}`));
  return p;
};
const sql = (texte) => execFileSync("psql", [process.env.PIGMENT_BASE_CLOUD, "-qtAX", "-v", "ON_ERROR_STOP=1", "-c", texte], { encoding: "utf8" }).trim();
const etape = (texte) => console.log(`- ${texte}`);
const attendre = async (vrai, quoi) => {
  for (let i = 0; i < 50; i++) {
    if (await vrai()) return;
    await new Promise((r) => setTimeout(r, 100));
  }
  assert.fail(quoi);
};

/** Mesure l'écran en clair et en sombre, et le photographie (téléphone, puis ordinateur). */
const capture = async (page, nom) => {
  for (const [largeur, dossier] of [[320, null], [1280, "/large"], [360, ""]]) {
    await page.setViewportSize({ width: largeur, height: largeur > 700 ? 800 : 740 });
    const trop = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
    if (trop > 0) problemes.push(`${nom} à ${largeur} px déborde de ${trop} px`);
    for (const t of await page.evaluate(boitesTropPleines)) problemes.push(`${nom} à ${largeur} px : ${t}`);
    if (dossier !== null && captures) await page.screenshot({ path: `${captures}${dossier}/${nom}.png`, fullPage: true });
  }
  // Une cible se touche du doigt : 44 pixels de haut au moins.
  const petites = await page.evaluate(() =>
    [...document.querySelectorAll("button, a, label.case")].filter((e) => e.getBoundingClientRect().height < 44).map((e) => e.innerText || e.getAttribute("aria-label")),
  );
  for (const p of petites) problemes.push(`${nom} : « ${p} » est trop petit pour un doigt`);
  for (const sombre of [true, false]) {
    await page.emulateMedia({ colorScheme: sombre ? "dark" : "light" });
    await page.waitForFunction((s) => document.documentElement.classList.contains("sombre") === s, sombre);
    await page.evaluate(() => new Promise((fini) => requestAnimationFrame(() => requestAnimationFrame(fini))));
    for (const t of await page.evaluate(textesIllisibles)) problemes.push(`${nom} (${sombre ? "sombre" : "clair"}) : ${t}`);
    if (sombre && captures) await page.screenshot({ path: `${captures}/sombre/${nom}.png`, fullPage: true });
  }
  const texte = await page.locator("body").innerText();
  assert.doesNotMatch(texte, /[0-9a-f]{8}-[0-9a-f]{4}-|\/portail\/|undefined|null|NaN/, `${nom} : rien de technique`);
  // L'adresse ne dit rien de la famille.
  assert.equal(new URL(page.url()).pathname + new URL(page.url()).hash, "/", nom);
};
const titre = (page, texte) => page.getByRole("heading", { level: 1, name: texte }).waitFor();
const CONNEXION = "Suivre la scolarité";
const garde = (page) => page.evaluate(() => JSON.stringify([Object.keys(localStorage), Object.keys(sessionStorage), document.cookie]));
let page;

try {
  // 1. La porte : un mauvais mot de passe, dit en français ; les champs vides n'envoient rien.
  let c = await contexte();
  page = await ouvrirPage(c);
  await page.goto(url);
  await titre(page, CONNEXION);
  assert.equal(await page.title(), "Portail des familles");
  await page.getByRole("button", { name: /Créer mon compte/ }).waitFor();
  await capture(page, "1-connexion");
  const entrer = page.getByRole("button", { name: "Entrer" });
  assert.ok(await entrer.isDisabled());
  assert.equal(await page.getByLabel("Rester connecté").isChecked(), false, "rien n'est gardé sans le demander");
  await page.getByLabel("Téléphone, e-mail ou nom de connexion").fill("622 99 99 99");
  await page.getByLabel("Mot de passe", { exact: true }).fill("pas-le-bon");
  await entrer.click();
  const refus = await page.getByRole("alert").innerText();
  assert.match(refus, /[a-zéèà]/);
  assert.doesNotMatch(refus, /[A-Z_]{6,}/);
  await capture(page, "2-refus");
  etape(`mauvais mot de passe : « ${refus} »`);

  //    Sans fournisseur de SMS, aucun code ne partirait : le portail ne le promet pas (simulé ici ;
  //    le refus du cloud lui-même s'essaie dans portail_http.rs).
  await page.route("**/portail/ouverture", (r) => r.fulfill({ json: { codes: false } }));
  await page.reload();
  await page.getByText("Pas encore de code ?").waitFor();
  assert.equal(await page.getByRole("button", { name: /Créer mon compte/ }).count(), 0);
  await capture(page, "13-sans-sms");
  await page.getByRole("button", { name: "Mot de passe oublié" }).click();
  await page.getByText("Passer au secrétariat de l'école").waitFor();
  await capture(page, "14-oublie-sans-sms");
  await page.getByRole("button", { name: "J'ai un code" }).click();
  await titre(page, "J'ai un code");
  await page.unroute("**/portail/ouverture");
  etape("sans SMS : le portail envoie vers le secrétariat");

  // 2. « J'ai un code » : le papier de l'école, par le dessin (nom de connexion déjà écrit).
  await page.goto(`${url}/#nom=${nomPapier}`);
  await page.reload();
  await titre(page, "J'ai un code");
  assert.equal(await page.getByLabel("Nom de connexion").inputValue(), nomPapier);
  await page.getByLabel("Code", { exact: true }).fill("AAAA-AAAA");
  await page.getByLabel("Choisir un mot de passe").fill("court");
  await entrer.click();
  await page.getByRole("alert").waitFor();
  await page.getByLabel("Code", { exact: true }).fill(codePapier);
  // Un mot de passe se relit d'un geste.
  await page.getByRole("button", { name: "Voir ce qui est écrit" }).click();
  await page.getByLabel("Choisir un mot de passe").fill("mangue-verte");
  assert.equal(await page.getByLabel("Choisir un mot de passe").getAttribute("type"), "text");
  assert.equal(await page.getByRole("alert").count(), 0, "le refus s'efface quand on corrige");
  await capture(page, "3-j-ai-un-code");
  await entrer.click();
  await titre(page, "Bonjour Mariama");
  etape("le papier de l'école ouvre le portail");

  // 3. L'accueil : deux enfants, leurs faits, et rien de gardé dans le navigateur.
  const carte = (nom) => page.getByRole("region", { name: nom });
  await carte("Aïssatou BAH").waitFor();
  const elle = (await carte("Aïssatou BAH").innerText()).replaceAll("\u00a0", " ").replaceAll("\u202f", " ");
  for (const t of ["CM2 A", "Mathématiques : 14,5 sur 20", "1 absence à expliquer", "en retard"]) assert.ok(elle.includes(t), `${t} : ${elle}`);
  const lui = await carte("Ibrahima BAH").innerText();
  for (const t of ["CM2 B", "Aucune absence", "Tout est réglé"]) assert.ok(lui.includes(t), `${t} : ${lui}`);
  assert.equal(await garde(page), '[[],[],""]', "rien n'est gardé sur l'appareil");
  await capture(page, "4-accueil");
  etape("l'accueil : deux enfants et leurs faits");

  // 4. Le bouton retour du téléphone : de « Mon code » à l'accueil, sans sortir du portail.
  await page.getByRole("button", { name: /Relier un autre enfant/ }).click();
  await titre(page, "Mon code pour l'école");
  await page.goBack();
  await titre(page, "Bonjour Mariama");
  // Recharger la page d'un poste partagé la ferme, et le cloud oublie la session.
  assert.equal(sql("SELECT count(*) FROM session_portail WHERE fermee_le IS NULL"), "1");
  await page.reload();
  await titre(page, CONNEXION);
  await attendre(() => sql("SELECT count(*) FROM session_portail WHERE fermee_le IS NULL") === "0", "la session est fermée au cloud");
  etape("bouton retour ; page rechargée : session de passage fermée, au cloud aussi");

  // 5. Sans rien faire pendant une demi-heure : fermé, avec une phrase.
  const connecter = async (p, qui, motDePasse, rester = false) => {
    await titre(p, CONNEXION);
    await p.getByLabel("Téléphone, e-mail ou nom de connexion").fill(qui);
    await p.getByLabel("Mot de passe", { exact: true }).fill(motDePasse);
    if (rester) await p.getByLabel("Rester connecté").check();
    await p.getByRole("button", { name: "Entrer" }).click();
  };
  await page.clock.install();
  await connecter(page, nomPapier.replace("-", " ").toUpperCase(), "mangue-verte");
  await titre(page, "Bonjour Mariama");
  await page.clock.runFor(29 * 60_000);
  await page.mouse.click(180, 300);
  await page.clock.runFor(29 * 60_000);
  await titre(page, "Bonjour Mariama");
  await page.clock.runFor(2 * 60_000);
  await titre(page, CONNEXION);
  await page.getByRole("status").filter({ hasText: "Le portail s'est fermé" }).waitFor();
  await capture(page, "5-ferme-tout-seul");
  await c.close();
  etape("trente minutes sans rien faire : le portail se ferme");

  // 6. Sur son téléphone : « Rester connecté », la page rouverte, puis la session fermée ailleurs.
  c = await contexte();
  page = await ouvrirPage(c);
  await page.goto(url);
  await connecter(page, nomPapier, "mangue-verte", true);
  await titre(page, "Bonjour Mariama");
  await page.reload();
  await titre(page, "Bonjour Mariama");
  // Réseau coupé : on le dit, la session reste ; il revient, tout revient.
  await c.setOffline(true);
  await page.evaluate(() => 0);
  const autre = await ouvrirPage(c);
  await c.setOffline(false);
  await autre.goto(url);
  await titre(autre, "Bonjour Mariama");
  await autre.route("**/portail/accueil", (r) => r.abort());
  await autre.reload();
  await autre.getByText("Pas de connexion Internet").waitFor();
  await capture(autre, "6-sans-reseau");
  await autre.unroute("**/portail/accueil");
  await autre.getByRole("button", { name: "Réessayer" }).click();
  await titre(autre, "Bonjour Mariama");
  // Sortir dans un onglet ferme l'autre.
  await autre.getByRole("button", { name: "Sortir" }).click();
  await titre(autre, CONNEXION);
  await titre(page, CONNEXION);
  assert.equal(await garde(page), '[[],[],""]', "plus rien après « Sortir »");
  // Une session fermée par le cloud : retour à la porte, avec une phrase.
  await connecter(page, nomPapier, "mangue-verte", true);
  await titre(page, "Bonjour Mariama");
  sql("UPDATE session_portail SET fermee_le = now() WHERE fermee_le IS NULL");
  await page.reload();
  await page.getByRole("status").filter({ hasText: "Votre session a pris fin" }).waitFor();
  // Un papier scanné sur un téléphone resté connecté : l'écran du code s'ouvre, « Retour » ramène
  // à l'accueil. Une session de passage efface celle qu'on avait gardée.
  await connecter(page, nomPapier, "mangue-verte", true);
  await titre(page, "Bonjour Mariama");
  await page.goto(`${url}/#nom=${nomPapier}`);
  await page.reload();
  await titre(page, "J'ai un code");
  assert.equal(await page.getByLabel("Nom de connexion").inputValue(), nomPapier);
  await page.goBack();
  await titre(page, "Bonjour Mariama");
  await page.getByRole("button", { name: "Sortir" }).click();
  await page.evaluate(() => localStorage.setItem("portail.session", JSON.stringify({ jeton: "vieux", expire_le: "2999-01-01" })));
  await connecter(page, nomPapier, "mangue-verte");
  await titre(page, "Bonjour Mariama");
  assert.equal(await garde(page), '[[],[],""]', "la session gardée d'avant est effacée");
  await c.close();
  etape("son téléphone : session gardée, réseau coupé, deux onglets, session fermée par le cloud");

  // 7. Créer son compte soi-même, puis le relier à l'école avec le code montré.
  const dernierCode = () => [...readFileSync(process.env.PIGMENT_JOURNAL, "utf8").replace(/\x1b\[[0-9;]*m/g, "").matchAll(/code=(\d{6})/g)].at(-1)[1];
  c = await contexte();
  page = await ouvrirPage(c);
  await page.goto(url);
  await page.getByRole("button", { name: /Créer mon compte/ }).click();
  await titre(page, "Créer mon compte");
  await page.getByLabel("Prénom").fill("Kadiatou");
  await page.getByLabel("Nom", { exact: true }).fill("Diallo");
  await page.getByLabel("Téléphone ou e-mail").fill("622 00 02 33");
  await page.getByLabel("Choisir un mot de passe").fill("riz-au-gras");
  await capture(page, "7-creer-mon-compte");
  await page.getByRole("button", { name: "Recevoir le code" }).click();
  await titre(page, "Le code reçu");
  await capture(page, "8-le-code-recu");
  await page.getByLabel("Code", { exact: true }).fill("000000");
  await page.getByRole("button", { name: "Entrer" }).click();
  await page.getByRole("alert").waitFor();
  await page.getByLabel("Code", { exact: true }).fill(dernierCode());
  await page.getByRole("button", { name: "Entrer" }).click();
  await titre(page, "Bonjour Kadiatou");
  await capture(page, "9-pas-encore-relie");
  await page.getByRole("button", { name: "Montrer mon code" }).click();
  await titre(page, "Mon code pour l'école");
  await page.getByRole("button", { name: "Montrer mon code" }).click();
  const code = await page.locator(".code-court").innerText();
  assert.match(code, /^[A-Z0-9]{4}-?[A-Z0-9]{4}$/);
  await capture(page, "10-mon-code");
  // Revenir à l'accueil puis au code : c'est toujours le même (un nouveau remplacerait l'ancien).
  await page.goBack();
  await titre(page, "Bonjour Kadiatou");
  await page.getByRole("button", { name: "Montrer mon code" }).click();
  assert.equal(await page.locator(".code-court").innerText(), code);
  execFileSync("cargo", ["test", "-q", "-p", "synchro", "--test", "famille_d_essai", "--", "--ignored", "l_ecole_relie"], {
    cwd: "..",
    stdio: "pipe",
    env: { ...process.env, PIGMENT_CODE: code },
  });
  await page.goBack();
  await carteDe(page, "Aïssatou DIALLO");
  etape("un compte créé soi-même, son code montré, l'école le relie : l'enfant apparaît");
  await page.getByRole("button", { name: "Sortir" }).click();
  await titre(page, CONNEXION);

  // 8. Mot de passe oublié : le code du téléphone, un nouveau mot de passe, et l'on est entré.
  await page.getByRole("button", { name: "Mot de passe oublié" }).click();
  await titre(page, "Mot de passe oublié");
  await page.getByLabel("Téléphone ou e-mail").fill("+224 622 000 233");
  await capture(page, "11-mot-de-passe-oublie");
  await page.getByRole("button", { name: "Recevoir le code" }).click();
  await titre(page, "Un nouveau mot de passe");
  await page.getByLabel("Code", { exact: true }).fill(dernierCode());
  await page.getByLabel("Choisir un mot de passe").fill("riz-au-soumbara");
  await capture(page, "12-nouveau-mot-de-passe");
  await page.getByRole("button", { name: "Entrer" }).click();
  await titre(page, "Bonjour Kadiatou");
  // Le bouton retour, une fois entré, ne ramène pas à la porte.
  await page.goBack().catch(() => undefined);
  await titre(page, "Bonjour Kadiatou");
  etape("mot de passe oublié : changé, et la personne est entrée");
  await c.close();

  assert.deepEqual(problemes, [], "aucun débordement, texte illisible, cible trop petite ni demande au dehors");
  console.log("PORTAIL : parcours réussi");
} catch (e) {
  if (captures) await page?.screenshot({ path: `${captures}/echec.png`, fullPage: true }).catch(() => undefined);
  console.error("Écran :", await page?.locator("body").innerText().catch(() => "?"));
  if (problemes.length) console.error("Problèmes :", problemes);
  throw e;
} finally {
  await navigateur.close();
}

async function carteDe(p, nom) {
  await p.getByRole("region", { name: nom }).waitFor();
}
