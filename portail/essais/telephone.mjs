// Le portail dans le vrai Chrome d'un vrai système Android (D-118) : un téléphone simulé par
// Google, le cloud mis en ligne par scripts/essai-cloud-reel.sh, son nom et son https. Ce que le
// navigateur d'un ordinateur ne montre pas : la version de Chrome du téléphone, la touche retour,
// l'écran couché, la grande écriture, le clavier, le mode avion, Chrome fermé puis rouvert.
//
//   PIGMENT_URL       https://…, l'adresse du cloud
//   PIGMENT_PAPIER    « nom de connexion » et « code » remis par l'école
//   PIGMENT_CAPTURES  dossier des photos de l'écran du téléphone

import { createRequire } from "node:module";
import { mkdirSync } from "node:fs";
import { execFileSync } from "node:child_process";
import assert from "node:assert/strict";
import { boitesTropPleines, textesIllisibles } from "../../bureau/essais/lisible.mjs";

const { _android } = createRequire(import.meta.url)("playwright");
const url = process.env.PIGMENT_URL;
const [nom, code] = process.env.PIGMENT_PAPIER.split(" ");
const captures = process.env.PIGMENT_CAPTURES;
mkdirSync(captures, { recursive: true });
const MOT_DE_PASSE = "mangue-verte";

const adb = (...a) => execFileSync("adb", ["shell", ...a], { encoding: "utf8" }).trim();
const [telephone] = await _android.devices();
assert.ok(telephone, "pas de téléphone");
telephone.setDefaultTimeout(60_000);
console.log(`Android ${adb("getprop", "ro.build.version.release")}, ${adb("dumpsys package com.android.chrome | grep -m1 versionName")}, ${adb("wm", "size")}, ${adb("wm", "density")}`);

const problemes = [];
const etape = (texte) => console.log(`- ${texte}`);
const pause = (ms) => new Promise((r) => setTimeout(r, ms));
let navigateur, page;
const ouvrirChrome = async () => {
  navigateur = await telephone.launchBrowser({ hasTouch: true }); // sans quoi Playwright refuse de toucher l'écran
  navigateur.setDefaultTimeout(60_000);
  page = await navigateur.newPage();
  page.on("pageerror", (e) => problemes.push(`erreur : ${e.message}`));
  page.on("console", (m) => /Content.Security|Refused/i.test(m.text()) && problemes.push(`console : ${m.text()}`));
  page.on("request", (r) => r.url().startsWith(url) || r.url().startsWith("data:") || problemes.push(`demande au dehors : ${r.url()}`));
};
const titre = (texte) => page.getByRole("heading", { level: 1, name: texte }).waitFor();
const ecrit = async () => (await page.locator("main").innerText()).replaceAll("\u00a0", " ").replaceAll("\u202f", " ");
const photo = (fichier) => telephone.screenshot({ path: `${captures}/${fichier}.png` });
/** L'écran tel qu'il est : rien ne déborde, tout se lit, tout se touche. Puis la photo. */
const regarder = async (fichier) => {
  await page.locator("main[aria-busy=true]").waitFor({ state: "detached" });
  await pause(600);
  const m = await page.evaluate(() => ({ large: innerWidth, haut: innerHeight, trop: document.documentElement.scrollWidth - document.documentElement.clientWidth, echelle: visualViewport.scale }));
  if (m.trop > 0) problemes.push(`${fichier} déborde de ${m.trop} px`);
  if (m.echelle !== 1) problemes.push(`${fichier} s'ouvre zoomé (${m.echelle})`);
  for (const mesure of [boitesTropPleines, textesIllisibles]) for (const t of await page.evaluate(mesure)) problemes.push(`${fichier} : ${t}`);
  const petites = await page.evaluate(() =>
    [...document.querySelectorAll("button, a, label.case")].filter((e) => e.getBoundingClientRect().height < 44).map((e) => e.innerText || e.getAttribute("aria-label")),
  );
  for (const p of petites) problemes.push(`${fichier} : « ${p} » est trop petit pour un doigt`);
  await photo(fichier);
  return m;
};
const retour = () => adb("input", "keyevent", "KEYCODE_BACK");

try {
  await ouvrirChrome();
  await page.goto(url);
  await titre("Suivre la scolarité");
  assert.equal(await page.evaluate(() => isSecureContext), true);
  const ecran = await regarder("1-connexion");
  etape(`le portail s'ouvre en https : ${ecran.large} × ${ecran.haut}, ${await page.evaluate(() => navigator.userAgent.match(/Chrome\/[\d.]+/)[0])}`);

  // Le dessin du papier : l'appareil photo ouvre cette adresse, le nom est déjà écrit.
  await page.goto(`${url}/#nom=${nom}`);
  await page.reload();
  await titre("J'ai un code");
  assert.equal(await page.getByLabel("Nom de connexion").inputValue(), nom);
  // Le clavier du téléphone s'ouvre : le champ où l'on écrit reste visible.
  const champ = page.getByLabel("Choisir un mot de passe");
  await champ.tap();
  await pause(1500);
  const vu = await champ.evaluate((e) => {
    const r = e.getBoundingClientRect();
    return { bas: r.bottom, visible: visualViewport.offsetTop + visualViewport.height, haut: r.top - visualViewport.offsetTop, plein: innerHeight };
  });
  assert.ok(vu.haut >= 0 && vu.bas <= vu.visible, `le clavier cache le champ : ${JSON.stringify(vu)}`);
  await photo("2-clavier");
  const clavier = adb("dumpsys input_method | grep -m1 mInputShown");
  etape(`le champ reste visible sous le doigt (${clavier})`);
  await page.getByLabel("Code", { exact: true }).fill(code);
  await champ.fill(MOT_DE_PASSE);
  // Son propre téléphone : rester connecté.
  await page.getByText("Rester connecté").tap();
  assert.equal(await page.getByLabel("Rester connecté").isChecked(), true);
  await page.getByRole("button", { name: "Entrer" }).tap();
  await titre("Bonjour Mariama");
  await page.getByRole("region", { name: "Aïssatou BAH" }).waitFor();
  await regarder("3-accueil");
  etape("le papier de l'école ouvre le portail");

  // Les rubriques, au doigt, et la touche retour du téléphone.
  await page.getByRole("region", { name: "Aïssatou BAH" }).getByRole("button", { name: "Tout son dossier" }).tap();
  await titre("Aïssatou BAH");
  await page.getByText("Ses autres années").waitFor();
  await regarder("4-dossier");
  for (const [rubrique, entete, attendu, fichier] of [
    [/^Notes/, "Notes", "Dictée", "5-notes"],
    [/^Emploi du temps/, "Emploi du temps", "Mathématiques", "6-emploi-du-temps"],
    [/^Absences/, "Absences et retards", "Retard de 10 minutes", "7-absences"],
    [/^Frais/, "Frais de l'école", "75 000 GNF", "8-frais"],
  ]) {
    await page.locator("ul.faits").first().getByRole("button", { name: rubrique }).tap();
    await titre(entete);
    await page.getByText(attendu).first().waitFor();
    await regarder(fichier);
    retour();
    await titre("Aïssatou BAH");
  }
  etape("quatre rubriques, et la touche retour ramène au dossier");

  // Le téléphone couché, puis la plus grande écriture du système.
  adb("settings", "put", "system", "accelerometer_rotation", "0");
  adb("settings", "put", "system", "user_rotation", "1");
  await page.waitForFunction(() => innerWidth > innerHeight);
  await regarder("9-couche");
  adb("settings", "put", "system", "user_rotation", "0");
  await page.waitForFunction(() => innerWidth < innerHeight);
  adb("settings", "put", "system", "font_scale", "1.3");
  await pause(3000);
  await titre("Aïssatou BAH");
  await regarder("10-grande-ecriture");
  adb("settings", "put", "system", "font_scale", "1.0");
  etape("couché, et en grande écriture : rien ne déborde");

  // Mode avion : ce qu'on a lu reste là, et le portail le dit.
  await pause(2000);
  const avion = (o) => adb("cmd", "connectivity", "airplane-mode", o ? "enable" : "disable");
  avion(true);
  await page.waitForFunction(() => !navigator.onLine);
  await page.locator("ul.faits").first().getByRole("button", { name: /^Notes/ }).tap();
  await titre("Notes");
  await page.getByText("Pas de connexion Internet").waitFor();
  assert.ok((await ecrit()).includes("Dictée"));
  await photo("11-mode-avion");
  avion(false);
  await page.waitForFunction(() => navigator.onLine);
  await pause(3000);
  await page.getByRole("button", { name: "Réessayer" }).tap();
  await page.getByText("Pas de connexion Internet").waitFor({ state: "detached" });
  etape("mode avion : ce qui est déjà lu reste lisible, puis le réseau revient");

  // Chrome fermé (le téléphone le fait de lui-même), puis rouvert : on est toujours connecté.
  await navigateur.close();
  adb("am", "force-stop", "com.android.chrome");
  await ouvrirChrome();
  await page.goto(url);
  await titre("Bonjour Mariama").catch(async (e) => {
    // Playwright rouvre Chrome avec une mémoire vide : on l'écrit, on ne l'invente pas.
    if (!(await page.getByText("Suivre la scolarité").count())) throw e;
    console.log("  Chrome rouvert à neuf par l'outil d'essai : reconnexion au mot de passe");
    await page.getByLabel("Téléphone, e-mail ou nom de connexion").fill(nom);
    await page.getByLabel("Mot de passe", { exact: true }).fill(MOT_DE_PASSE);
    await page.getByRole("button", { name: "Entrer" }).tap();
    await titre("Bonjour Mariama");
  });
  await regarder("12-rouvert");
  etape("Chrome fermé puis rouvert");

  // De nuit : le téléphone passe en sombre, le portail aussi.
  adb("cmd", "uimode", "night", "yes");
  await pause(3000);
  console.log(`  sombre : ${await page.evaluate(() => `${matchMedia("(prefers-color-scheme: dark)").matches} / portail ${document.documentElement.classList.contains("sombre")}`)}`);
  await regarder("13-sombre");
  adb("cmd", "uimode", "night", "no");
  assert.deepEqual(problemes, []);
  console.log("PORTAIL SUR ANDROID : TOUT EST BON");
} catch (e) {
  for (const p of problemes) console.log(`problème : ${p}`);
  await photo("echec").catch(() => {});
  console.log(await page?.locator("body").innerText().catch(() => ""));
  throw e;
} finally {
  await navigateur?.close().catch(() => {});
  await telephone.close();
}
