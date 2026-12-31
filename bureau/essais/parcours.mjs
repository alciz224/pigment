// Essai de bout en bout de l'application du bureau (D-059), dans un vrai navigateur, contre un
// vrai serveur d'école : relier le poste, refus en français, connexion, « Aujourd'hui », menu.
// Il prend aussi les captures (PIGMENT_CAPTURES). Lancé par scripts/essai-bureau.sh.
//
//   PIGMENT_URL      adresse de l'interface (vite preview)       http://127.0.0.1:4173
//   PIGMENT_CLE      clé du poste (serveur-ecole inscrire-poste)
//   PIGMENT_IDENTIFIANT, PIGMENT_MOT_DE_PASSE
//   PIGMENT_CAPTURES dossier des captures (facultatif)
//   PIGMENT_SOMBRE   « oui » : chaque capture est aussi prise en sombre (dossier sombre/) et dans
//                    la plus petite fenêtre (dossier etroit/)
//   PIGMENT_BASE_ESSAI  la base de l'école, pour y simuler les envois de SMS
//   PIGMENT_CARTE    une carte attendue sur « Aujourd'hui » (facultatif)

import { createRequire } from "node:module";
import { mkdirSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { execFileSync } from "node:child_process";
import assert from "node:assert/strict";

// Playwright est celui de la machine (installé globalement), pas une dépendance du projet.
const { chromium } = createRequire(import.meta.url)("playwright");

const url = process.env.PIGMENT_URL ?? "http://127.0.0.1:4173";
const cle = process.env.PIGMENT_CLE;
const identifiant = process.env.PIGMENT_IDENTIFIANT;
const motDePasse = process.env.PIGMENT_MOT_DE_PASSE;
const captures = process.env.PIGMENT_CAPTURES;
assert.ok(cle && identifiant && motDePasse, "PIGMENT_CLE, PIGMENT_IDENTIFIANT, PIGMENT_MOT_DE_PASSE");
const enSombre = captures && process.env.PIGMENT_SOMBRE === "oui";
if (captures) mkdirSync(captures, { recursive: true });
if (enSombre) for (const d of ["sombre", "etroit"]) mkdirSync(`${captures}/${d}`, { recursive: true });

// Le champ de date suit la langue du navigateur : celle d'un poste guinéen, le français ;
// et un nom de fichier garde ses accents.
const navigateur = await chromium.launch({ args: ["--lang=fr-FR"], env: { ...process.env, LC_ALL: "C.UTF-8", LANGUAGE: "fr" } });
const page = await navigateur.newPage({
  viewport: { width: 1280, height: 800 },
  deviceScaleFactor: captures ? 2 : 1,
  locale: "fr-FR",
  colorScheme: "light",
  reducedMotion: "reduce", // Les couleurs se mesurent posées, pas en chemin.
});
// Des données arrangées dans la base de l'essai (`coeur/tests/ecole_d_essai.rs`) ; un échec se lit.
const arranger = (quoi) => execFileSync("cargo", ["test", "-q", "-p", "coeur", "--test", "ecole_d_essai", "--", "--ignored", quoi], { cwd: "..", stdio: "pipe", encoding: "utf8" });
const erreurs = [];
page.on("pageerror", (e) => erreurs.push(e.message));
// Rien ne doit élargir la page : un texte trop long passe à la ligne (E-177).
const debordements = [];
// Chaque texte se lit, en clair comme en sombre (D-104) : contraste d'au moins 4,5, ou 3 pour un
// grand titre. Un bouton éteint et le logo ne comptent pas.
const illisibles = new Set();
const textesIllisibles = () => {
  const couleur = (c) => {
    const n = c.match(/[\d.]+/g).map(Number);
    return { c: n.slice(0, 3), a: n[3] ?? 1 };
  };
  const sur = ({ c, a }, fond) => c.map((v, i) => v * a + fond[i] * (1 - a));
  const lumiere = (c) => {
    const [r, v, b] = c.map((x) => (x / 255 <= 0.04045 ? x / 255 / 12.92 : ((x / 255 + 0.055) / 1.055) ** 2.4));
    return 0.2126 * r + 0.7152 * v + 0.0722 * b;
  };
  const contraste = (a, b) => {
    const [x, y] = [lumiere(a), lumiere(b)].sort((m, n) => n - m);
    return (x + 0.05) / (y + 0.05);
  };
  const trouves = [];
  const mesurer = (el, encre, texte) => {
    const chemin = [];
    for (let e = el; e; e = e.parentElement) chemin.unshift(getComputedStyle(e));
    const poser = (i, fond) => {
      const b = sur(couleur(chemin[i].backgroundColor), fond);
      const r = i === chemin.length - 1 ? [b, sur(couleur(encre), b)] : poser(i + 1, b);
      const o = Number(chemin[i].opacity);
      return o < 1 ? r.map((c) => sur({ c, a: o }, fond)) : r;
    };
    const [fond, lettre] = poser(0, [255, 255, 255]);
    const s = getComputedStyle(el);
    const taille = parseFloat(s.fontSize);
    const grand = taille >= 24 || (taille >= 18.66 && Number(s.fontWeight) >= 700);
    const k = contraste(fond, lettre);
    if (k < (grand ? 3 : 4.5)) trouves.push(`${el.tagName.toLowerCase()}.${el.className} « ${texte.trim().slice(0, 30)} » ${k.toFixed(2)}`);
  };
  for (const el of document.body.querySelectorAll("*")) {
    if (el.closest(":disabled, .logo, .cache, option, svg, script")) continue;
    if (!el.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
    if (el.matches("input, textarea, select")) {
      if (el.matches("[type=checkbox], [type=radio]")) continue;
      if (el.value) mesurer(el, getComputedStyle(el).color, el.value);
      else if (el.placeholder) mesurer(el, getComputedStyle(el, "::placeholder").color, el.placeholder);
      continue;
    }
    const texte = [...el.childNodes].filter((n) => n.nodeType === 3).map((n) => n.data).join("");
    if (texte.trim()) mesurer(el, getComputedStyle(el).color, texte);
  }
  return trouves;
};
// Ce qui vient d'être fait se voit aussi quand on a descendu la page (règle 133).
const faitVisible = async (ou) => {
  await page.setViewportSize({ width: 1280, height: 420 });
  await page.evaluate(() => window.scrollTo(0, document.body.scrollHeight));
  const [bas, place] = [await page.evaluate(() => window.scrollY), await page.locator(".bandeau-fait").boundingBox()];
  assert.ok(bas > 150 && place.y >= 56 && place.y < 200, `ce qui vient d'être fait reste visible : ${ou} (${bas}, ${place?.y})`);
  await page.setViewportSize({ width: 1280, height: 800 });
};
// Une carte ne coupe pas son contenu et ne le laisse pas sortir : une colonne cachée à droite
// ne se verrait pas autrement. Un texte fini par « … » est voulu.
const boitesTropPleines = () => {
  const trouves = [];
  // Dans une carte, « c'est fait » ne suivrait pas la page et couvrirait la ligne d'après (E-184).
  if (document.querySelector(".feuille .bandeau-fait")) trouves.push("bandeau-fait dans une carte");
  for (const el of document.querySelectorAll("#app *")) {
    if (el.closest(".cache, svg, option") || el.matches("input, select, textarea") || !el.clientWidth) continue;
    const s = getComputedStyle(el);
    if (s.textOverflow === "ellipsis" || !el.checkVisibility()) continue;
    const boite = s.overflowX !== "visible" || s.borderRightWidth !== "0px" || s.backgroundColor !== "rgba(0, 0, 0, 0)";
    const trop = el.scrollWidth - el.clientWidth;
    // Une carte plus large que sa place touche sa voisine (E-253).
    const enRang = el.matches("ul > li") && el.parentElement.className.includes("cartes");
    if ((boite || enRang) && trop > 1) trouves.push(`${el.tagName.toLowerCase()}.${el.className} de ${trop} px`);
  }
  return trouves;
};
const capture = async (nom) => {
  // À la taille de tous les jours, puis à la plus petite fenêtre permise (tauri.conf.json).
  const { width, height } = page.viewportSize();
  for (const largeur of [1024, width]) {
    await page.setViewportSize({ width: largeur, height });
    const trop = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
    if (trop > 0) debordements.push(`${nom} à ${largeur} px : ${trop} px`);
    for (const t of await page.evaluate(boitesTropPleines)) debordements.push(`${nom} à ${largeur} px : ${t}`);
    if (enSombre && largeur !== width) await page.screenshot({ path: `${captures}/etroit/${nom}.png` });
  }
  const etait = await page.evaluate(() => document.documentElement.classList.contains("sombre"));
  for (const sombre of [false, true]) {
    // Deux images dessinées après le changement : sinon une photo peut partir sans la croix ni les boutons (E-248).
    await page.evaluate((s) => {
      document.documentElement.classList.toggle("sombre", s);
      return new Promise((fini) => requestAnimationFrame(() => requestAnimationFrame(fini)));
    }, sombre);
    for (const t of await page.evaluate(textesIllisibles)) illisibles.add(`${sombre ? "sombre" : "clair"}, ${nom} : ${t}`);
    if (sombre ? enSombre : captures) await page.screenshot({ path: `${captures}/${sombre ? "sombre/" : ""}${nom}.png` });
  }
  await page.evaluate((s) => document.documentElement.classList.toggle("sombre", s), etait);
};
// La déconnexion est dans le profil, en haut à droite (D-104).
const deconnecter = async () => {
  await page.getByRole("button", { name: "Mon profil" }).click();
  await page.getByRole("button", { name: "Se déconnecter" }).click();
};
const etape = (texte) => console.log(`- ${texte}`);

try {
  await page.goto(url);

  // 1. Relier le poste : sans code, une phrase ; un mauvais code ; puis la clé de l'installation.
  await page.getByRole("heading", { name: "Relier ce poste à l'école" }).waitFor();
  await page.getByLabel("Adresse du serveur de l'école").fill("192.168.1.10:8080");
  await capture("1-relier-le-poste");
  await page.getByRole("button", { name: "Relier le poste" }).click();
  await page.getByRole("alert").filter({ hasText: "Donner le code du poste" }).waitFor();
  await page.getByLabel("Code du poste").fill("ABCD EFGH");
  await page.getByRole("button", { name: "Relier le poste" }).click();
  await page.getByRole("alert").filter({ hasText: "Ce code n'est pas bon" }).waitFor();
  etape("poste sans code, puis mauvais code : refus en français");
  await page.getByLabel("Code du poste").fill(cle);
  await page.getByRole("button", { name: "Relier le poste" }).click();

  // 2. Connexion : un mauvais mot de passe est refusé par le moteur, en français.
  await page.getByRole("heading", { name: "Connexion" }).waitFor();
  await page.getByLabel("Identifiant").fill(identifiant);
  await page.getByLabel("Mot de passe").fill("pas-le-bon");
  // Un mot de passe se relit d'un geste, puis se cache de nouveau (D-104).
  const oeil = page.getByRole("button", { name: "Voir ce qui est écrit" });
  assert.equal(await page.getByLabel("Mot de passe").getAttribute("type"), "password");
  await oeil.click();
  assert.equal(await page.getByLabel("Mot de passe").getAttribute("type"), "text");
  await oeil.click();
  assert.equal(await page.getByLabel("Mot de passe").getAttribute("type"), "password");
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

  //    Clair ou sombre (D-104) : le poste suit l'ordinateur, puis le choix, gardé après une
  //    relance ; revenir à ce que montre l'ordinateur efface le choix.
  const estSombre = () => page.evaluate(() => document.documentElement.classList.contains("sombre"));
  const choixGarde = () => page.evaluate(() => localStorage.getItem("pigment.theme"));
  assert.equal(await estSombre(), false, "clair comme l'ordinateur");
  await page.emulateMedia({ colorScheme: "dark" });
  await page.getByRole("button", { name: "Passer au clair" }).waitFor();
  assert.equal(await estSombre(), true, "le bureau suit l'ordinateur");
  await page.emulateMedia({ colorScheme: "light" });
  await page.getByRole("button", { name: "Passer au sombre" }).click();
  await page.getByRole("button", { name: "Passer au clair" }).waitFor();
  assert.equal(await choixGarde(), "sombre");
  await page.reload();
  await page.getByRole("heading", { name: /^Bonjour |^Connexion$/ }).waitFor();
  assert.equal(await estSombre(), true, "le choix reste après une relance");
  if (await page.getByRole("heading", { name: "Connexion" }).count()) {
    await page.getByLabel("Identifiant").fill(identifiant);
    await page.getByLabel("Mot de passe").fill(motDePasse);
    await page.getByRole("button", { name: "Entrer" }).click();
  }
  await page.locator(".carte[data-carte]").first().waitFor();
  if (captures) await page.screenshot({ path: `${captures}/3-sombre.png` });
  // Un bulletin ou un reçu s'imprime toujours en noir sur blanc, même d'un poste en sombre.
  const encres = () => page.evaluate(() => ["--texte", "--surface"].map((v) => getComputedStyle(document.documentElement).getPropertyValue(v).trim()));
  await page.emulateMedia({ media: "print" });
  assert.deepEqual(await encres(), ["#0b0f18", "#fff"], "on imprime en clair");
  await page.emulateMedia({ media: null });
  await page.getByRole("button", { name: "Passer au clair" }).click();
  await page.getByRole("button", { name: "Passer au sombre" }).waitFor();
  assert.deepEqual([await estSombre(), await choixGarde()], [false, null], "de nouveau comme l'ordinateur");
  await page.getByRole("button", { name: "Mon profil" }).click();
  await page.locator(".profil-qui", { hasText: identifiant }).waitFor();
  // Le voile qui ferme le menu au toucher ne cache rien de la page.
  assert.equal(await page.locator(".profil-voile").evaluate((e) => getComputedStyle(e).backgroundColor), "rgba(0, 0, 0, 0)");
  await capture("3-profil");
  await page.keyboard.press("Escape");
  await page.locator(".profil-menu").waitFor({ state: "detached" });
  await page.locator(".carte").first().waitFor();
  etape("clair ou sombre : suit l'ordinateur, le choix reste, l'impression toujours claire");

  // 4. Le menu vient du moteur ; une carte ouvre son écran.
  await page.getByRole("navigation", { name: "Menu" }).getByRole("button", { name: "Élèves" }).waitFor();
  await page.locator(".carte").first().click();
  await page.getByRole("heading", { name: "Préparer l'année" }).waitFor();
  etape("une carte ouvre son écran");
  await page.getByRole("navigation", { name: "Menu" }).getByRole("button", { name: "Aujourd'hui" }).click();
  await page.getByRole("heading", { name: /^Bonjour / }).waitFor();

  // 5. « Faire l'appel » (D-060) : la liste du moteur (ou la seule classe, ouverte
  //    directement), tout le monde présent par défaut ; une absente, un retard de 10 min,
  //    enregistrer, puis la feuille du moment relue garde ce qui a été dit.
  const menu = page.getByRole("navigation", { name: "Menu" });
  await menu.getByRole("button", { name: "Appel" }).click();
  await page.getByRole("heading", { name: /Faire l'appel|CM2|[0-9]/ }).first().waitFor();
  await page.locator(".classe-tuile, .eleve, .vide").first().waitFor();
  if (await page.locator(".classe-tuile").count()) {
    await capture("5-appel-classes");
    const aFaire = page.locator(".classe-tuile.a-faire");
    await ((await aFaire.count()) ? aFaire.first() : page.locator(".classe-tuile").first()).click();
  }
  await page.locator(".eleve, .vide").first().waitFor();
  if (await page.locator(".barre-envoi").count()) {
    const lignes = page.locator(".eleve");
    assert.ok((await lignes.count()) >= 3, "au moins trois élèves");
    // Présent par défaut.
    const presents = await page.locator('.option.present[aria-pressed="true"]').count();
    assert.equal(presents, await page.locator(".choix").count(), "tout le monde présent par défaut");
    await lignes.nth(1).getByRole("button", { name: "Absent" }).click();
    await lignes.nth(2).getByRole("button", { name: "Retard" }).click();
    await lignes.nth(2).getByRole("button", { name: "10 min" }).click();
    const absente = await lignes.nth(1).getAttribute("data-eleve");
    await capture("6-feuille-d-appel");
    const moment = await page.locator(".moment.actif span").first().innerText();
    await page.getByRole("button", { name: "Enregistrer l'appel" }).click();
    await page.getByRole("status").filter({ hasText: "enregistré" }).waitFor();
    await faitVisible("l'appel");
    etape(`appel du ${moment.toLowerCase()} enregistré (${absente} absente, un retard)`);
    // Relire le moment appelé : ce qui a été dit y est.
    await page.getByRole("tab", { name: new RegExp(moment) }).click();
    await page.locator(`.eleve[data-eleve="${absente}"] .option.absent[aria-pressed="true"]`).waitFor();
    await page.locator('.eleve.retard .minutes button.choisi', { hasText: "10 min" }).waitFor();
    const relu = await page.locator(".feuille-tete").innerText();
    assert.match(relu, /1 absent/, `résumé relu : ${relu}`);
    assert.match(relu, /1 retard/, `résumé relu : ${relu}`);
    assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
    etape(`feuille relue : « ${relu.trim()} »`);
    await capture("7-appel-enregistre");
  } else {
    etape(`appel fermé aujourd'hui : « ${(await page.locator(".vide").innerText()).trim()} »`);
  }

  // 6. « Saisir des notes » (D-061) : un cours, une évaluation créée en une ligne, les notes
  //    tapées au clavier (Entrée descend, « a » = absent), enregistrées puis relues ; une note
  //    trop haute est refusée sur sa ligne par le moteur, les autres restent.
  await menu.getByRole("button", { name: "Notes" }).click();
  await page.locator(".classe-tuile, .creation, .info").first().waitFor();
  if (await page.locator(".classe-tuile").count()) {
    await capture("8-notes-cours");
    const aFaire = page.locator(".classe-tuile.a-faire");
    await ((await aFaire.count()) ? aFaire.first() : page.locator(".classe-tuile").first()).click();
  }
  await page.locator(".creation").waitFor();
  const periodeChoisie = await page.getByLabel("Période").inputValue();
  assert.ok(periodeChoisie, "une période proposée");
  assert.match(await page.locator(".aide-creation").innerText(), / : du [0-9/]+ au [0-9/]+/);
  await page.getByLabel("Libellé (facultatif)").fill("Essai du bureau");
  await page.getByRole("button", { name: "Créer et saisir" }).click();
  await page.locator(".note input").first().waitFor();
  const etiquettes = await page.locator(".bandeau .puces").innerText();
  assert.ok(etiquettes.includes(periodeChoisie) && etiquettes.includes("Devoir"), `étiquettes : ${etiquettes}`);
  const notes = page.locator(".note input");
  assert.ok((await notes.count()) >= 3, "au moins trois élèves à noter");
  assert.equal(await notes.first().evaluate((e) => e === document.activeElement), true, "le curseur sur le premier");
  await page.keyboard.type("14,5");
  await page.keyboard.press("Enter");
  await page.keyboard.press("a");
  await page.keyboard.press("Enter");
  await page.keyboard.type("12");
  const absentNote = await page.locator(".eleve").nth(1).getAttribute("data-eleve");
  const coursNote = await page.locator(".bandeau").innerText();
  await capture("9-feuille-de-notes");
  await page.getByRole("button", { name: "Enregistrer (3)" }).click();
  await page.getByRole("status").filter({ hasText: "3 notes enregistrées" }).waitFor();
  await faitVisible("les notes");
  assert.equal(await notes.nth(0).inputValue(), "14,5");
  assert.equal(await notes.nth(1).inputValue(), "Absent");
  assert.equal(await notes.nth(2).inputValue(), "12");
  const compte = (await page.locator(".feuille-tete").innerText()).trim();
  assert.match(compte, /^3 notes sur /, compte);
  etape(`notes enregistrées et relues (14,5 ; ${absentNote} absent ; 12) : « ${compte.split("\n")[0]} »`);
  await notes.nth(2).fill("25");
  await page.getByRole("button", { name: "Enregistrer (1)" }).click();
  const refusNote = page.locator(".eleve.refusee .refus-ligne");
  await refusNote.waitFor();
  await page.waitForFunction(() => !document.querySelector(".barre-envoi .principal")?.disabled);
  assert.equal(await notes.nth(2).inputValue(), "25", "la ligne refusée garde ce qui a été tapé");
  assert.ok(await page.evaluate(() => !!document.activeElement?.closest(".eleve.refusee")), "on est ramené à la note refusée");
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  etape(`note trop haute refusée sur sa ligne : « ${(await refusNote.innerText()).trim()} »`);
  await capture("10-note-refusee");
  await page.getByRole("button", { name: "Les évaluations" }).click();
  await page.locator(".evaluation", { hasText: "Essai du bureau" }).waitFor();
  await page.locator(".groupe", { hasText: periodeChoisie }).waitFor();
  etape(`évaluation listée sous « ${periodeChoisie} », type en étiquette`);
  await capture("11-evaluations");

  // 7. « Encaisser » (D-062) : chercher, voir le compte, une avance refusée avant l'envoi,
  //    la tenue seule cochée et réglée en entier, encaissée, le reçu à l'écran puis imprimé.
  await menu.getByRole("button", { name: "Argent" }).click();
  await page.locator("#chercher").fill("ba");
  await page.locator(".trouve").first().waitFor();
  await capture("12-caisse-chercher");
  const payeurEleve = await page.locator(".trouve").first().getAttribute("data-eleve");
  await page.locator(".trouve").first().click();
  await page.locator(".frais").waitFor();
  const reste = (await page.locator(".bandeau p").innerText()).trim();
  assert.match(reste, /^Reste à payer : [0-9\s]+GNF$/, reste);
  await page.locator("#montant").fill("99999999");
  const avance = page.locator(".paiement .refus");
  await avance.waitFor();
  assert.match(await avance.innerText(), /Il ne reste que/);
  assert.equal(await page.locator(".paiement .principal").isDisabled(), true, "avance : bouton fermé");
  etape(`compte de ${payeurEleve} : « ${reste} » ; avance refusée : « ${(await avance.innerText()).trim()} »`);
  // Plusieurs types de frais : décocher la scolarité, ne régler que la tenue (D-062, point 6).
  assert.ok((await page.locator(".frais tbody tr").count()) >= 2, "plusieurs frais");
  await page.getByLabel("Régler Scolarité").uncheck();
  await page.locator(".tout-regler", { hasText: /Tout régler : 50.000.GNF/ }).waitFor();
  await page.locator(".tout-regler").click();
  await page.waitForFunction(() => /Encaisser 50.000.GNF/.test(document.querySelector(".paiement .principal")?.textContent ?? ""));
  const bouton = page.locator(".paiement .principal");
  const repartie = (await page.locator(".repartition").innerText()).replace(/\s+/g, " ").trim();
  assert.match(repartie, /^Tenue 50.000.GNF$/, repartie);
  assert.ok((await page.getByLabel("Payé par").inputValue()).trim(), "payeur prérempli");
  const couleur = await page.locator(".paiement .champ .etiquette").first().evaluate((e) => getComputedStyle(e).color);
  assert.notEqual(couleur, "rgb(255, 255, 255)", "les étiquettes du formulaire se lisent");
  etape(`scolarité décochée, « Tout régler » : ${repartie}`);
  await capture("13-caisse-montant");
  await bouton.click();
  await page.getByRole("heading", { name: "Paiement enregistré" }).waitFor();
  const total = (await page.locator(".recu-total").innerText()).replace(/\s+/g, " ").trim();
  assert.match(total, /Total 50.000.GNF/, total);
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  etape(`encaissé : ${(await page.locator(".bandeau p").innerText()).trim()}, « ${total} »`);
  await capture("14-recu");
  //    Un serveur lent : le reçu demandé ne revient pas par-dessus l'élève suivant.
  await page.route("**/bureau/caisse/recu", async (r) => {
    await new Promise((fin) => setTimeout(fin, 600));
    await r.continue();
  });
  await page.getByRole("button", { name: "Imprimer" }).click();
  assert.ok(await page.getByRole("button", { name: "Élève suivant" }).isDisabled(), "attendre le reçu à imprimer");
  await page.getByRole("button", { name: "Élève suivant" }).click();
  await page.unroute("**/bureau/caisse/recu");
  await page.locator("#chercher").waitFor();

  // 8. « Liste des élèves » (D-064) puis « Fiche de l'élève » (D-063) : les cartes de filtre,
  //    la classe, la recherche, la fiche, puis « Encaisser pour cet élève » ouvre son compte.
  await menu.getByRole("button", { name: "Élèves" }).click();
  await page.getByRole("heading", { name: /^Élèves · / }).waitFor();
  await page.locator(".ligne-eleve").first().waitFor();
  const nbCartes = await page.locator(".carte-filtre").count();
  assert.ok(nbCartes >= 5, `cartes de filtre : ${nbCartes}`);
  assert.equal(await page.locator(".carte-filtre.actif .carte-filtre-tete").innerText(), "Inscrits");
  const inscrits = await page.locator(".ligne-eleve").count();
  const compteListe = (await page.locator(".pied-liste").innerText()).replace(/\s+/g, " ").trim();
  assert.match(compteListe, new RegExp(`^1 à ${inscrits} sur ${inscrits} élèves`), compteListe);
  await capture("15-liste");
  // La carte « Paiement en retard » filtre : chaque ligne le dit.
  await page.locator(".carte-filtre", { hasText: "En retard" }).click();
  await page.locator(".carte-filtre.actif", { hasText: "En retard" }).waitFor();
  await page.waitForFunction(() => document.querySelector(".liste-eleves:not(.charge)"));
  const retards = await page.locator(".ligne-eleve").count();
  assert.ok(retards >= 1, "au moins un élève en retard");
  assert.equal(await page.locator(".ligne-eleve .pastille", { hasText: "Paiement en retard" }).count(), retards);
  // Une recherche qui ne trouve rien : l'état vide, puis « Effacer les filtres ».
  await page.locator("#chercher").fill("zzz");
  await page.locator(".vide-liste", { hasText: "Aucun élève ne correspond" }).waitFor();
  await page.locator(".vide-liste").getByRole("button", { name: "Effacer les filtres" }).click();
  await page.waitForFunction((n) => document.querySelectorAll(".ligne-eleve").length === n, inscrits);
  etape(`liste : ${nbCartes} cartes, « ${compteListe} », ${retards} en retard, état vide puis filtres effacés`);
  await page.locator("#chercher").fill("bah");
  await page.waitForFunction(() => document.querySelectorAll(".ligne-eleve").length === 1);
  await page.locator(".ligne-eleve").first().click();
  await page.locator(".fiche-identite h1").waitFor();
  const nomFiche = (await page.locator(".fiche-identite h1").innerText()).trim();
  assert.equal(nomFiche, payeurEleve);
  const argent = (await page.locator(".alerte-fiche.argent").innerText()).replace(/\s+/g, " ").trim();
  assert.match(argent, /à payer/, argent);
  await page.locator(".tuteur", { hasText: "Contact principal" }).waitFor();
  assert.match(await page.locator(".parcours").innerText(), /2026-2027/);
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  etape(`fiche de ${nomFiche} : « ${argent} », tuteurs, années dans l'école`);
  await capture("16-fiche");
  await page.getByRole("button", { name: "Encaisser pour cet élève" }).click();
  await page.locator(".frais").waitFor();
  assert.match(await page.locator(".bandeau h1").innerText(), new RegExp(`^${nomFiche}`));
  etape("« Encaisser pour cet élève » ouvre son compte à la caisse");

  // 9. « Inscrire un élève » (D-065) : un nom déjà connu est signalé, puis un nouvel élève
  //    inscrit à son niveau et rattaché à son tuteur ; la classe vient à la répartition (D96).
  await menu.getByRole("button", { name: "Élèves" }).click();
  await menu.getByRole("button", { name: "Inscrire un élève" }).click();
  await page.getByRole("heading", { name: /^Inscrire un élève · / }).waitFor();
  await page.locator("#nom").fill("Bah");
  await page.locator("#prenom").fill("Aïssatou");
  await page.locator(".semblable", { hasText: "Déjà inscrite cette année" }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("17-inscrire-deja-connue");
  etape("« Bah Aïssatou » : déjà connue, déjà inscrite cette année");
  await page.locator("#nom").fill("Sow");
  await page.locator("#prenom").fill("Mamadou");
  await page.getByRole("radio", { name: "Garçon" }).click();
  await page.getByLabel("Date de naissance").fill("2015-06-10");
  await page.locator("#niveau").selectOption("CM2");
  await page.locator(".aide-niveau", { hasText: /inscrits · 2 classes/ }).waitFor();
  // La classe ne se choisit pas ici : elle vient à la répartition (D96).
  assert.equal(await page.locator("#classe").count(), 0, "pas de classe à l'inscription");
  await page.locator("#tuteur-nom").fill("Sow");
  await page.locator("#tuteur-prenom").fill("Kadiatou");
  await page.locator("#telephone").fill("622 11 22 33");
  const couleurs = await page.locator(".inscription .etiquette").evaluateAll((l) => l.map((e) => getComputedStyle(e).color));
  assert.ok(couleurs.length >= 8 && couleurs.every((c) => c !== "rgb(255, 255, 255)"), "les étiquettes se lisent");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("17-inscrire");
  await page.getByRole("button", { name: "Inscrire", exact: true }).click();
  await page.getByRole("heading", { name: "SOW Mamadou est inscrit." }).waitFor();
  const details = (await page.locator(".details-inscrit").innerText()).replace(/\s+/g, " ");
  assert.match(details, /Matricule .*Niveau CM2.*Contact : SOW Kadiatou, mère.*La classe se choisit à la répartition/, details);
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  etape(`inscrit : ${details.trim()}`);
  await capture("18-inscrit");

  // 10. « Répartir dans les classes » (D-066) : SOW Mamadou attend sa classe ; le moteur propose,
  //     on ajuste à la main, puis on confirme.
  await page.locator(".actions-inscrit").getByRole("button", { name: "Répartir dans les classes" }).click();
  const cm2 = page.locator(".niveau-rep", { hasText: "CM2" });
  await cm2.locator(".pastille", { hasText: "1 à placer" }).waitFor();
  assert.equal(await cm2.getAttribute("aria-pressed"), "true", "le niveau qui attend est choisi");
  assert.equal(await page.locator(".critere.coche").count(), 1, "filles et garçons coché d'office");
  await page.locator(".critere", { hasText: "Redoublants répartis" }).click();
  assert.equal(await page.locator(".critere.coche .priorite", { hasText: "2" }).count(), 1, "ordre de priorité");
  await page.getByRole("button", { name: "Proposer une répartition" }).click();
  const choix = page.getByLabel("Classe de SOW Mamadou");
  await choix.waitFor();
  await page.getByText("1 élève placé dans 1 classe : ajuster si besoin, puis confirmer.").waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("19-repartir");
  await page.locator("section[aria-label=Proposition]").scrollIntoViewIfNeeded();
  await capture("19-proposition");
  const cm2a = await choix.locator("option", { hasText: /^CM2 A$/ }).getAttribute("value");
  await choix.selectOption(cm2a ?? "");
  await page.locator(".classe-rep", { hasText: "CM2 A" }).locator(".classe-rep-ajout", { hasText: "+1" }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  await page.getByRole("button", { name: "Confirmer la répartition" }).click();
  await page.getByRole("heading", { name: "1 élève placé." }).waitFor();
  const placement = (await page.locator(".details-inscrit").innerText()).replace(/\s+/g, " ");
  assert.match(placement, /CM2 A : 1 élève de plus/, placement);
  etape(`répartition : ${placement.trim()}`);
  await capture("20-reparti");
  await page.getByRole("button", { name: "Continuer la répartition" }).click();
  await cm2.locator(".pastille", { hasText: "tous placés" }).waitFor();

  // 11. « Ma caisse » (D-067) : le reçu de la tenue, ce que la caisse doit contenir, un arrêté
  //     avec un écart (commentaire exigé), puis une annulation motivée.
  await menu.getByRole("button", { name: "Argent" }).click();
  await menu.getByRole("button", { name: "Ma caisse" }).click();
  await page.locator(".recu-jour").first().waitFor();
  const attendu = (await page.locator(".carte-caisse-valeur").first().innerText()).replace(/\D/g, "");
  assert.ok(Number(attendu) >= 50000, `espèces attendues : ${attendu}`);
  assert.equal(await page.locator(".carte-caisse").count(), 4, "quatre cartes");
  await page.locator("#comptees").fill(String(Number(attendu) - 5000));
  await page.getByRole("button", { name: "Arrêter ma caisse" }).click();
  await page.locator("form[aria-label='Arrêté de caisse'] .refus", { hasText: "commentaire" }).waitFor();
  await page.locator("#commentaire").fill("Billet abîmé rendu au parent");
  await page.getByRole("button", { name: "Arrêter ma caisse" }).click();
  await page.locator(".message-arrete.attention", { hasText: /Manque de 5.000.GNF/ }).waitFor();
  await page.locator(".carte-caisse.attention", { hasText: "Remis" }).waitFor();
  etape(`arrêté : ${(await page.locator(".message-arrete").innerText()).trim()}`);
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("21-ma-caisse");
  await page.locator(".recu-jour").first().getByRole("button", { name: /^Annuler le reçu/ }).click();
  await page.getByRole("button", { name: "Annuler le reçu", exact: true }).click();
  await page.locator(".annulation .refus", { hasText: "pourquoi" }).waitFor();
  await page.locator("#motif").fill("Erreur de montant");
  await page.getByRole("button", { name: "Annuler le reçu", exact: true }).click();
  await page.locator(".recu-jour.annule", { hasText: "Annulé : Erreur de montant" }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  await page.getByText("Aucun encaissement valide : 1 reçu annulé.").waitFor();
  await page.locator("form[aria-label='Arrêté de caisse'] .entete", { hasText: "La caisse a changé depuis cet arrêté" }).waitFor();
  etape("reçu annulé avec son motif, toujours lisible ; l'arrêté remis est à refaire");
  await capture("22-recu-annule");

  // 12. « Arrêtés à valider » (D-068) : l'arrêté remis est à refaire (la caisse a changé) ;
  //     refait juste dans « Ma caisse », puis validé.
  await menu.getByRole("button", { name: "Arrêtés à valider" }).click();
  const arrete = page.locator("article.arrete").first();
  await arrete.locator(".arrete-refaire", { hasText: "La caisse a changé" }).waitFor();
  assert.equal(await arrete.getByRole("button", { name: "Valider l'arrêté" }).isDisabled(), true, "à refaire : pas de validation");
  await capture("23-arretes-a-refaire");
  await menu.getByRole("button", { name: "Ma caisse" }).click();
  await page.locator("#comptees").fill("0");
  await page.getByRole("button", { name: "Refaire l'arrêté" }).click();
  await page.locator(".message-arrete.bon", { hasText: "La caisse tombe juste." }).waitFor();
  await menu.getByRole("button", { name: "Arrêtés à valider" }).click();
  await arrete.locator(".message-arrete.bon", { hasText: "La caisse tombe juste." }).waitFor();
  await arrete.getByRole("button", { name: "Valider l'arrêté" }).click();
  await page.locator(".bandeau-fait", { hasText: /Arrêté de .* validé\./ }).waitFor();
  await page.locator(".valides .valide-ligne", { hasText: "Validé le" }).first().waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  etape(`arrêté : ${(await page.locator(".bandeau-fait").innerText()).trim()}`);
  await capture("24-arrete-valide");

  // 13. « Impayés » (D-069) : les élèves en retard, la règle qui s'applique ; écrire au
  //     tuteur ; une dérogation refusée sans motif, puis accordée et retirée ; la fiche.
  await menu.getByRole("button", { name: "Impayés" }).click();
  await page.locator(".impaye-ligne").first().waitFor();
  const nbImpayes = await page.locator(".impaye-ligne").count();
  const carteRetard = (await page.locator(".carte-filtre", { hasText: "En retard" }).locator(".carte-filtre-nombre").innerText()).trim();
  assert.equal(String(nbImpayes), carteRetard, "une ligne par élève en retard");
  const premier = page.locator(".impaye-ligne").first();
  await premier.locator(".pastille", { hasText: "Bulletin retenu" }).waitFor();
  assert.match(await premier.locator(".impaye-somme").innerText(), /GNF en retard/);
  await premier.getByRole("button", { name: "Écrire au tuteur" }).click();
  assert.match(await page.locator("#message-tuteur").inputValue(), /retard de paiement de [0-9 \u00a0]+GNF/);
  await page.getByRole("button", { name: "Envoyer" }).click();
  const faitImpaye = page.locator(".bandeau-fait", { hasText: "Message déposé pour 1 tuteur" });
  await faitImpaye.waitFor();
  await faitVisible("les impayés");
  await faitImpaye.getByRole("button", { name: "Fermer ce message" }).click();
  assert.equal(await page.locator(".bandeau-fait").count(), 0, "le message se ferme");
  await premier.getByRole("button", { name: "Accorder une dérogation" }).click();
  await page.getByRole("button", { name: "Accorder", exact: true }).click();
  await page.locator(".panneau-impaye .refus").waitFor();
  await page.locator("#motif-derogation").fill("Promesse de paiement du père");
  await page.getByRole("button", { name: "Accorder", exact: true }).click();
  await page.locator(".bandeau-fait", { hasText: "Dérogation accordée" }).waitFor();
  await page.locator(".impaye-derogation", { hasText: "Promesse de paiement du père" }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  etape(`impayés : ${nbImpayes} en retard, message au tuteur, dérogation accordée`);
  await page.evaluate(() => document.querySelector(".contenu")?.scrollTo(0, 0) ?? window.scrollTo(0, 0));
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("25-impayes");
  await page.locator(".impaye-derogation").getByRole("button", { name: "Retirer" }).click();
  await page.locator(".bandeau-fait", { hasText: "Dérogation retirée" }).waitFor();
  await page.locator(".impaye-ligne").first().getByRole("button", { name: "Fiche" }).click();
  await page.locator(".fiche-grille").waitFor();
  etape("impayés : dérogation retirée, fiche de l'élève ouverte");

  // 14. « Frais d'un élève » (D-070), depuis la fiche : réduction (motif exigé), échéancier
  //     ajusté (deux échéances au lieu de trois), cantine ajoutée puis annulée.
  await page.getByRole("button", { name: "Frais de l'élève" }).click();
  const scol = page.locator("article.frais-carte", { hasText: "Scolarité" });
  await scol.locator(".jauge", { hasText: "Rien de versé" }).waitFor();
  await scol.waitFor();
  await scol.getByRole("button", { name: "Accorder une réduction" }).click();
  await page.getByRole("button", { name: "Accorder", exact: true }).click();
  await scol.locator(".panneau-frais .refus").waitFor();
  await page.locator("#motif-frais").fill("Deux enfants dans l'école");
  await page.getByRole("button", { name: "Accorder", exact: true }).click();
  await scol.locator(".frais-reduction", { hasText: "Fratrie 10 %" }).waitFor();
  await page.locator(".bandeau-fait", { hasText: "Réduction accordée" }).waitFor();
  await scol.getByRole("button", { name: "Ajuster l'échéancier" }).click();
  const montants = scol.locator(".ligne-echeance input[aria-label='Montant en GNF']");
  assert.equal(await montants.count(), 3, "trois échéances copiées du tarif");
  const m2 = Number(await montants.nth(1).inputValue());
  const m3 = Number(await montants.nth(2).inputValue());
  await montants.nth(1).fill(String(m2 + m3));
  await scol.getByRole("button", { name: "Retirer cette échéance" }).nth(2).click();
  await page.getByRole("button", { name: "Enregistrer l'échéancier" }).click();
  await page.locator(".bandeau-fait", { hasText: "Échéancier ajusté : 2 échéances." }).waitFor();
  assert.equal(await scol.locator(".echeances-frais li").count(), 2);
  await page.locator(".ajout-frais select").selectOption("CANTINE");
  await page.getByRole("button", { name: "Ajouter", exact: true }).click();
  const cantine = page.locator("article.frais-carte", { hasText: "Cantine" });
  await cantine.waitFor();
  await cantine.getByRole("button", { name: "Annuler ce frais" }).click();
  await page.locator("#motif-frais").fill("Mange à la maison");
  await page.getByRole("button", { name: "Annuler le frais" }).click();
  await page.locator("article.frais-annule", { hasText: "Annulé : Mange à la maison" }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  etape("frais : réduction accordée, échéancier en deux fois, cantine ajoutée puis annulée");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("26-frais-eleve");

  // 15. « Absences à suivre » (D-071) : l'absente et le retard de l'appel du jour ; justifier
  //     sans motif est refusé, puis accepté avec motif et pièce ; écrire au tuteur du retard.
  await menu.getByRole("button", { name: "Appel" }).click();
  await menu.getByRole("button", { name: "Absences à suivre" }).click();
  await page.locator(".suivi-ligne").first().waitFor();
  const aTraiter = (await page.locator(".carte-filtre", { hasText: "À traiter" }).locator(".carte-filtre-nombre").innerText()).trim();
  assert.equal(String(await page.locator(".suivi-ligne").count()), aTraiter, "une ligne par absence à traiter");
  const abs = page.locator(".suivi-ligne", { has: page.locator(".suivi-quoi", { hasText: /^Absence$/ }) }).first();
  await abs.locator(".suivi-delai", { hasText: "pour justifier" }).waitFor();
  await abs.getByRole("button", { name: "Justifier" }).click();
  await page.locator(".panneau-suivi button.principal").click();
  await page.locator(".panneau-suivi .refus").waitFor();
  await page.locator("#motif-absence").selectOption("MALADIE");
  await page.locator("#piece-absence").selectOption("certificat_medical");
  await page.locator(".panneau-suivi button.principal").click();
  await page.locator(".bandeau-fait", { hasText: "Absence justifiée." }).waitFor();
  const retard = page.locator(".suivi-ligne", { has: page.locator(".suivi-quoi", { hasText: "Retard" }) }).first();
  await retard.getByRole("button", { name: "Écrire au tuteur" }).click();
  assert.match(await page.locator("#message-absence").inputValue(), /en retard le /);
  await page.locator(".panneau-suivi button.principal").click();
  await page.locator(".bandeau-fait", { hasText: "Message déposé" }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  etape("absences : justification refusée sans motif puis acceptée, message au tuteur du retard");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("27-absences-a-suivre");
  await page.locator(".carte-filtre", { hasText: "Décidées" }).click();
  await page.locator(".suivi-ligne .pastille", { hasText: "Justifiée" }).waitFor();
  await capture("28-absences-decidees");

  // 16. « Écrire aux parents » (D-072) : une classe, un modèle, l'aperçu rempli ; un champ
  //     individuel dans un message collectif est refusé ; envoyer, puis annuler.
  await menu.getByRole("button", { name: "Messages" }).click();
  await menu.getByRole("button", { name: "Écrire aux parents" }).click();
  await page.locator(".ecrire-form").waitFor();
  await page.getByRole("radio", { name: "Une classe" }).click();
  await page.locator("#modele-message").selectOption({ label: "Réunion des parents" });
  await page.getByRole("button", { name: "Voir l'aperçu" }).click();
  await page.locator(".ecrire-bulle", { hasText: "Les parents de la CM2 A" }).waitFor();
  assert.match(await page.locator(".ecrire-apercu").innerText(), /tuteurs? le recevr/);
  await page.locator(".ecrire-champ", { hasText: "Classe" }).waitFor();
  assert.equal(await page.locator(".ecrire-champ", { hasText: "Prénom de l'élève" }).count(), 0, "pas de champ individuel pour une classe");
  await page.locator("#texte-message").fill("Bonjour, {prenom_eleve} est attendu.");
  await page.getByRole("button", { name: "Voir l'aperçu" }).click();
  await page.locator(".ecrire-form .refus").waitFor();
  await page.locator("#modele-message").selectOption("");
  await page.locator("#modele-message").selectOption({ label: "Réunion des parents" });
  await page.getByRole("button", { name: "Voir l'aperçu" }).click();
  await page.locator(".ecrire-bulle").waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("29-ecrire-apercu");
  await page.getByRole("button", { name: "Envoyer" }).click();
  await page.locator(".bandeau-fait", { hasText: /Message déposé pour [0-9]+ tuteurs?\./ }).waitFor();
  await page.locator(".ecrire-derniers li", { hasText: "Réunion des parents" }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("30-ecrire-envoye");
  await page.locator(".ecrire-derniers li", { hasText: "Réunion des parents" }).getByRole("button", { name: "Annuler" }).click();
  await page.locator(".bandeau-fait", { hasText: "Message annulé" }).waitFor();
  etape("message : aperçu rempli, champ individuel refusé, envoyé puis annulé");

  // 17. « Incidents » (D-073) : prendre les types proposés ; signaler une bagarre avec un
  //     auteur et une victime ; le message au tuteur ne dit ni les faits ni les autres élèves
  //     (D120) ; marquer traité.
  await menu.getByRole("button", { name: "Conduite" }).click();
  await menu.getByRole("button", { name: "Incidents" }).click();
  await page.getByRole("button", { name: "Prendre la liste proposée" }).click();
  await page.locator(".bandeau-fait", { hasText: "types de faute pris" }).waitFor();
  await page.getByRole("button", { name: "Signaler un incident" }).click();
  await page.locator("#type-incident").selectOption("BAGARRE");
  await page.locator("#heure-incident").fill("10:15");
  await page.locator("#lieu-incident").fill("Cour de récréation");
  await page.locator("#texte-incident").fill("Bousculade pendant la récréation ; une élève est tombée.");
  await page.locator("#eleve-incident").fill("bah");
  await page.locator(".ecrire-trouves button").first().click();
  await page.getByRole("radio", { name: "Victime" }).click();
  await page.locator("#eleve-incident").fill("diallo");
  await page.locator(".ecrire-trouves button").first().click();
  await page.locator(".incident-choisis li").nth(1).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("31-incident-signaler");
  await page.locator(".incident-form button.principal").click();
  await page.locator(".bandeau-fait", { hasText: "Incident signalé avec 2 élèves." }).waitFor();
  const ligne = page.locator(".incident-ligne", { hasText: "Bagarre" });
  const auteur = ligne.locator(".incident-implique", { has: page.locator(".incident-role.auteur") });
  await auteur.getByRole("button", { name: "Écrire" }).click();
  const mot = await page.locator("#message-incident").inputValue();
  assert.match(mot, /à un incident à l'école le .*\(bagarre\)/);
  assert.doesNotMatch(mot, /Bousculade|DIALLO/, "ni les faits ni les autres élèves");
  await page.locator(".panneau-suivi button.principal").click();
  await page.locator(".bandeau-fait", { hasText: "Message déposé" }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("32-incidents");
  await ligne.getByRole("button", { name: "Marquer traité" }).click();
  await page.locator(".bandeau-fait", { hasText: "Incident marqué traité." }).waitFor();
  await page.locator(".carte-filtre", { hasText: "Traités" }).click();
  await page.locator(".incident-ligne .pastille", { hasText: "Traité" }).waitFor();
  etape("incidents : types pris, bagarre signalée, message sans les faits, traité");

  // 18. « Sanctions » (D-074) : une exclusion qui commence plus tard, le tuteur reste à
  //     informer (D117) ; noter l'information ; annuler avec un motif (D123).
  await menu.getByRole("button", { name: "Sanctions" }).click();
  await page.getByRole("button", { name: "Prononcer une sanction" }).click();
  await page.locator("#eleve-sanction").fill("camara");
  await page.locator(".ecrire-trouves button").first().click();
  await page.locator("#type-sanction").selectOption("EXCL_3J");
  const lundi = new Date();
  lundi.setDate(lundi.getDate() + 14);
  while (lundi.getDay() !== 1) lundi.setDate(lundi.getDate() + 1);
  const mardi = new Date(lundi);
  mardi.setDate(mardi.getDate() + 1);
  const iso = (d) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  await page.locator("#debut-sanction").fill(iso(lundi));
  await page.locator("#fin-sanction").fill(iso(mardi));
  await page.locator("#motif-sanction").fill("Bagarre répétée dans la cour malgré deux avertissements.");
  await page.locator(".sanction-aide", { hasText: "La famille la verra" }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("33-sanction-prononcer");
  await page.locator(".incident-form button.principal").click();
  await page.locator(".bandeau-fait", { hasText: "Le tuteur reste à informer avant le début." }).waitFor();
  const excl = page.locator(".sanction-ligne", { hasText: "Exclusion de 3 jours" });
  await excl.locator(".sanction-tuteur.a-informer").waitFor();
  await excl.getByRole("button", { name: "Tuteur informé" }).click();
  await page.locator("#moyen-ligne").selectOption("convocation");
  await page.locator(".panneau-suivi button.principal").click();
  await page.locator(".bandeau-fait", { hasText: "Tuteur informé le" }).waitFor();
  await excl.locator(".sanction-tuteur:not(.a-informer)").waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("34-sanctions");
  await excl.getByRole("button", { name: "Annuler" }).click();
  await page.locator(".panneau-suivi button.principal").click();
  await page.locator(".panneau-suivi .refus").waitFor();
  await page.locator("#texte-ligne").fill("Erreur d'élève");
  await page.locator(".panneau-suivi button.principal").click();
  await page.locator(".bandeau-fait", { hasText: "Sanction annulée" }).waitFor();
  await page.locator(".sanction-annulation", { hasText: "Erreur d'élève" }).waitFor();
  etape("sanctions : exclusion à venir, tuteur informé, annulée avec motif (sans motif refusé)");

  // 19. « Conseils de discipline » (D-075) : un conseil tenu (tuteur convoqué la veille,
  //     élève entendu, avis), qui propose un blâme ; « Prononcer » ouvre « Sanctions » avec
  //     l'élève ; le conseil passe en « Suivis ».
  await menu.getByRole("button", { name: "Conseils de discipline" }).click();
  await page.getByRole("button", { name: "Noter un conseil" }).click();
  await page.locator("#eleve-conseil").fill("diallo");
  await page.locator(".ecrire-trouves button").first().click();
  await page.locator("#membres-conseil").fill("Directeur, censeur, titulaire de la classe");
  await page.locator("#avis-conseil").fill("Insolences répétées envers les enseignants ; l'élève reconnaît les faits.");
  await page.locator("#propose-conseil").selectOption("BLAME");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("35-conseil-noter");
  await page.locator(".incident-form button.principal").click();
  await page.locator(".bandeau-fait", { hasText: "Conseil noté." }).waitFor();
  const cons = page.locator(".conseil-ligne", { hasText: "Sanction proposée : Blâme" });
  await cons.locator(".pastille", { hasText: "Pas encore prononcée." }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("36-conseils");
  await cons.getByRole("button", { name: "Prononcer" }).click();
  await page.locator(".incident-form .ecrire-eleve", { hasText: "DIALLO" }).waitFor();
  await page.locator("#type-sanction").selectOption("BLAME");
  await page.locator("#conseil-sanction option", { hasText: "Conseil du" }).first().waitFor({ state: "attached" });
  await page.locator("#motif-sanction").fill("Blâme proposé par le conseil de discipline.");
  await page.getByText("Le tuteur est déjà informé").click();
  await page.locator(".incident-form button.principal").click();
  await page.locator(".bandeau-fait", { hasText: "prononcée pour" }).waitFor();
  await menu.getByRole("button", { name: "Conseils de discipline" }).click();
  await page.locator(".carte-filtre", { hasText: "Suivis" }).click();
  await page.locator(".conseil-ligne .pastille", { hasText: "Prononcée : Blâme" }).waitFor();
  etape("conseils : conseil noté, blâme proposé, prononcé depuis Sanctions, suivi");

  // 20. « Notes de conduite » (D-076) : activée (facultative, D118), une note hors barème
  //     refusée sans bloquer l'autre, puis corrigée ; le rappel aide, il ne note pas.
  await menu.getByRole("button", { name: "Notes de conduite" }).click();
  await page.getByRole("button", { name: "Activer la note de conduite" }).click();
  await page.locator(".bandeau-fait", { hasText: "Note de conduite activée" }).waitFor();
  const note = (nom) => page.locator(".conduite-ligne", { hasText: nom }).locator(".note input");
  await note("CAMARA").fill("25");
  await note("DIALLO").fill("16");
  await page.locator(".conduite-ligne", { hasText: "DIALLO" }).locator(".conduite-appreciation input").fill("Doit se reprendre après le blâme.");
  await page.getByRole("button", { name: "Enregistrer (2)" }).click();
  await page.locator(".bandeau-fait", { hasText: "Note de conduite enregistrée pour 1 élève." }).waitFor();
  await page.locator(".conduite-refus", { hasText: "CAMARA" }).waitFor();
  assert.equal(await note("CAMARA").inputValue(), "25", "la ligne refusée reste tapée");
  assert.equal(await note("DIALLO").inputValue(), "16");
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("37-conduite");
  await note("CAMARA").fill("14");
  await page.getByRole("button", { name: "Enregistrer (1)" }).click();
  await page.locator(".bandeau-fait", { hasText: "Note de conduite enregistrée pour 1 élève." }).waitFor();
  await page.locator(".conduite-refus").waitFor({ state: "detached" });
  etape("conduite : activée, hors barème refusé sans bloquer l'autre, corrigé");

  // 21. « Voir l'emploi du temps » (D-077) : la semaine prochaine de CM2 A, avec le français
  //     annulé ce lundi-là (D-050) ; puis la semaine de l'enseignant Touré.
  await menu.getByRole("button", { name: "Emploi du temps" }).click();
  await menu.getByRole("button", { name: "Voir l'emploi du temps" }).click();
  await page.locator(".edt-grille").waitFor();
  await page.getByRole("button", { name: "Semaine suivante" }).click();
  const annule = page.locator(".edt-seance", { hasText: "Français" });
  await annule.locator(".pastille", { hasText: "Annulée" }).waitFor();
  await annule.locator("small", { hasText: "Motif : Formation des enseignants" }).waitFor();
  await page.locator(".edt-seance", { hasText: "Mathématiques" }).first().waitFor();
  const bord = (matiere) => page.locator(".edt-seance", { hasText: matiere }).first().evaluate((x) => getComputedStyle(x).borderLeftColor);
  assert.equal(await bord("Mathématiques"), "rgb(59, 130, 246)", "les maths ont leur couleur");
  await page.locator(".edt-infos", { hasText: "1 changement cette semaine" }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("38-emploi-du-temps");
  await page.getByRole("button", { name: "Un enseignant" }).click();
  await page.locator("#cible-edt").selectOption({ label: "Touré Fanta" });
  // Touré enseigne le français (Sylla, les maths) : c'est bien sa semaine.
  await page.locator(".edt-seance", { hasText: "Français" }).locator(".edt-detail", { hasText: "CM2 A" }).waitFor();
  assert.equal(await page.locator(".edt-seance", { hasText: "Mathématiques" }).count(), 0, "pas les maths de Sylla");
  etape("emploi du temps : semaine datée, séance annulée avec son motif, vue d'un enseignant");

  // 22. « Changements du jour » (D-078) : lundi prochain, Sylla est absent le matin ; ses deux
  //     séances sont à décider. Le moteur propose Touré, libre à 8 h ; on le choisit.
  const lundiProchain = new Date();
  lundiProchain.setUTCDate(lundiProchain.getUTCDate() + 1);
  while (lundiProchain.getUTCDay() !== 1) lundiProchain.setUTCDate(lundiProchain.getUTCDate() + 1);
  await menu.getByRole("button", { name: "Changements du jour" }).click();
  await page.locator(".changements-date input").waitFor();
  await page.locator(".changements-date input").fill(lundiProchain.toISOString().slice(0, 10));
  const aDecider = page.locator(".carte-filtre", { hasText: "À décider" });
  await aDecider.locator(".carte-filtre-nombre", { hasText: "2" }).waitFor();
  const maths = page.locator(".changement-ligne", { hasText: "Mathématiques · CM2 A" });
  await maths.locator(".pastille.alerte", { hasText: "Sylla Fanta est absent(e) ce matin : à décider" }).waitFor();
  await maths.getByRole("button", { name: "Décider" }).click();
  const toure = maths.locator(".changement-remplacant", { hasText: "Touré Fanta" });
  await toure.waitFor();
  assert.match(await toure.innerText(), /Enseigne déjà en CM2 A/);
  assert.equal(await maths.locator(".changement-remplacant", { hasText: "Sylla" }).count(), 0, "l'absent n'est pas proposé");
  await maths.locator("#motif-changement").fill("Enseignant absent");
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("39-changements-du-jour");
  await maths.getByRole("button", { name: "Valider le changement" }).click();
  await page.locator(".bandeau-fait", { hasText: "Remplaçant noté" }).waitFor();
  await page
    .locator(".changement-ligne", { hasText: "Mathématiques · CM2 A" })
    .locator(".pastille", { hasText: "Remplacée : Touré Fanta remplace Sylla Fanta" })
    .waitFor();
  await aDecider.locator(".carte-filtre-nombre", { hasText: "1" }).waitFor();
  await capture("40-changement-fait");
  etape("changements du jour : séances à décider, remplaçant proposé, remplacement noté");

  // 23. « Construire l'emploi du temps », étape 1 (D-079) : la semaine publiée est figée ; une
  //     heure de plus le samedi ; un brouillon repris de la publiée ; placer, un conflit dit en
  //     clair, retirer, puis générer le reste.
  await menu.getByRole("button", { name: "Construire l'emploi du temps" }).click();
  await page.locator(".info-suivi", { hasText: "elle ne change plus" }).waitFor();
  assert.equal(await page.locator(".construire-libre").count(), 0, "rien à placer dans une semaine publiée");
  await page.locator(".construire-etape", { hasText: "Horaires" }).click();
  await page.getByRole("button", { name: "Samedi 08:00 – 09:00" }).click();
  await page.locator(".bandeau-fait", { hasText: "Heure ajoutée" }).waitFor();
  assert.equal(await page.getByRole("button", { name: "Samedi 08:00 – 09:00" }).getAttribute("aria-pressed"), "true");
  // CM2 B a sa récréation plus tôt (D-080) : même journée, sauf la pause.
  await page.getByRole("button", { name: "Autres horaires" }).click();
  await page.locator("#journee-debut").waitFor();
  assert.equal(await page.locator("#journee-debut").inputValue(), "08:00", "la journée de l'école sert de départ");
  await page.getByRole("button", { name: "Classes", exact: true }).click();
  await page.getByRole("button", { name: "CM2 B", exact: true }).click();
  await page.getByLabel("Pause 1", { exact: true }).selectOption("1");
  // Une deuxième pause (D-081), proposée à une place libre ; ici on la retire.
  await page.getByRole("button", { name: "Ajouter une pause" }).click();
  assert.equal(await page.getByLabel("Pause 2", { exact: true }).inputValue(), "2");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("41-construire-autres-horaires");
  await page.getByRole("button", { name: "Enlever la pause 2" }).click();
  await page.getByRole("button", { name: "Créer les horaires" }).click();
  await page.locator(".construire-regler", { hasText: "La semaine publiée garde ses anciennes heures" }).waitFor();
  await page.locator(".construire-suivi", { hasText: "CM2 B" }).waitFor();
  await page.locator(".construire-heure.pause", { hasText: "09:00 – 09:15" }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("42-construire-horaires");
  // Qui enseigne : CM2 A confiée à Touré, déjà en français ; les maths restent à Sylla.
  await page.locator(".construire-etape", { hasText: "Enseignants" }).click();
  await page.locator(".construire-organisation", { hasText: "Un enseignant par matière" }).waitFor();
  await page.getByRole("button", { name: "Confier à un maître" }).click();
  const choixMaitre = page.locator("#maitre");
  await choixMaitre.selectOption({ index: await choixMaitre.locator("option").evaluateAll((o) => o.findIndex((x) => x.textContent.startsWith("Sylla"))) });
  await page.locator(".construire-prevenir", { hasText: "déjà des cours en CM2 B" }).waitFor();
  await page.getByRole("button", { name: "Confier quand même" }).waitFor();
  await choixMaitre.selectOption({ index: await choixMaitre.locator("option").evaluateAll((o) => o.findIndex((x) => x.textContent.startsWith("Touré"))) });
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("45-construire-maitre");
  await page.getByRole("button", { name: "Confier la classe" }).click();
  await page.locator(".construire-organisation", { hasText: "Maître : Touré" }).waitFor();
  await page.locator(".construire-cours", { hasText: "Mathématiques" }).locator(".pastille", { hasText: "Spécialiste" }).waitFor();
  await page.locator(".construire-cours", { hasText: "Français" }).locator(".pastille", { hasText: "Maître" }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("46-construire-enseignants");
  await page.locator(".construire-etape", { hasText: "Semaine type" }).click();
  await page.getByRole("button", { name: "Nouvelle", exact: true }).click();
  await page.locator("#version-motif").fill("Un cours de plus le samedi");
  await page.getByRole("button", { name: "Créer le brouillon" }).click();
  await page.locator(".bandeau-fait", { hasText: "3 séances reprises" }).waitFor();
  const mathsAPlacer = page.locator(".construire-matiere", { hasText: "Mathématiques" });
  await mathsAPlacer.click();
  await page.getByRole("button", { name: "Placer Lundi 10:15 – 11:15" }).click();
  await page.locator(".construire-regler", { hasText: "Sylla Fanta est attendu(e) en CM2 A et en CM2 B" }).waitFor();
  await mathsAPlacer.locator(".construire-reste", { hasText: "reste 2 h" }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  await page.evaluate(() => window.scrollTo(0, document.body.scrollHeight));
  await capture("43-construire-conflit");
  // Déplacer la séance gênée à mardi 8 h : le conflit disparaît.
  await page.locator(".construire-seance.alerte").click();
  await page.locator(".construire-palette").getByRole("button", { name: "Déplacer" }).click();
  await page.getByRole("button", { name: "Placer Mardi 08:00 – 09:00" }).click();
  await page.locator(".bandeau-fait", { hasText: "Séance déplacée" }).waitFor();
  assert.equal(await page.locator(".construire-conflits").count(), 0, "plus de conflit");
  await page.getByRole("button", { name: "Générer", exact: true }).click();
  await page.locator(".construire-confirmer", { hasText: "4 séances fixées restent en place" }).waitFor();
  await page.getByRole("button", { name: "Générer la semaine" }).click();
  await page.locator(".bandeau-fait", { hasText: "8 séances placées" }).waitFor();
  await mathsAPlacer.locator(".pastille.bon", { hasText: "complet" }).waitFor();
  await page.evaluate(() => window.scrollTo(0, document.body.scrollHeight));
  await capture("44-construire-genere");
  etape("construire l'emploi du temps : horaires, brouillon, conflit en clair, déplacement, génération");

  // 24. « Publication » (D-081) : montrer la semaine, l'enseignant donne son avis, la direction
  //     répond puis publie ; la semaine publiée ne change plus.
  const entrer = async (qui) => {
    await deconnecter();
    await page.getByRole("heading", { name: "Connexion" }).waitFor();
    await page.getByLabel("Identifiant").fill(qui);
    await page.getByLabel("Mot de passe").fill(motDePasse);
    await page.getByRole("button", { name: "Entrer" }).click();
    await menu.waitFor();
  };
  await page.locator(".construire-etape", { hasText: "Publication" }).click();
  await page.locator(".publier-controles .attention", { hasText: "Les enseignants ne l'ont pas encore vue" }).waitFor();
  await page.locator(".publier-controles .bon", { hasText: "Aucun conflit" }).waitFor();
  await page.locator(".publier-note", { hasText: "Touré Fanta" }).waitFor();
  await page.getByRole("button", { name: "Montrer aux enseignants" }).click();
  await page.locator(".bandeau-fait", { hasText: "les enseignants voient cette semaine" }).waitFor();
  await page.locator(".construire-etape.actif", { hasText: "En consultation" }).waitFor();
  await entrer("622000555");
  await page.getByText("Une nouvelle semaine est proposée").waitFor();
  await capture("47-enseignant-prevenu");
  await menu.getByRole("button", { name: "Emploi du temps" }).click();
  await menu.getByRole("button", { name: "Voir l'emploi du temps" }).click();
  await page.locator(".edt-proposee").getByRole("button", { name: "Regarder" }).click();
  await page.locator(".bandeau", { hasText: "Semaine proposée" }).waitFor();
  assert.ok((await page.locator(".edt-seance").count()) > 3, "ses cours de la semaine proposée");
  await page.locator("#avis-edt").fill("Le samedi matin, j'enseigne dans une autre école.");
  await page.getByRole("button", { name: "Envoyer l'avis" }).click();
  await page.locator(".bandeau-fait", { hasText: "Avis envoyé" }).waitFor();
  await page.locator(".publier-avis .pastille", { hasText: "Sans réponse" }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("48-semaine-proposee");
  await page.evaluate(() => window.scrollTo(0, document.body.scrollHeight));
  assert.ok((await page.locator(".bandeau-fait").boundingBox()).y < 200, "« Avis envoyé » reste visible en bas");
  await capture("49-avis-donne");
  await entrer(identifiant);
  await page.getByText("1 avis à lire sur l'emploi du temps").waitFor();
  await menu.getByRole("button", { name: "Emploi du temps" }).click();
  await menu.getByRole("button", { name: "Construire l'emploi du temps" }).click();
  await page.locator(".construire-etape", { hasText: "1 avis à lire" }).click();
  await page.getByRole("button", { name: "Répondre" }).click();
  await page.locator("#reponse-avis").fill("Vos cours du samedi passent au jeudi.");
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("50-publication-avis");
  await page.getByRole("button", { name: "Pris en compte" }).click();
  await page.locator(".bandeau-fait", { hasText: "Réponse notée" }).waitFor();
  await page.getByRole("button", { name: "Nom et date" }).click();
  await page.locator("#fiche-nom").fill("Semaine de janvier");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("51-publication-nom-et-date");
  await page.getByRole("button", { name: "Enregistrer" }).click();
  await page.locator(".bandeau-fait", { hasText: "C'est noté" }).waitFor();
  await page.getByRole("button", { name: "Publier", exact: true }).click();
  await page.locator(".publier-confirmer li", { hasText: "« Semaine type » s'arrêtera le dimanche" }).waitFor();
  await page.locator(".publier-confirmer li", { hasText: "2 changements du jour ne vaudront plus" }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("52-publication-confirmer");
  await page.getByRole("button", { name: "Publier la semaine" }).click();
  await page.locator(".bandeau-fait", { hasText: "Semaine publiée" }).waitFor();
  assert.equal(await page.getByRole("button", { name: "Publier", exact: true }).count(), 0, "publiée : plus rien à faire");
  await page.locator(".publier-reponse", { hasText: "passent au jeudi" }).waitFor();
  await capture("53-publiee");
  etape("publication : montrée aux enseignants, avis donné puis répondu, nom changé, publiée");

  // 25. « Indisponibilités » (D-082) : l'enseignant note les siennes, la direction est prévenue
  //     et ouvre le jour à régler ; puis elle en note une pour un autre, et la retire.
  await entrer("622000555");
  await menu.getByRole("button", { name: "Emploi du temps" }).click();
  await menu.getByRole("button", { name: "Indisponibilités" }).click();
  await page.locator(".vide-liste", { hasText: "Rien de noté" }).waitFor();
  assert.equal(await page.locator(".carte-filtre").count(), 0, "l'enseignant n'a que les siennes");
  await page.getByRole("button", { name: "Noter une indisponibilité" }).click();
  assert.equal(await page.locator("#indispo-qui").count(), 0, "pour lui-même seulement");
  assert.ok(await page.getByRole("button", { name: "Enregistrer" }).isDisabled(), "au moins un jour");
  await page.getByRole("button", { name: "Mardi", exact: true }).click();
  await page.getByRole("button", { name: "À certaines heures" }).click();
  await page.locator("#indispo-debut").fill("08:00");
  await page.locator("#indispo-fin").fill("09:00");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("54-indisponibilite-noter");
  await page.getByRole("button", { name: "Enregistrer" }).click();
  await page.locator(".indispo-savoir", { hasText: "la direction le voit" }).waitFor();
  await page.locator(".indispo-ligne", { hasText: "Mardi" }).filter({ hasText: "08:00 – 09:00" }).waitFor();
  assert.equal(await page.getByRole("button", { name: "Régler ce jour" }).count(), 0, "régler revient à la direction");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("55-indisponibilite-enseignant");
  await entrer(identifiant);
  await page.locator(".carte", { hasText: "Enseignants indisponibles" }).click();
  await page.locator(".carte-filtre.actif", { hasText: "À régler" }).waitFor();
  await page.locator(".indispo-genes", { hasText: "Mathématiques · CM2" }).first().waitFor();
  await page.getByRole("button", { name: "Noter une indisponibilité" }).click();
  await page.locator("#indispo-qui").selectOption({ label: "Touré Fanta" });
  await page.getByRole("button", { name: "Jeudi", exact: true }).click();
  await page.getByRole("button", { name: "L'après-midi", exact: true }).click();
  await page.getByRole("button", { name: "Entre deux dates" }).click();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("56-indisponibilite-direction-noter");
  await page.getByRole("button", { name: "Enregistrer" }).click();
  const deToure = page.locator(".indispo-blocs > li", { hasText: "Touré Fanta" });
  await deToure.locator(".indispo-ligne", { hasText: "l'après-midi" }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("57-indisponibilites-direction");
  await deToure.getByRole("button", { name: "Retirer" }).click();
  await deToure.getByRole("button", { name: "Oui, retirer" }).click();
  await page.locator(".bandeau-fait", { hasText: "Indisponibilité retirée" }).waitFor();
  await page.getByRole("button", { name: "Régler ce jour" }).click();
  await page.locator(".changement-ligne .pastille.alerte", { hasText: "Sylla Fanta est indisponible ce matin" }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("58-indisponible-a-decider");
  etape("indisponibilités : notée par l'enseignant, direction prévenue, jour à régler ouvert, retirée");

  // 26. « Absences des enseignants » (D-083) : Sylla absent deux jours de suite avec un motif ;
  //     le cours à régler s'ouvre à sa date ; le motif est justifié, un retard noté puis retiré ;
  //     l'enseignant lit les siennes, sans rien pouvoir changer.
  const apresLundi = (n) => {
    const d = new Date(lundiProchain);
    d.setUTCDate(d.getUTCDate() + n);
    return d.toISOString().slice(0, 10);
  };
  await menu.getByRole("button", { name: "Appel", exact: true }).click();
  await menu.getByRole("button", { name: "Absences des enseignants" }).click();
  await page.locator(".carte-filtre", { hasText: "À venir" }).waitFor();
  await page.getByRole("button", { name: "Signaler une absence" }).click();
  assert.notEqual(await page.locator("#absent-du").inputValue(), "", "un jour est proposé");
  await page.locator("#absent-qui").selectOption({ label: "Sylla Fanta" });
  await page.locator("#absent-du").fill(apresLundi(1));
  await page.getByRole("button", { name: "Plusieurs jours" }).click();
  await page.locator("#absent-au").fill(apresLundi(2));
  await page.locator("#absent-motif").selectOption({ label: "Maladie" });
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("59-absence-signaler");
  await page.getByRole("button", { name: "Enregistrer" }).click();
  await page.locator(".absent-savoir", { hasText: "sans enseignant" }).waitFor();
  const deuxJours = page.locator(".absent-ligne", { hasText: "toute la journée (2 jours)" });
  await deuxJours.locator(".absent-cours.a-regler", { hasText: "cours à régler" }).waitFor();
  await deuxJours.locator(".pastille", { hasText: "Motif à examiner" }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("60-absences-direction");
  await deuxJours.getByRole("button", { name: "Régler les cours" }).click();
  await page.locator(".changement-ligne .pastille.alerte", { hasText: "Sylla Fanta est absent(e) ce matin" }).first().waitFor();
  assert.equal(await page.locator(".changements-date input").inputValue(), apresLundi(1), "le bon jour s'ouvre");
  await menu.getByRole("button", { name: "Appel", exact: true }).click();
  await menu.getByRole("button", { name: "Absences des enseignants" }).click();
  await page.locator(".carte-filtre", { hasText: "À examiner" }).click();
  await deuxJours.getByRole("button", { name: "Justifier" }).click();
  assert.equal(await page.locator("#motif-decide").inputValue(), "MALADIE", "le motif donné est repris");
  await page.locator("#note-decide").fill("Certificat vu");
  await page.evaluate(() => window.scrollTo(0, 400));
  await capture("61-absence-justifier");
  await page.locator(".absent-panneau").getByRole("button", { name: "Justifier" }).click();
  await page.locator(".bandeau-fait", { hasText: "Absence justifiée" }).waitFor();
  await page.getByRole("button", { name: "Signaler une absence" }).click();
  await page.locator("#absent-qui").selectOption({ label: "Touré Fanta" });
  await page.getByRole("button", { name: "Retard", exact: true }).click();
  assert.ok(await page.getByRole("button", { name: "Enregistrer" }).isDisabled(), "les minutes manquent");
  await page.locator("#absent-minutes").fill("15");
  await page.getByRole("button", { name: "Enregistrer" }).click();
  const leRetard = page.locator(".absent-ligne", { hasText: "Retard de 15 minutes" });
  await leRetard.getByRole("button", { name: "Retirer" }).click();
  await leRetard.getByRole("button", { name: "Oui, retirer" }).click();
  await page.locator(".bandeau-fait", { hasText: "Absence retirée" }).waitFor();
  await page.getByPlaceholder("Chercher un enseignant").fill("sylla");
  await page.locator(".carte-filtre.actif", { hasText: "Toutes" }).waitFor();
  await deuxJours.locator(".pastille", { hasText: "Justifiée" }).waitFor();
  await deuxJours.getByRole("button", { name: "Retirer" }).click();
  await page.locator("#retour").fill(apresLundi(2));
  await page.getByRole("button", { name: "Retirer dès ce jour" }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("62-absences-recherche");
  await page.locator(".absent-panneau").getByRole("button", { name: "Annuler" }).click();
  await entrer("622000555");
  await menu.getByRole("button", { name: "Appel", exact: true }).click();
  await menu.getByRole("button", { name: "Absences des enseignants" }).click();
  await page.locator("h1", { hasText: "Mes absences" }).waitFor();
  await deuxJours.waitFor();
  assert.equal(await page.locator(".absent-actions").count(), 0, "l'enseignant ne change rien");
  await capture("63-mes-absences");
  etape("absences des enseignants : deux jours signalés, cours à régler ouverts, motif justifié, retard retiré");

  // 27. « Dispenses » (D-084) : l'élève noté « absent » plus haut est dispensé de cette matière,
  //     sa note passe en « dispensé », la dispense est écourtée ; elle ne se retire plus tant que
  //     la note s'appuie dessus. Le justificatif n'est jamais présumé.
  await entrer(identifiant);
  await menu.getByRole("button", { name: "Appel", exact: true }).click();
  await menu.getByRole("button", { name: "Dispenses" }).click();
  await page.locator(".vide-liste", { hasText: "Aucun élève n'est dispensé en ce moment" }).waitFor();
  await page.getByRole("button", { name: "Dispenser un élève" }).click();
  await page.locator("#eleve-dispense").fill(absentNote);
  await page.locator(".ecrire-trouves button", { hasText: absentNote }).first().click();
  const matieres = await page.locator("#matiere-dispense option:not([disabled])").allInnerTexts();
  const matiereNotee = matieres.find((m) => coursNote.includes(m));
  assert.ok(matiereNotee, `« ${coursNote} » parmi ${matieres}`);
  await page.locator("#matiere-dispense").selectOption({ label: matiereNotee });
  await page.locator("#dispense-du").fill(await page.locator("#dispense-du").getAttribute("min"));
  await page.getByRole("button", { name: "Fin de l'année" }).click();
  await page.locator("#dispense-motif").fill("Bras cassé");
  const accorderDispense = page.getByRole("button", { name: "Accorder la dispense" });
  assert.equal(await page.locator("#dispense-piece").inputValue(), "", "aucun justificatif présumé");
  assert.ok(await accorderDispense.isDisabled(), "le justificatif manque");
  await page.locator("#dispense-piece").selectOption({ label: "Certificat médical" });
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("64-dispenser-un-eleve");
  await accorderDispense.click();
  await page.locator(".bandeau-fait", { hasText: "Dispense accordée" }).waitFor();
  await page.locator(".carte-filtre.actif", { hasText: "Notes à revoir" }).waitFor();
  const laDispense = page.locator(".dispense-ligne", { hasText: absentNote });
  await laDispense.locator(".a-regler", { hasText: "Essai du bureau" }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("65-dispense-notes-a-revoir");
  await laDispense.getByRole("button", { name: "Passer en « dispensé »" }).click();
  await page.locator(".bandeau-fait", { hasText: "hors de la moyenne" }).waitFor();
  await page.locator(".carte-filtre", { hasText: "En cours" }).click();
  await laDispense.locator(".absent-quoi", { hasText: "« dispensé »" }).waitFor();
  await laDispense.getByRole("button", { name: "Retirer" }).click();
  await laDispense.getByRole("button", { name: "Oui, retirer" }).click();
  await laDispense.getByRole("alert").filter({ hasText: "s'appuient sur cette dispense" }).waitFor();
  await laDispense.getByRole("button", { name: "Annuler" }).click();
  // La liste se relit lentement pendant qu'on ouvre « Modifier » : le panneau reste (E-124).
  await page.route("**/bureau/dispenses", async (r) => {
    await new Promise((f) => setTimeout(f, 700));
    await r.continue();
  });
  const relue = page.waitForResponse("**/bureau/dispenses");
  await page.locator(".carte-filtre", { hasText: "En cours" }).click();
  await laDispense.getByRole("button", { name: "Modifier" }).click();
  await relue;
  await page.locator(".liste-suivi:not(.charge)").waitFor();
  await page.unroute("**/bureau/dispenses");
  assert.equal(await page.locator("#motif-modifie").count(), 1, "le panneau ouvert reste ouvert");
  await page.locator("#motif-modifie").fill("Bras cassé, plâtre jusqu'à lundi en huit");
  await page.locator("#fin-modifiee").fill(apresLundi(7));
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("66-dispense-modifier");
  await laDispense.getByRole("button", { name: "Enregistrer" }).click();
  await page.locator(".bandeau-fait", { hasText: "Dispense modifiée" }).waitFor();
  await laDispense.locator(".absent-quand", { hasText: "encore" }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("67-dispenses");
  etape(`dispenses : ${absentNote} dispensé(e) de ${matiereNotee}, note revue, retrait refusé, dates changées`);

  // 27 bis. « Postes et téléphones » (D-097) : un poste ajouté puis relié pour de vrai avec son code
  //     court dans un second navigateur ; un téléphone et son image à scanner ; des notes saisies
  //     dessus pendant qu'elles changent ici, à trancher ; renommer, retirer.
  await menu.getByRole("button", { name: "Réglages", exact: true }).click();
  await menu.getByRole("button", { name: "Postes et téléphones" }).click();
  const appareil = (nom) => page.locator(".personnel-ligne", { hasText: nom });
  const ajouterAppareil = async (sorte, nom) => {
    await page.getByRole("button", { name: "Ajouter un poste ou un téléphone" }).click();
    await page.locator("dialog.fenetre").getByRole("button", { name: sorte }).click();
    await page.locator("#appareil-nom").fill(nom);
    if (sorte === "Un poste") await capture("129-appareil-ajouter");
    await page.getByRole("button", { name: "Ajouter", exact: true }).click();
    await page.locator(".appareil-remise", { hasText: nom }).waitFor();
    return (await page.locator(".personnel-code").innerText()).trim();
  };
  await appareil("Poste de l'essai").locator(".pastille", { hasText: "Vous êtes ici" }).waitFor();
  const codeCaisse = await ajouterAppareil("Un poste", "Caisse");
  assert.match(codeCaisse, /^[A-Z2-9]{4} [A-Z2-9]{4}$/);
  await appareil("Caisse").locator(".pastille", { hasText: "À relier" }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("130-appareil-code-du-poste");
  const adresseMontree = page.locator(".appareil-adresse").innerText();
  const second = await (await navigateur.newContext({ viewport: { width: 1280, height: 800 }, locale: "fr-FR" })).newPage();
  await second.goto(url);
  const adresseDonnee = (await adresseMontree).trim();
  assert.match(adresseDonnee, /^\d+\.\d+\.\d+\.\d+:18090$/);
  assert.ok(!adresseDonnee.startsWith("127."), "une adresse que les autres postes peuvent joindre");
  await second.getByLabel("Adresse du serveur de l'école").fill(adresseDonnee);
  await second.getByLabel("Code du poste").fill(codeCaisse.toLowerCase());
  await second.getByRole("button", { name: "Relier le poste" }).click();
  await second.getByLabel("Identifiant").fill(identifiant);
  await second.getByLabel("Mot de passe").fill(motDePasse);
  await second.getByRole("button", { name: "Entrer" }).click();
  await second.locator("nav").first().waitFor();
  await page.locator(".bandeau-fait", { hasText: "« Caisse » est relié" }).waitFor({ timeout: 15000 });
  assert.equal(await page.locator(".appareil-remise").count(), 0, "le code servi n'est plus montré");
  assert.equal(await appareil("Caisse").locator(".pastille").count(), 0);
  etape("postes : « Caisse » ajoutée, reliée avec son code court dans un second navigateur, dit aussitôt");

  const codeTel = await ajouterAppareil("Un téléphone ou une tablette", "Téléphone de Sylla");
  await page.locator(".appareil-dessin path").waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("131-appareil-telephone");
  // Le téléphone : l'application n'existe pas encore, l'essai parle au serveur comme elle le fera.
  const tel = async (methode, chemin, corps, jeton) => {
    const r = await fetch(url + chemin, {
      method: methode,
      headers: { "Content-Type": "application/json", "X-Heure-Appareil": new Date().toISOString(), ...(jeton && { Authorization: `Bearer ${jeton}` }) },
      body: corps && JSON.stringify(corps),
    });
    return { statut: r.status, json: await r.json() };
  };
  const relie = await tel("POST", "/appareil/relier", { code: codeTel });
  assert.equal(relie.statut, 200, JSON.stringify(relie.json));
  assert.equal((await tel("POST", "/appareil/relier", { code: codeTel })).statut, 422, "un code ne sert qu'une fois");
  const session = await tel("POST", "/appareil/session", { cle: relie.json.cle, identifiant: "622000555", mot_de_passe: motDePasse });
  assert.equal(session.statut, 200, JSON.stringify(session.json));
  const { jeton } = session.json;
  // Il reçoit tout ce qui est à l'enseignant, lot par lot.
  const lignesRecues = [];
  let [depuis, perimetre] = [0, ""];
  for (;;) {
    const recu = (await tel("GET", `/appareil/tirage?depuis=${depuis}&perimetre=${perimetre}&limite=2000`, undefined, jeton)).json;
    lignesRecues.push(...recu.paquet.lignes);
    if (recu.paquet.jusqu_a === depuis) break;
    [depuis, perimetre] = [recu.paquet.jusqu_a, recu.perimetre];
  }
  const table = (nom) => lignesRecues.filter((l) => l.table === nom).map((l) => l.colonnes);
  const laMatiere = table("matiere").find((m) => m.libelle === "Mathématiques");
  const programmes = table("programme").filter((p) => p.matiere_id === laMatiere?.id).map((p) => p.id);
  const coursTel = table("attribution").find((c) => programmes.includes(c.programme_id));
  assert.ok(coursTel, "le cours de maths de l'enseignant est sur le téléphone");
  const inscrit = table("inscription").find((i) => i.classe_id === coursTel.classe_id);
  // Un devoir créé sur le téléphone ; la direction y met 12, depuis le poste « Caisse ».
  const devoir = crypto.randomUUID();
  const periodeTel = table("calendrier_periode").sort((a, b) => a.date_debut.localeCompare(b.date_debut))[0];
  const aujourdhui = new Date().toISOString().slice(0, 10);
  const jourDuDevoir = aujourdhui < periodeTel.date_debut || aujourdhui > periodeTel.date_fin ? periodeTel.date_debut : aujourdhui;
  const cree = await tel("POST", "/appareil/gestes", [{
    cle: crypto.randomUUID(),
    fait_le: new Date().toISOString(),
    nature: "creer_evaluation",
    evaluation: devoir,
    demande: { attribution: coursTel.id, type_evaluation: "DEVOIR", libelle: "Devoir sur les fractions", date: jourDuDevoir, note_sur: "20", compte_dans_moyenne: true },
  }], jeton);
  assert.equal(cree.json.accuses?.[0].statut, "applique", JSON.stringify(cree.json));
  const cleCaisse = await second.evaluate(() => JSON.parse(localStorage.getItem("pigment.poste")).cle);
  const direction = (await tel("POST", "/appareil/session", { cle: cleCaisse, identifiant, mot_de_passe: motDePasse })).json.jeton;
  const noterIci = async (statut, valeur, version) => {
    const r = await tel("POST", "/bureau/evaluation/saisir_notes", { evaluation: devoir, lignes: [{ inscription: inscrit.id, statut, valeur, version }] }, direction);
    assert.equal(r.statut, 200, JSON.stringify(r.json));
    return r.json;
  };
  await noterIci("notee", "12", null);
  const saisie = (evaluation, valeur) => ({
    cle: crypto.randomUUID(),
    fait_le: new Date().toISOString(),
    nature: "saisir_notes",
    evaluation,
    lignes: [{ inscription: inscrit.id, statut: "notee", valeur, version: null }],
  });
  const envoye = await tel("POST", "/appareil/gestes", [saisie(devoir, "15,5"), saisie(crypto.randomUUID(), "9")], jeton);
  const accuses = envoye.json.accuses;
  assert.deepEqual(accuses.map((a) => a.statut), ["conflit", "refuse"], JSON.stringify(accuses));
  await page.locator(".appareil-conflit", { hasText: "15,5" }).waitFor({ timeout: 15000 });
  await page.locator(".bandeau-fait", { hasText: "est relié" }).waitFor({ timeout: 15000 });
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("132-appareil-notes-a-trancher");
  await menu.getByRole("button", { name: "Aujourd'hui" }).click();
  await page.getByText("1 saisie à trancher").click();
  await page.getByRole("button", { name: "Garder celles d'ici" }).click();
  await page.getByRole("button", { name: "Oui, garder celles d'ici" }).click();
  await page.locator(".bandeau-fait", { hasText: "Les notes d'ici restent." }).waitFor();
  assert.equal(await page.locator(".appareil-conflit").count(), 0);
  await page.locator(".appareil-refusees summary").click();
  await page.locator(".appareil-refusees li").waitFor();
  await page.locator(".appareil-refusees").scrollIntoViewIfNeeded();
  await capture("133-appareil-saisies-refusees");
  etape("téléphone : image à scanner, relié, notes en conflit dites sur « Aujourd'hui » puis tranchées, saisie refusée lisible");

  // Le devoir de l'essai s'en va : les moyennes qui suivent ne comptent que le français.
  await noterIci("non_saisie", null, 1);
  assert.equal((await tel("POST", "/bureau/evaluation/supprimer_evaluation", { evaluation: devoir, version: 1 }, direction)).statut, 200);

  await appareil("Téléphone de Sylla").locator(".personnel-tete").click();
  await page.getByRole("button", { name: "Changer le nom" }).click();
  await page.locator("#appareil-nom").fill("Tablette du CM2");
  await page.getByRole("button", { name: "Enregistrer" }).click();
  await page.locator(".bandeau-fait", { hasText: "« Tablette du CM2 »" }).waitFor();
  await appareil("Tablette du CM2").locator(".personnel-tete").click();
  await page.getByRole("button", { name: "Perdu ou volé : retirer…" }).click();
  await capture("134-appareil-retirer");
  await page.getByRole("button", { name: "Oui, retirer" }).click();
  await page.locator(".bandeau-fait", { hasText: "est retiré : il n'ouvre plus rien" }).waitFor();
  assert.equal((await tel("GET", "/appareil/tirage?depuis=0", undefined, jeton)).statut, 403, "retiré : plus rien");
  await page.locator(".carte-filtre", { hasText: "Retirés" }).click();
  await appareil("Tablette du CM2").waitFor();
  await page.getByRole("button", { name: "Effacer les filtres" }).click();
  await page.evaluate(() => window.scrollTo(0, 0));
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  await capture("135-appareils");
  await second.context().close();
  etape("téléphone renommé, puis retiré : il n'ouvre plus rien");

  // 27 ter. « Frais et tarifs » (D-098) : un frais ajouté, chiffré pour deux niveaux avec ses dates,
  //     le même nom refusé, les dates suivent le montant ; réduction, modes, règle d'impayé.
  await menu.getByRole("button", { name: "Réglages", exact: true }).click();
  await menu.getByRole("button", { name: "Frais et tarifs" }).click();
  await page.locator(".tarif-carte", { hasText: "Scolarité" }).getByText("En 3 fois : 31/10/2026, 31/01/2027 et 30/04/2027").waitFor();
  await page.locator(".tarif-carte", { hasText: "Tenue" }).getByText("Aucune date : à payer avant la fin de l'année").waitFor();
  await capture("136-tarifs");
  // La fenêtre (D-104) : on y entre au premier champ ; un clic à côté ne ferme rien, Échap ferme
  // et rend la main au bouton qui l'a ouverte.
  const fenetre = page.locator("dialog.fenetre");
  await page.getByRole("button", { name: "Ajouter un frais" }).click();
  await fenetre.getByRole("heading", { name: "Ajouter un frais" }).waitFor();
  assert.equal(await fenetre.getAttribute("aria-label"), "Ajouter un frais");
  assert.ok(await page.evaluate(() => !!document.activeElement?.closest("dialog.fenetre .corps")), "le premier champ");
  await page.mouse.click(5, 400);
  assert.equal(await fenetre.count(), 1, "un clic à côté ne perd rien");
  await page.keyboard.press("Escape");
  await fenetre.waitFor({ state: "detached" });
  assert.equal(await page.evaluate(() => document.activeElement?.textContent?.trim()), "Ajouter un frais");
  await page.getByRole("button", { name: "Ajouter un frais" }).click();
  await page.getByRole("button", { name: "Cantine", exact: true }).click();
  await page.getByRole("button", { name: "Ajouter ce frais" }).click();
  await page.getByText("« Cantine » existe déjà").waitFor();
  await page.getByRole("button", { name: "Transport", exact: true }).click();
  assert.equal(await page.locator("#frais-nom").inputValue(), "Transport", "le nom proposé suit le choix");
  assert.equal(await page.getByRole("button", { name: /^Sur demande/ }).getAttribute("aria-pressed"), "true");
  await capture("137-tarifs-ajouter");
  await page.getByRole("button", { name: "Ajouter ce frais" }).click();
  await page.locator(".bandeau-fait", { hasText: "Transport est ajouté." }).waitFor();
  const transport = page.locator(".tarif-carte", { hasText: "Transport" });
  await transport.getByText("Aucun montant : personne ne le doit encore.").waitFor();
  await transport.getByRole("button", { name: "Fixer le montant" }).click();
  const qui = page.getByRole("group", { name: /^Pour qui/ });
  await qui.locator("button", { hasText: /^CM1$/ }).click();
  await qui.locator("button", { hasText: /^CM2$/ }).click();
  assert.equal(await qui.locator('button[aria-pressed="true"]').count(), 2, "« Toute l'école » se retire");
  await page.locator("#tarif-montant").fill("250000");
  await page.getByRole("button", { name: "En 3 fois" }).click();
  await page.locator(".tarif-dates .ligne-echeance").nth(2).waitFor();
  await page.locator("#tarif-montant").fill("300000");
  await page.locator("#tarif-montant").blur();
  await page.waitForFunction(() => [...document.querySelectorAll('.tarif-dates input[inputmode="numeric"]')].every((x) => x.value.replace(/\D/g, "") === "100000"));
  await page.locator('.tarif-dates input[inputmode="numeric"]').first().fill("50000");
  await page.getByRole("button", { name: "Enregistrer le montant" }).click();
  await page.locator(".refus", { hasText: "à ajouter" }).waitFor();
  await page.locator(".tarif-form").scrollIntoViewIfNeeded();
  await capture("138-tarifs-montant");
  await page.locator('.tarif-dates input[inputmode="numeric"]').first().fill("100000");
  await page.getByRole("button", { name: "Enregistrer le montant" }).click();
  await page.locator(".bandeau-fait", { hasText: "montant enregistré" }).waitFor();
  assert.equal(await transport.locator(".tarif-ligne").count(), 2, "deux niveaux d'un coup");
  await transport.scrollIntoViewIfNeeded();
  await capture("139-tarifs-niveaux");
  await page.locator(".onglet", { hasText: "Réductions" }).click();
  await page.getByRole("button", { name: "Ajouter une réduction" }).click();
  await page.locator("#reduction-nom").fill("Enfant du personnel");
  await page.locator("#reduction-valeur").fill("50");
  await page.getByRole("button", { name: "Ajouter cette réduction" }).click();
  await page.getByText("50 % du frais").waitFor();
  await capture("140-tarifs-reductions");
  await page.locator(".onglet", { hasText: "Modes de paiement" }).click();
  await page.getByRole("checkbox", { name: /^Chèque/ }).click();
  await capture("141-tarifs-modes");
  await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
  await page.locator(".bandeau-fait", { hasText: "Modes de paiement enregistrés." }).waitFor();
  await page.locator(".onglet", { hasText: "En cas d'impayé" }).click();
  await page.getByText("Après 30 jours de retard · tous les frais").waitFor();
  await page.getByRole("button", { name: "Ajouter une règle" }).click();
  await page.getByRole("button", { name: /^Bloquer la réinscription/ }).click();
  await page.locator("#regle-frais").selectOption({ label: "Transport" });
  await page.locator("#regle-minimum").fill("50000");
  await capture("142-tarifs-regle");
  await page.getByRole("button", { name: "Ajouter cette règle" }).click();
  await page.locator(".bandeau-fait", { hasText: "Règle ajoutée." }).waitFor();
  await page.getByRole("button", { name: /^Retirer : Bloquer la réinscription/ }).click();
  await page.getByRole("button", { name: "Retirer", exact: true }).click();
  await page.locator(".bandeau-fait", { hasText: "Règle retirée" }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-|_/, "ni identifiant ni code visible");
  etape("frais et tarifs : transport chiffré pour CM1 et CM2 en trois dates, réduction, mode et règle");

  // 27 quater. « Règles de conduite » (D-099) : une faute et une sanction de l'école, ce que voit la
  //     famille, une alerte, la note comptée dans la moyenne, puis l'annulation de ce choix.
  await menu.getByRole("button", { name: "Règles de conduite" }).click();
  await page.locator(".onglet", { hasText: "Prévenir la direction" }).waitFor();
  await page.getByText("Bagarre", { exact: true }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("143-regles-fautes");
  await page.getByRole("button", { name: "Ajouter une faute" }).click();
  await page.locator("#faute-nom").fill("Téléphone en classe");
  assert.ok(await page.getByRole("button", { name: "Ajouter cette faute" }).isDisabled(), "un genre et une gravité d'abord");
  await page.getByRole("button", { name: "Comportement", exact: true }).click();
  await page.getByRole("button", { name: "Légère", exact: true }).click();
  await capture("144-regles-ajouter-faute");
  await page.getByRole("button", { name: "Ajouter cette faute" }).click();
  await page.locator(".bandeau-fait", { hasText: "« Téléphone en classe » est dans la liste." }).waitFor();
  await page.getByRole("button", { name: "Modifier Téléphone en classe" }).click();
  await page.locator("#faute-nom").fill("bagarre");
  await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
  await page.locator(".refus", { hasText: "existe déjà" }).waitFor();
  assert.equal(await page.locator("#faute-nom").inputValue(), "bagarre", "ce qui est tapé reste");
  // Un refus vient sous les yeux, au-dessus des boutons (règle 133), même dans une petite fenêtre.
  await page.getByRole("button", { name: "Annuler" }).click();
  await page.setViewportSize({ width: 1024, height: 420 });
  await page.getByRole("button", { name: "Modifier Téléphone en classe" }).click();
  await page.locator("#faute-nom").fill("bagarre");
  await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
  const leRefus = page.locator("dialog.fenetre .refus", { hasText: "existe déjà" });
  await leRefus.waitFor();
  const [r, b] = [await leRefus.boundingBox(), await page.locator("dialog.fenetre .panneau-actions").boundingBox()];
  assert.ok(r.y > 60 && r.y + r.height <= b.y + 1 && b.y + b.height <= 420, `refus et boutons visibles (${r.y}, ${b.y})`);
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.getByRole("button", { name: "Annuler" }).click();

  await page.locator(".onglet", { hasText: "sanctions" }).click();
  await page.getByText("Avertissement oral", { exact: true }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("145-regles-sanctions");
  await page.getByRole("button", { name: "Modifier Blâme" }).click();
  await page.getByText("Déjà prononcée : ce que c'est ne change plus.").waitFor();
  await page.getByRole("button", { name: "Annuler" }).click();
  await page.getByRole("button", { name: "Ajouter une sanction" }).click();
  await page.getByRole("button", { name: "Exclusion temporaire", exact: true }).click();
  assert.equal(await page.locator("#sanction-nom").inputValue(), "Exclusion temporaire", "un nom proposé");
  await page.locator("#sanction-nom").fill("Exclusion d'une semaine");
  await page.locator("#sanction-duree").fill("5");
  await capture("146-regles-ajouter-sanction");
  await page.getByRole("button", { name: "Ajouter cette sanction" }).click();
  await page.locator(".regles-ligne", { hasText: "Exclusion d'une semaine" }).getByText("5 jours de cours au plus").waitFor();

  await page.locator(".onglet", { hasText: "Prévenir la direction" }).click();
  await page.getByText("Elle ne le sanctionne jamais d'elle-même.").waitFor();
  await page.getByRole("button", { name: "Ajouter une alerte" }).click();
  await page.locator("#alerte-cible").selectOption({ label: "Violence" });
  await page.locator("#alerte-nombre").fill("1");
  await capture("147-regles-ajouter-alerte");
  await page.getByRole("button", { name: "Ajouter cette alerte" }).click();
  await page.locator(".regles-ligne", { hasText: "Violence" }).getByText("Dès la 1re fois dans la période").waitFor();
  await page.getByRole("button", { name: "Ajouter une alerte" }).click();
  await page.locator("#alerte-cible").selectOption({ label: "Retards" });
  await page.getByRole("button", { name: /^Dans l'année/ }).click();
  await page.getByRole("button", { name: "Ajouter cette alerte" }).click();
  await page.locator(".regles-ligne", { hasText: "Retards" }).getByText("Dès la 3e fois dans l'année").waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("148-regles-alertes");
  // Un élève qui atteint deux seuils : une seule ligne, et « Sanctions » s'ouvre (E-156).
  await page.getByRole("button", { name: "Ajouter une alerte" }).click();
  await page.locator("#alerte-cible").selectOption({ label: "Toutes les fautes" });
  await page.locator("#alerte-nombre").fill("1");
  await page.getByRole("button", { name: "Ajouter cette alerte" }).click();
  await page.locator(".onglet", { hasText: "3 alertes" }).waitFor();
  await menu.getByRole("button", { name: "Conduite", exact: true }).click();
  for (const ecran of ["Incidents", "Sanctions"]) {
    await menu.getByRole("button", { name: ecran, exact: true }).click();
    const alerte = page.locator(".incident-alerte", { hasText: "seuil de 1 atteint (violence)" });
    await alerte.filter({ hasText: "seuil de 1 atteint (toutes les fautes)" }).waitFor();
    assert.equal(await page.locator(".incident-alerte").count(), 1, "une ligne par élève");
  }
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("150-sanctions-alerte");
  await menu.getByRole("button", { name: "Réglages", exact: true }).click();
  await menu.getByRole("button", { name: "Règles de conduite" }).click();

  await page.locator(".onglet", { hasText: "Note de conduite" }).click();
  await page.getByText("Une évaluation manquée pendant une exclusion").waitFor();
  assert.equal(await page.getByRole("button", { name: "Enregistrer", exact: true }).count(), 0, "rien à enregistrer");
  await page.getByRole("button", { name: /^Pas de note de conduite/ }).click();
  await page.getByText(/déjà saisie/).waitFor();
  await page.getByRole("button", { name: /^Comptée dans la moyenne/ }).click();
  await page.locator("#note-coefficient").fill("zéro");
  await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
  await page.locator(".refus", { hasText: "Le coefficient s'écrit comme 1 ou 0,5" }).waitFor();
  await page.locator("#note-coefficient").fill("0,5");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("149-regles-note");
  await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
  await page.locator(".onglet", { hasText: "Coefficient 0,5" }).waitFor();
  await page.getByRole("button", { name: /^Écrite sur le bulletin/ }).click();
  await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
  await page.locator(".onglet", { hasText: "Hors de la moyenne" }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-|_/, "ni identifiant ni code visible");
  etape("règles de conduite : faute, sanction et alertes de l'école, note comptée puis hors de la moyenne");

  // 27 quinquies. « Messages automatiques » (D-100) : l'essentiel en un geste, un texte changé avec son
  //     aperçu, un SMS trop long puis son texte court, les heures calmes, un texte prêt.
  await menu.getByRole("button", { name: "Messages automatiques" }).click();
  await page.locator(".onglet", { hasText: "Quand prévenir" }).waitFor();
  const bascule = (nom) => page.getByRole("switch", { name: nom, exact: true });
  assert.equal(await page.locator('.interrupteur[aria-checked="true"]').count(), 0, "tout est éteint au départ");
  await page.getByRole("button", { name: "Allumer ces quatre messages" }).click();
  await page.locator(".bandeau-fait", { hasText: "4 messages allumés" }).waitFor();
  assert.equal(await page.locator('.interrupteur[aria-checked="true"]').count(), 4);
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("151-messages-quand");
  await bascule("Un retard").click();
  await page.locator(".bandeau-fait", { hasText: "« Un retard » est allumé" }).waitFor();
  await bascule("Un retard").click();
  await page.locator(".bandeau-fait", { hasText: "« Un retard » est éteint" }).waitFor();

  await page.locator(".onglet", { hasText: "SMS et heures" }).click();
  await bascule("SMS").click();
  assert.equal(await page.locator("#canal-nom").inputValue(), "GS KALOUM", "le nom de l'école est proposé");
  await page.getByRole("button", { name: "Allumer", exact: true }).click();
  await page.locator(".bandeau-fait", { hasText: "SMS : allumé." }).waitFor();
  await page.getByRole("button", { name: "Modifier les heures calmes" }).click();
  await page.locator("#calme-debut").fill("21:00");
  await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
  await page.locator(".bandeau-fait", { hasText: "Rien ne sonne de 21 h à 7 h." }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("152-messages-sms");

  await page.locator(".onglet", { hasText: "Quand prévenir" }).click();
  await page.getByRole("button", { name: "Régler Une absence" }).click();
  await page.locator(".auto-apercu", { hasText: "Absence de Aïssatou" }).waitFor();
  await page.locator(".ecrire-canal", { hasText: "SMS" }).click();
  await page.locator(".auto-apercu", { hasText: "Coût : 1 SMS par personne." }).waitFor();
  await page.locator(".auto-apercu", { hasText: "Absence de Aissatou" }).waitFor();
  await page.locator("#auto-texte").scrollIntoViewIfNeeded();
  const croix = await page.getByRole("button", { name: "Fermer", exact: true }).boundingBox();
  assert.ok(croix.y > 0 && croix.y < 150, "la croix reste visible dans une longue fiche");
  await capture("153-messages-regler");
  const propose = await page.locator("#auto-texte").inputValue();
  await page.locator("#auto-texte").fill(`${propose} ${"Merci de nous écrire. ".repeat(6)}`);
  await page.locator(".auto-apercu", { hasText: "un seul part, qui renvoie au portail" }).waitFor();
  await page.getByText("Un texte plus court pour le SMS").click();
  await page.locator("#auto-sms").fill("Absence de {prenom_eleve} le {date}.");
  await page.locator(".auto-apercu", { hasText: "Coût : 1 SMS par personne." }).waitFor();
  await page.locator("#auto-sms").fill("Reste {solde}.");
  await page.locator(".auto-apercu .refus").waitFor();
  assert.ok(await page.getByRole("button", { name: "Enregistrer", exact: true }).isDisabled(), "un champ impossible ne s'enregistre pas");
  await page.locator("#auto-sms").fill("Absence de {prenom_eleve} le {date}.");
  await page.locator(".auto-apercu", { hasText: "Coût : 1 SMS par personne." }).waitFor();
  await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
  await page.locator(".bandeau-fait", { hasText: "« Une absence » : enregistré et allumé." }).waitFor();
  await page.locator(".auto-ligne", { hasText: "boîte de réception et SMS" }).waitFor();
  await page.getByRole("button", { name: "Régler Une absence" }).click();
  await page.getByRole("button", { name: "Reprendre le texte proposé" }).click();
  assert.equal(await page.locator("#auto-texte").inputValue(), propose);
  await page.getByRole("button", { name: "Annuler", exact: true }).click();

  await page.locator(".onglet", { hasText: "SMS et heures" }).click();
  await bascule("SMS").click();
  await page.getByText("1 message s'en sert : il n'ira plus que par la boîte de réception.").waitFor();
  await page.getByRole("button", { name: "Annuler", exact: true }).click();

  await page.locator(".onglet", { hasText: "Textes prêts" }).click();
  await page.getByRole("button", { name: "Ajouter un texte prêt" }).click();
  await page.locator("#pret-nom").fill("Sortie scolaire");
  await page.locator("#pret-objet").fill("Sortie de la classe");
  await page.locator("#auto-texte").fill("La {classe} sort samedi. Prévoir de l'eau.");
  await page.getByRole("button", { name: "Ajouter ce texte" }).click();
  await page.locator(".bandeau-fait", { hasText: "« Sortie scolaire » se choisit maintenant" }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("154-messages-textes");
  await page.getByRole("button", { name: "Retirer Sortie scolaire" }).click();
  await page.locator("form.annee-panneau .principal").click();
  await page.getByRole("button", { name: "Remettre Sortie scolaire" }).click();
  await page.locator(".bandeau-fait", { hasText: "de nouveau dans la liste" }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-|_/, "ni identifiant ni code visible");
  etape("messages automatiques : l'essentiel allumé, un SMS et son texte court, heures calmes, texte prêt");

  // 27 sexies. « Suivi des envois » (D-101) : un message écrit avec SMS attend, puis des envois simulés
  //     (aucun vrai fournisseur) : un parti, un refusé, un en attente de crédit ; corriger, annuler.
  await menu.getByRole("button", { name: "Messages", exact: true }).click();
  await menu.getByRole("button", { name: "Écrire aux parents" }).click();
  await page.getByRole("radio", { name: "Une classe" }).click();
  await page.locator("#modele-message").selectOption({ label: "Réunion des parents" });
  await page.locator(".ecrire-canal", { hasText: "SMS" }).locator("input").check();
  await page.getByRole("button", { name: "Voir l'aperçu" }).click();
  await page.locator(".ecrire-bulle").waitFor();
  await page.getByRole("button", { name: "Envoyer" }).click();
  await page.locator(".bandeau-fait", { hasText: "Message déposé" }).waitFor();
  await menu.getByRole("button", { name: "Suivi des envois" }).click();
  const envoi = page.locator(".envoi-ligne").first();
  await envoi.locator(".pastille", { hasText: "en attente" }).waitFor();
  arranger("des_envois_simules");
  await page.locator("#suivi-periode").selectOption({ label: "Toute l'année" });
  await page.locator(".envoi-credit", { hasText: "Aucun crédit" }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("155-suivi-envois");
  await envoi.getByRole("button", { name: "Voir qui l'a reçu" }).click();
  await page.locator(".envoi-personne", { hasText: "Ce numéro n'est plus attribué" }).waitFor();
  await page.locator(".envoi-personne", { hasText: "SMS : parti." }).waitFor();
  await envoi.scrollIntoViewIfNeeded();
  await capture("156-suivi-destinataires");
  await page.locator(".carte-filtre", { hasText: "Pas joints" }).click();
  await page.locator("#chercher-envoi").fill("zzz");
  await page.getByText("Aucun message ne correspond.").waitFor();
  await capture("157-suivi-vide");
  await page.locator(".vide-liste").getByRole("button", { name: "Effacer les filtres" }).click();
  await envoi.getByRole("button", { name: "Annuler", exact: true }).click();
  await page.getByText("Ce qui est déjà parti ne se rattrape pas.").waitFor();
  await capture("158-suivi-annuler");
  await page.getByRole("button", { name: "Annuler ce message" }).click();
  await page.locator(".bandeau-fait", { hasText: "Message annulé" }).waitFor();
  await envoi.locator(".pastille", { hasText: "Annulé" }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-|_/, "ni identifiant ni code visible");
  etape("suivi des envois : en attente, parti, refusé avec sa raison, crédit épuisé, recherche, annulation (envois simulés)");

  // 27 septies. « Demandes des parents » (D-102) : demandes simulées (à la place du portail). La plus
  //     ancienne d'abord ; l'école donne le motif que le parent n'a pas mis, change un numéro, répond
  //     à un message ; « Absences à suivre » mène à la demande de l'élève.
  {
    await menu.getByRole("button", { name: "Demandes des parents" }).click();
    await page.getByText("Aucune demande n'attend de réponse.").waitFor();
    arranger("des_demandes_simulees");
    await menu.getByRole("button", { name: "Appel", exact: true }).click();
    await menu.getByRole("button", { name: "Absences à suivre" }).click();
    await page.getByRole("button", { name: "Voir la demande" }).first().scrollIntoViewIfNeeded();
    await capture("159-absences-demande");
    await page.getByRole("button", { name: "Voir la demande" }).first().click();
    const demande = (titre) => page.locator(".demande-ligne", { hasText: titre });
    await demande("Justifier une absence").waitFor();
    assert.equal(await page.locator(".demande-ligne").count(), 1, "cet élève seulement");
    await page.getByRole("button", { name: "Effacer les filtres" }).first().click();
    await demande("Changer de numéro").waitFor();
    assert.match(await page.locator(".demande-ligne").first().innerText(), /Justifier une absence/, "la plus ancienne d'abord");
    await page.evaluate(() => window.scrollTo(0, 0));
    await capture("160-demandes");
    await demande("Justifier une absence").getByRole("button", { name: "Je m'en occupe" }).click();
    await demande("Justifier une absence").locator(".pastille", { hasText: "s'en occupe" }).waitFor();
    await demande("Justifier une absence").getByRole("button", { name: "Justifier l'absence" }).click();
    const formulaire = page.locator(".demande-panneau");
    assert.ok(await formulaire.locator(".principal").isDisabled(), "il manque le motif");
    await page.locator("#demande-motif").selectOption({ label: "Maladie" });
    await page.locator("#demande-reponse").fill("Merci. Bon rétablissement à elle.");
    await formulaire.scrollIntoViewIfNeeded();
    await capture("161-demande-justifier");
    await formulaire.locator(".principal").click();
    await page.locator(".bandeau-fait", { hasText: "Absence justifiée" }).waitFor();
    await demande("Changer de numéro").getByRole("button", { name: "Changer le numéro" }).click();
    await page.getByText("Le numéro de CAMARA Mariama passera de").waitFor();
    await formulaire.scrollIntoViewIfNeeded();
    await capture("162-demande-numero");
    await formulaire.locator(".principal").click();
    await page.locator(".bandeau-fait", { hasText: "Numéro changé" }).waitFor();
    const mot = demande("Peut-on rencontrer le maître");
    await mot.getByRole("button", { name: "Répondre", exact: true }).click();
    await page.locator("#demande-reponse").fill("Oui : lundi à 12 h 30, dans sa classe.");
    await formulaire.locator(".principal").click();
    await page.locator(".bandeau-fait", { hasText: "Réponse envoyée" }).waitFor();
    await page.locator(".carte-filtre", { hasText: "Terminées" }).click();
    await demande("Peut-on rencontrer le maître").locator(".pastille", { hasText: "Répondu" }).waitFor();
    assert.equal(await page.locator(".demande-ligne .principal").count(), 0, "une réponse ne change plus");
    await page.evaluate(() => window.scrollTo(0, 0));
    await capture("163-demandes-terminees");
    await page.locator("#chercher-demande").fill("zzz");
    await page.getByText("Aucune demande ne correspond.").waitFor();
    await page.locator(".vide-liste").getByRole("button", { name: "Effacer les filtres" }).click();
    await page.getByText("Aucune demande ne correspond.").waitFor({ state: "detached" });
    assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-|_/, "ni identifiant ni code visible");
    etape("demandes des parents : absence justifiée avec le motif de l'école, numéro changé, réponse à un message (demandes simulées)");
  }

  // 27 octies. « Ma boîte » (D-103) : la direction écrit au personnel, l'enseignant en est prévenu,
  //     lit (l'école le sait), et un message retiré quitte sa boîte.
  {
    const ecrire = async (public_, objet, texte) => {
      await menu.getByRole("button", { name: "Écrire aux parents" }).click();
      await page.getByRole("radio", { name: public_ }).click();
      await page.locator("#objet-message").fill(objet);
      await page.locator("#texte-message").fill(texte);
      await page.getByRole("button", { name: "Envoyer" }).click();
      await page.locator(".bandeau-fait", { hasText: "Message déposé" }).waitFor();
    };
    const recu = (titre) => page.locator(".boite-ligne", { hasText: titre });
    await menu.getByRole("button", { name: "Messages", exact: true }).click();
    await menu.getByRole("button", { name: "Ma boîte" }).click();
    await page.getByText("Aucun message pour l'instant.").waitFor();
    await capture("164-boite-vide");
    await ecrire("Tout le personnel", "Réunion de rentrée du trimestre", "Chers collègues,\n\nLa réunion aura lieu lundi à 15 h, dans la salle des maîtres.\nMerci d'apporter vos cahiers de notes.\n\nLa direction");
    await ecrire("Les enseignants", "Remise des notes", "Les notes du premier trimestre sont à saisir avant vendredi soir.");
    await menu.getByRole("button", { name: "Ma boîte" }).click();
    await recu("Réunion de rentrée").getByText("Vous, à tout le personnel").waitFor();
    assert.equal(await page.locator(".boite-ligne.a-lire").count(), 0, "qui l'écrit l'a déjà lu");
    await entrer("622000555");
    await page.getByText("messages à lire").first().waitFor();
    await menu.getByRole("button", { name: "Messages", exact: true }).click();
    await menu.getByRole("button", { name: "Ma boîte" }).click();
    await page.locator(".bandeau", { hasText: "2 messages à lire" }).waitFor();
    await capture("165-ma-boite");
    await page.locator(".carte-filtre", { hasText: "À lire" }).click();
    await recu("Réunion de rentrée").locator(".boite-tete").click();
    await page.locator(".boite-contenu", { hasText: "salle des maîtres" }).waitFor();
    await page.locator(".bandeau", { hasText: "1 message à lire" }).waitFor();
    assert.equal(await page.locator(".boite-ligne").count(), 2, "ouvert, il reste sous les yeux");
    assert.equal(await recu("Réunion de rentrée").locator(".pastille").count(), 0, "il n'est plus à lire");
    await page.waitForTimeout(250); // la flèche finit de tourner
    await capture("166-boite-message");
    await page.locator("#chercher-boite").fill("zzz");
    await page.getByText("Aucun message ne correspond.").waitFor();
    await page.locator(".vide-liste").getByRole("button", { name: "Effacer les filtres" }).click();
    await recu("Remise des notes").waitFor();
    assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-|_/, "ni identifiant ni code visible");
    await entrer(identifiant);
    await menu.getByRole("button", { name: "Messages", exact: true }).click();
    await menu.getByRole("button", { name: "Écrire aux parents" }).click();
    await page.locator(".ecrire-derniers li", { hasText: "Remise des notes" }).getByRole("button", { name: "Annuler" }).click();
    await page.locator(".ecrire-derniers li.annule", { hasText: "Remise des notes" }).waitFor();
    await entrer("622000555");
    await menu.getByRole("button", { name: "Messages", exact: true }).click();
    await menu.getByRole("button", { name: "Ma boîte" }).click();
    await page.locator(".bandeau", { hasText: "Tout est lu" }).waitFor();
    assert.equal(await recu("Remise des notes").count(), 0, "retiré, il n'est plus là");
    await entrer(identifiant);
    etape("ma boîte : message au personnel reçu, ouvert et marqué lu, un autre retiré");
  }

  // 27 nonies. « Examens blancs » (D-105) : un examen créé avec ses épreuves, un horaire en double
  //     signalé, le lancement confirmé puis défait, la feuille donnée à un correcteur, la
  //     publication avec ce qui manque, les résultats, la liste imprimée.
  {
    const ouvrirExamens = async () => {
      await menu.getByRole("button", { name: "Notes", exact: true }).click();
      await menu.getByRole("button", { name: "Examens blancs" }).click();
    };
    const fait = (texte) => page.locator(".bandeau-fait", { hasText: texte }).waitFor();
    const haut = () => page.evaluate(() => window.scrollTo(0, 0));
    const confirmer = () => page.locator(".examens-confirmer .principal").click();
    const fenetre = page.locator(".fenetre");
    await ouvrirExamens();
    await page.locator(".vide", { hasText: "Créer le premier" }).waitFor();
    await page.getByRole("button", { name: "Créer un examen blanc" }).click();
    const cm2 = await page.locator("#examen-qui option", { hasText: "CEE" }).first().getAttribute("value");
    await page.locator("#examen-qui").selectOption(cm2);
    assert.equal(await page.locator("#examen-nom").inputValue(), "CEE blanc n°1", "le nom est proposé");
    const premier = await page.locator("#examen-du").getAttribute("min");
    const apres = (n) => {
      const d = new Date(`${premier}T00:00:00Z`);
      d.setUTCDate(d.getUTCDate() + n);
      return d.toISOString().slice(0, 10);
    };
    await page.locator("#examen-du").fill(apres(4));
    await page.locator("#examen-au").fill(apres(6));
    assert.ok(await fenetre.getByRole("button", { name: "Compte dans les moyennes" }).isDisabled(), "sans poids, il ne peut pas compter");
    await capture("167-examen-creer");
    await fenetre.getByRole("button", { name: "Créer l'examen" }).click();
    await fait("est créé avec");
    await page.locator(".examens-suite", { hasText: "Avant de lancer" }).waitFor();
    assert.equal(await page.getByRole("button", { name: "Lancer l'examen" }).count(), 0, "il manque des enseignants");
    await haut();
    await capture("168-examen-prepare");
    // L'enseignant qui manque se donne là où l'écran mène, puis l'examen est prêt.
    await page.getByRole("button", { name: "Dire qui enseigne" }).click();
    // Choisir, dans une liste, la première ligne qui dit cela (elle peut ne pas être encore lue).
    const choisir = async (liste, texte) => {
      const ligne = liste.locator("option", { hasText: texte }).first();
      await ligne.waitFor({ state: "attached" });
      await liste.selectOption(await ligne.getAttribute("value"));
    };
    await choisir(page.locator("#classe-enseignants"), "CM2 B");
    await page.locator(".construire-cours select option[value='']:checked").waitFor({ state: "attached" });
    await choisir(page.getByLabel("Enseignant de Français"), "Touré");
    await page.locator(".bandeau-fait").waitFor();
    const examen = page.locator(".evaluation[data-examen='CEE blanc n°1']");
    await ouvrirExamens();
    await examen.click();
    await page.locator(".examens-suite", { hasText: "Tout est prêt" }).waitFor();
    // Les deux épreuves le même jour, à la même heure : signalé, puis corrigé.
    const horaire = async (matiere, jour, de, a, qui) => {
      await page.getByRole("button", { name: `Modifier l'épreuve : ${matiere}` }).click();
      await page.locator("#epreuve-jour").fill(jour);
      await page.locator("#epreuve-debut").fill(de);
      await page.locator("#epreuve-fin").fill(a);
      if (qui) {
        await choisir(page.locator("#epreuve-correcteur"), qui);
        await capture("169-examen-epreuve");
      }
      await fenetre.getByRole("button", { name: "Enregistrer" }).click();
      // Le message d'avant est encore là : c'est la fenêtre fermée qui dit que c'est fait.
      await fenetre.waitFor({ state: "detached" });
      await fait("Épreuve modifiée");
    };
    const surPage = (matiere) => page.locator(`.examens-jours [data-epreuve='${matiere}']`);
    await horaire("Mathématiques", apres(4), "08:00", "10:00");
    await surPage("Mathématiques").getByText("08:00 à 10:00").waitFor();
    await horaire("Français", apres(4), "09:00", "11:00", "SYLLA");
    await surPage("Français").getByText("En même temps que Mathématiques").waitFor();
    await surPage("Français").getByText("Corrigée par Fanta Sylla").waitFor();
    await haut();
    await capture("170-examen-meme-heure");
    await horaire("Français", apres(5), "08:00", "09:30");
    assert.equal(await page.locator(".examens-epreuve .annee-alerte").count(), 0, "plus rien en même temps");
    assert.ok(await surPage("Français").getByText("Corrigée par Fanta Sylla").count(), "le correcteur est gardé");
    // Repoussé d'un jour : les épreuves suivent.
    await page.getByRole("button", { name: "Modifier l'examen" }).click();
    await page.locator("#examen-du").fill(apres(5));
    await page.locator("#examen-au").fill(apres(7));
    assert.ok(await page.locator("#examen-qui").isDisabled(), "le niveau ne change plus");
    await capture("171-examen-modifier");
    await fenetre.getByRole("button", { name: "Enregistrer" }).click();
    await fait("2 épreuves ont suivi");
    // Lancer se confirme ; lancé trop tôt, on revient en arrière, puis on relance.
    const lancer = async (image) => {
      await page.getByRole("button", { name: "Lancer l'examen" }).click();
      await page.locator(".examens-confirmer", { hasText: "4 feuilles de notes s'ouvrent pour 2 classes" }).waitFor();
      if (image) await capture(image);
      await confirmer();
      await fait("Examen lancé : 4 feuilles de notes ouvertes");
    };
    await lancer("172-examen-lancer");
    await page.getByRole("button", { name: "Revenir en préparation" }).click();
    await confirmer();
    await fait("revenu en préparation");
    await lancer();
    assert.equal(await page.getByRole("button", { name: /CM2 B/ }).count(), 0, "sans élève, pas de feuille à ouvrir");
    await haut();
    await capture("173-examen-notes");
    // Le correcteur : ses feuilles l'attendent dans « Saisir des notes ».
    await entrer("622000555");
    await menu.getByRole("button", { name: "Notes", exact: true }).click();
    await page.locator("[data-examen='CM2 A · Français']").waitFor();
    assert.equal(await page.locator("[data-examen]").count(), 1, "le français, pas les maths ; ni le CM2 B, qui n'a pas d'élève");
    await capture("174-examens-a-corriger");
    await page.locator("[data-examen='CM2 A · Français']").click();
    const champs = page.locator(".note input");
    await champs.first().waitFor();
    const nombre = await champs.count();
    for (let i = 0; i < nombre; i++) await champs.nth(i).fill(["15", "8,5", "12", "9"][i % 4]);
    await page.getByRole("button", { name: `Enregistrer (${nombre})` }).click();
    await fait("enregistrées");
    await page.getByRole("button", { name: "Les cours" }).click();
    await page.locator("[data-examen='CM2 A · Français'] .pastille.bon").waitFor();
    await menu.getByRole("button", { name: "Examens blancs" }).click();
    assert.equal(await page.getByRole("button", { name: "Créer un examen blanc" }).count(), 0, "l'enseignant n'organise pas");
    await examen.click();
    await page.locator(".examens-suivi").first().waitFor();
    assert.equal(await page.locator(".examens-gestes, .examens-confirmer").count(), 0, "il suit, sans rien décider");
    // La direction saisit deux notes de maths, puis publie : ce qui manque est dit avant.
    await entrer(identifiant);
    await ouvrirExamens();
    await examen.click();
    assert.equal(await page.getByRole("button", { name: "Revenir en préparation" }).count(), 0, "une note : plus de retour");
    await page.locator(".examens-suivi", { hasText: "Mathématiques" }).getByRole("button", { name: /CM2 A/ }).click();
    await champs.first().waitFor();
    await champs.nth(0).fill("13");
    await champs.nth(1).fill("10,25");
    await page.getByRole("button", { name: "Enregistrer (2)" }).click();
    await fait("2 notes enregistrées");
    await page.getByRole("button", { name: "L'examen", exact: true }).click();
    await page.getByRole("button", { name: "Publier les résultats" }).click();
    await page.locator(".examens-confirmer", { hasText: "encore" }).waitFor();
    await haut();
    await capture("175-examen-publier");
    await confirmer();
    await fait("Résultats publiés pour");
    await page.locator(".examens-resultats li").first().waitFor();
    assert.match(await page.locator(".examens-resultats li").first().innerText(), /1(re|er)/);
    assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
    await haut();
    await capture("176-examen-resultats");
    await page.locator("#chercher-resultat").fill("zzz");
    await page.locator(".vide-liste", { hasText: "Aucun élève ne correspond" }).waitFor();
    await page.getByRole("button", { name: "Effacer les filtres" }).click();
    await page.locator(".examens-resultats li").first().waitFor();
    // La liste à afficher, puis la même pour soixante élèves : les lignes ne se coupent pas.
    await page.getByRole("button", { name: "Imprimer la liste" }).click();
    await page.locator(".examens-liste").waitFor({ state: "attached" });
    await page.pdf({ preferCSSPageSize: true, printBackground: true, path: captures ? `${captures}/examen-liste.pdf` : undefined });
    await page.evaluate(() => {
      const corps = document.querySelector(".examens-liste tbody");
      while (corps.rows.length < 60) corps.append(corps.rows[0].cloneNode(true));
    });
    const longue = await page.pdf({ preferCSSPageSize: true, printBackground: true, path: captures ? `${captures}/examen-liste-60.pdf` : undefined });
    assert.equal((longue.toString("latin1").match(/\/Type\s*\/Page\b/g) ?? []).length, 2, "60 élèves sur deux pages");
    // Publié, la feuille se lit seulement ; rouvrir est dit avant de le faire.
    await page.locator(".onglet", { hasText: "Notes" }).click();
    await page.locator(".examens-suivi", { hasText: "Mathématiques" }).getByRole("button", { name: /CM2 A/ }).click();
    await page.locator(".info", { hasText: "Résultats publiés" }).waitFor();
    assert.equal(await page.locator(".barre-envoi").count(), 0, "rien à enregistrer");
    await page.getByRole("button", { name: "L'examen", exact: true }).click();
    await page.locator(".onglet", { hasText: "Résultats" }).click();
    await page.getByRole("button", { name: "Rouvrir pour corriger" }).click();
    await page.locator(".examens-confirmer", { hasText: "Les familles ne voient plus les résultats" }).waitFor();
    await page.getByRole("button", { name: "Annuler" }).click();
    await page.getByRole("button", { name: "Les examens" }).click();
    await examen.locator(".pastille.bon", { hasText: "Publié" }).waitFor();
    await haut();
    await capture("177-examens-liste");
    etape("examens blancs : créé avec ses épreuves, horaires et correcteur, lancé, défait, relancé, noté par le correcteur, publié, liste imprimée");
  }

  // 28. « Moyennes de la classe » (D-085) : les notes du parcours donnent les moyennes et les
  //     rangs, l'élève dispensé n'est pas classé, une matière qui n'a que l'examen blanc (hors moyenne) le dit ; « Saisir »
  //     ouvre le cours, et on revient à la même classe.
  await menu.getByRole("button", { name: "Notes", exact: true }).click();
  await menu.getByRole("button", { name: "Moyennes de la classe" }).click();
  const ligneMoyenne = (nom) => page.locator(".moyennes-eleve", { hasText: nom });
  await ligneMoyenne(payeurEleve).locator(".moyennes-valeur", { hasText: "14,50" }).waitFor();
  assert.match(await ligneMoyenne(payeurEleve).innerText(), /1re/);
  assert.equal((await ligneMoyenne(absentNote).locator(".moyennes-valeur").innerText()).trim(), "—", "dispensé : pas classé");
  await page.locator(".bandeau", { hasText: "moyenne de la classe 13,25 sur 20" }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("68-moyennes");
  await ligneMoyenne(payeurEleve).locator(".moyennes-ligne").click();
  await ligneMoyenne(payeurEleve).locator(".moyennes-detail", { hasText: "Classe : 13,25" }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  await page.evaluate(() => window.scrollTo(0, 500));
  await capture("69-moyennes-un-eleve");
  const aEvaluer = page.locator(".moyennes-matiere", { hasText: "Aucune évaluation ne compte encore dans la moyenne" }).first();
  const matiereVide = await aEvaluer.locator("strong").innerText();
  const classeVue = await page.locator("#classe-moyennes option:checked").innerText();
  await page.locator("#classe-moyennes").selectOption({ label: "CM2 B" });
  await page.locator(".vide-liste", { hasText: "Aucun élève dans cette classe" }).waitFor();
  await page.locator("#classe-moyennes").selectOption({ label: classeVue });
  // Attendre la classe d'avant : l'autre a la même matière, et le même mot.
  await ligneMoyenne(payeurEleve).waitFor();
  await aEvaluer.getByRole("button", { name: "Saisir" }).click();
  await page.locator(".bandeau", { hasText: matiereVide }).waitFor();
  await page.locator(".creation").waitFor();
  await menu.getByRole("button", { name: "Moyennes de la classe" }).click();
  await ligneMoyenne(payeurEleve).waitFor();
  assert.equal(await page.locator("#classe-moyennes option:checked").innerText(), classeVue, "la même classe");
  etape(`moyennes : ${payeurEleve} 14,50, ${absentNote} sans moyenne, « ${matiereVide} » ouverte pour être évaluée`);

  // 29. « Clôturer la période » (D-086) : dire ce que fera la clôture, clôturer, voir les moyennes
  //     définitives, rouvrir une classe avec un motif, terminer.
  await menu.getByRole("button", { name: "Clôturer la période" }).click();
  const classeACloturer = page.locator(".cloture-classe", { hasText: "CM2 A" });
  await classeACloturer.getByText("Sans évaluation : Mathématiques").waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("70-cloture");
  await page.getByRole("button", { name: "Clôturer…" }).click();
  await page.locator(".cloture-savoir", { hasText: "3 bulletins seront faits pour 1 classe." }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("71-cloture-confirmer");
  await page.locator(".cloture-confirmer .principal").click();
  await page.locator(".bandeau-fait", { hasText: "Période clôturée : 3 bulletins faits." }).waitFor();
  assert.equal(await page.getByRole("button", { name: "Clôturer…" }).count(), 0, "plus rien à clôturer");
  await classeACloturer.getByRole("button", { name: "Voir les moyennes" }).click();
  await page.getByText("ce sont les moyennes des bulletins").waitFor();
  await ligneMoyenne(payeurEleve).locator(".moyennes-valeur", { hasText: "14,50" }).waitFor();
  await menu.getByRole("button", { name: "Clôturer la période" }).click();
  await classeACloturer.getByRole("button", { name: "Rouvrir" }).click();
  const boutonRouvrir = page.getByRole("button", { name: "Rouvrir la classe" });
  assert.ok(await boutonRouvrir.isDisabled(), "un motif d'abord");
  await page.locator("#motif-reouverture").fill("Note de mathématiques oubliée");
  await capture("72-cloture-rouvrir");
  await boutonRouvrir.click();
  await page.locator(".bandeau-fait", { hasText: "3 bulletins annulés" }).waitFor();
  await classeACloturer.getByText(": Note de mathématiques oubliée").waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("73-cloture-rouverte");
  await menu.getByRole("button", { name: "Aujourd'hui" }).click();
  await page.getByText("Réouverture à terminer").waitFor();
  await menu.getByRole("button", { name: "Notes", exact: true }).click();
  await menu.getByRole("button", { name: "Clôturer la période" }).click();
  await classeACloturer.getByRole("button", { name: "Terminer et refaire les bulletins" }).click();
  await page.locator(".bandeau-fait", { hasText: "Réouverture terminée : 3 bulletins refaits." }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  etape("clôture : 3 bulletins faits, moyennes définitives, classe rouverte avec motif puis terminée");

  // 30. « Bulletins » (D-087) : la liste, la feuille où l'on écrit, la distinction, les phrases
  //     proposées, et l'impression : une page par élève, sans rien d'autre de l'écran.
  await menu.getByRole("button", { name: "Bulletins" }).click();
  const ligneBulletin = (nom) => page.locator(".bulletin-eleve", { hasText: nom });
  await ligneBulletin(payeurEleve).locator(".moyennes-valeur", { hasText: "14,50" }).waitFor();
  await page.locator(".choix-niveau", { hasText: "Primaire · CM2" }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("74-bulletins");
  await ligneBulletin(payeurEleve).locator(".moyennes-ligne").click();
  await page.locator(".papier", { hasText: "Moyenne générale" }).waitFor();
  await capture("75-bulletin");
  await page.getByLabel("Appréciation : Mathématiques").fill("Raisonne vite, continue.");
  await page.locator(".bulletin-proposition").click();
  await page.locator("#appreciation-generale").press("End");
  await page.locator("#appreciation-generale").pressSequentially(" Bravo.");
  await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
  await page.locator(".bulletin-ok").waitFor();
  assert.match(await page.locator("#appreciation-generale").inputValue(), / Bravo\.$/);
  await page.getByRole("button", { name: "Accorder une distinction" }).click();
  await page.locator("#motif-distinction").fill("Première de la classe");
  await page.getByRole("button", { name: "Félicitations" }).click();
  await page.locator(".papier dd", { hasText: "Félicitations" }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  await capture("76-bulletin-apprecie");
  // Aller à l'élève suivant garde ce qui est écrit.
  const premiere = await page.locator(".papier-eleve strong").first().innerText();
  await page.locator("#appreciation-generale").fill("Élève appliquée.");
  await page.getByRole("button", { name: "Élève suivant" }).click();
  await page.waitForFunction((n) => document.querySelector(".papier-eleve strong")?.textContent !== n, premiere);
  await page.getByRole("button", { name: "La classe", exact: true }).click();
  await ligneBulletin(payeurEleve).getByText("Élève appliquée.").waitFor();
  await page.getByRole("button", { name: "Phrases proposées" }).click();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("77-bulletins-phrases");
  await page.locator(".bulletin-remplir .principal").click();
  await page.locator(".bandeau-fait", { hasText: "appréciation" }).waitFor();
  await ligneBulletin(payeurEleve).getByText("Élève appliquée.").waitFor();
  await page.getByRole("button", { name: "Imprimer les 3 bulletins" }).click();
  await page.locator(".impression .papier").nth(2).waitFor({ state: "attached" });
  const pdf = await page.pdf({ preferCSSPageSize: true, printBackground: true, path: captures ? `${captures}/bulletins.pdf` : undefined });
  assert.equal((pdf.toString("latin1").match(/\/Type\s*\/Page\b/g) ?? []).length, 3, "une page par élève");
  // Au secondaire : quatorze matières, toutes appréciées, tiennent encore sur la page.
  await page.evaluate(() => {
    for (const corps of document.querySelectorAll(".impression .papier-notes tbody")) {
      while (corps.rows.length < 14) corps.append(corps.rows[0].cloneNode(true));
      for (const mot of corps.querySelectorAll(".papier-mot")) mot.textContent = "Travail régulier, mais il faut participer davantage en classe.";
    }
  });
  const dense = await page.pdf({ printBackground: true, preferCSSPageSize: true, path: captures ? `${captures}/bulletins-14.pdf` : undefined });
  assert.equal((dense.toString("latin1").match(/\/Type\s*\/Page\b/g) ?? []).length, 3, "14 matières : une page par élève");
  etape("bulletins : appréciations, félicitations, phrases proposées, trois pages imprimées");

  // 31. « Décisions de fin d'année » (D-088) : pas avant la dernière clôture ; puis confirmer ce
  //     qui est proposé, choisir pour un élève, et passer au suivant. Le deuxième trimestre se
  //     clôture au 1er avril 2027 (seule la date envoyée change).
  await menu.getByRole("button", { name: "Décisions de fin d'année" }).click();
  await page.locator(".absent-savoir", { hasText: "Reste : 2e trimestre" }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("78-fin-annee-pas-encore");
  await page.route("**/bureau/cloture**", (r) => r.continue({ postData: JSON.stringify({ ...r.request().postDataJSON(), le: "2027-04-01" }) }));
  await page.locator(".absent-savoir").getByRole("button", { name: "Clôturer la période" }).click();
  await page.getByRole("button", { name: "Clôturer…" }).click();
  await page.locator(".cloture-confirmer .principal").click();
  await page.locator(".bandeau-fait", { hasText: "Période clôturée : 4 bulletins faits." }).waitFor();
  await page.unroute("**/bureau/cloture**");
  await menu.getByRole("button", { name: "Aujourd'hui" }).click();
  await page.getByText("4 élèves attendent une décision").waitFor();
  await menu.getByRole("button", { name: "Notes", exact: true }).click();
  await menu.getByRole("button", { name: "Décisions de fin d'année" }).click();
  const ligneFin = (nom) => page.locator(".fin-eleve", { hasText: nom });
  await ligneFin(payeurEleve).locator(".moyennes-valeur", { hasText: "14,50" }).waitFor();
  await page.locator("#classe-fin-annee option:checked", { hasText: "CM2 A · 4 à décider" }).waitFor({ state: "attached" });
  // Un élève d'abord : redouble, avec l'avis du conseil ; le suivant à décider s'ouvre seul.
  await ligneFin(absentNote).locator(".moyennes-ligne").click();
  await page.getByRole("button", { name: "Admis", exact: true }).click();
  assert.equal(await page.locator("#niveau-suivant option:checked").innerText(), "7ème Année");
  await page.evaluate(() => window.scrollTo(0, 200));
  await capture("79-fin-annee-un-eleve");
  await page.getByRole("button", { name: "Redouble", exact: true }).click();
  await page.locator("#observation-fin").fill("Trop d'absences");
  await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
  await page.locator(".bandeau-fait", { hasText: "redouble" }).waitFor();
  await ligneFin(absentNote).locator(".pastille", { hasText: "Redouble" }).waitFor();
  assert.equal(await page.locator(".fin-panneau").count(), 1, "l'élève suivant est ouvert");
  assert.equal(await ligneFin(absentNote).locator(".fin-panneau").count(), 0);
  await page.locator(".fin-panneau").getByRole("button", { name: "Annuler" }).click();
  await page.getByRole("button", { name: "Confirmer les 3 propositions" }).click();
  await page.locator(".cloture-savoir", { hasText: "3 élèves attendent le résultat de l'examen." }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("80-fin-annee-confirmer");
  await page.locator(".cloture-confirmer .principal").click();
  await page.locator(".bandeau-fait", { hasText: "3 décisions enregistrées." }).waitFor();
  await page.locator(".absent-savoir", { hasText: "Toutes les décisions de l'école sont prises" }).waitFor();
  await page.locator(".carte-filtre", { hasText: "Redoublent" }).click();
  await page.locator(".pied-liste", { hasText: "1 sur 4 élèves" }).waitFor();
  assert.equal(await ligneFin(absentNote).count(), 1);
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  await page.locator(".carte-filtre", { hasText: "toute la classe" }).click();
  await page.locator(".pied-liste", { hasText: "4 élèves" }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("81-fin-annee");
  etape("fin d'année : refusée avant la dernière clôture, un redoublement, trois propositions confirmées");

  // 32. « Réinscriptions » (D-089) : pas d'année suivante ; puis ouverte (par le moteur, l'écran
  //     des années viendra), cocher, vérifier, réinscrire, encaisser avant la rentrée d'une année
  //     à l'autre, et annuler une réinscription faite par erreur.
  const demande = page.waitForRequest("**/bureau/reinscrire");
  await menu.getByRole("button", { name: "Élèves", exact: true }).click();
  await menu.getByRole("button", { name: "Réinscriptions" }).click();
  const { authorization } = (await demande).headers();
  await page.getByText("Pas encore d'année suivante").waitFor();
  await capture("85-reinscrire-pas-encore");
  const ecrire = async (chemin, demande) => {
    const r = await page.request.post(url + chemin, { headers: { authorization, "x-heure-appareil": new Date().toISOString() }, data: { demande } });
    assert.ok(r.ok(), await r.text());
    return r.json();
  };
  // « Années scolaires » (D-090) : ouvrir la suivante, poser le calendrier du primaire.
  await page.getByRole("button", { name: "Ouvrir l'année" }).click();
  await page.getByRole("heading", { name: "Années scolaires" }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("93-annees");
  await page.getByRole("button", { name: "Ouvrir 2027-2028" }).click();
  assert.equal(await page.locator("#annee-debut").inputValue(), "2027-10-01");
  await capture("94-annee-ouvrir");
  await page.locator("#annee-debut").fill("2026-10-01");
  await page.locator("dialog.fenetre").getByRole("button", { name: "Ouvrir 2027-2028" }).click();
  await page.getByRole("alert").filter({ hasText: "commence en 2027 et finit en 2028" }).waitFor();
  await page.locator("#annee-debut").fill("2027-10-01");
  await page.locator("dialog.fenetre").getByRole("button", { name: "Ouvrir 2027-2028" }).click();
  await page.locator(".bandeau-fait", { hasText: "2027-2028 est ouverte." }).waitFor();
  await page.getByRole("button", { name: "Poser le calendrier" }).first().click();
  await page.getByLabel("Fin du 1er trimestre").waitFor();
  await page.getByRole("radio", { name: "Semestriel" }).click();
  assert.equal(await page.locator(".annee-periodes li").count(), 2);
  await page.getByRole("radio", { name: "Trimestriel" }).click();
  assert.equal(await page.locator(".annee-periodes li").count(), 3);
  await page.locator("form.annee-panneau").scrollIntoViewIfNeeded();
  await capture("95-annee-calendrier");
  await page.getByRole("button", { name: "Enregistrer le calendrier" }).click();
  await page.locator(".bandeau-fait", { hasText: "calendrier enregistré" }).waitFor();
  assert.equal(await page.locator(".annee-lues li").count(), 3);
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("96-annee-preparee");
  await page.getByRole("button", { name: "Démarrer 2027-2028…" }).click();
  await page.locator(".annee-obstacles", { hasText: "2026-2027 n'a jamais été démarrée" }).waitFor();
  await page.locator(".fenetre-fermer").click();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  etape("années : la suivante ouverte (faute de frappe refusée), son calendrier posé, pas démarrée avant la clôture");
  const lues = await page.request.post(url + "/bureau/annee/annees", { headers: { authorization, "x-heure-appareil": new Date().toISOString() }, data: {} });
  const suivante = (await lues.json()).find((x) => x.annee === "2027-2028");
  await ecrire("/bureau/finances/poser_tarif", { annee: suivante.id, type_frais: "SCOLARITE", cycle: null, niveau: null, montant: 700000 });
  await menu.getByRole("button", { name: "Aujourd'hui" }).click();
  await page.locator(".carte", { hasText: "à réinscrire en 2027-2028" }).waitFor();
  await menu.getByRole("button", { name: "Élèves", exact: true }).click();
  await menu.getByRole("button", { name: "Réinscriptions" }).click();
  await page.getByRole("heading", { name: "Réinscriptions · 2027-2028" }).waitFor();
  await page.locator(".absent-savoir", { hasText: "3 élèves attendent le résultat de l'examen." }).waitFor();
  const ligneReins = (nom) => page.locator(".reins-eleve", { hasText: nom });
  assert.equal(await page.getByRole("checkbox").count(), 1);
  await ligneReins(absentNote).getByRole("checkbox").click();
  await page.locator(".reins-barre", { hasText: "1 élève coché" }).waitFor();
  // Le coché le reste d'une recherche à l'autre.
  await page.getByLabel("Chercher un élève").fill("zzz");
  await page.getByText("Aucun élève à ce nom dans").waitFor();
  await page.locator(".reins-barre", { hasText: "1 élève coché" }).waitFor();
  await page.getByRole("button", { name: "Tous les élèves" }).click();
  await ligneReins(absentNote).locator('[aria-checked="true"]').waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("86-reinscrire-cocher");
  await page.getByRole("button", { name: "Réinscrire…" }).click();
  await page.locator(".cloture-savoir", { hasText: "1 élève redouble en CM2." }).waitFor();
  await capture("87-reinscrire-confirmer");
  await page.locator(".cloture-confirmer .principal").click();
  await page.locator(".bandeau-fait", { hasText: "Réinscription faite" }).waitFor();
  await ligneReins(absentNote).locator(".moyennes-ligne").click();
  await ligneReins(absentNote).getByRole("button", { name: "Encaisser" }).waitFor();
  await page.locator(".reins-eleve").last().scrollIntoViewIfNeeded();
  await capture("88-reinscrire-faite");
  await ligneReins(absentNote).getByRole("button", { name: "Encaisser" }).click();
  await page.getByRole("heading", { name: /· 2027-2028/ }).first().waitFor();
  await page.locator(".autre-annee", { hasText: "Pour 2026-2027" }).waitFor();
  await page.locator("#montant").fill("50000");
  await page.getByRole("button", { name: "Encaisser 50" }).waitFor();
  await capture("89-encaisser-annee-suivante");
  await page.locator(".autre-annee button").click();
  await page.locator(".autre-annee", { hasText: "Pour 2027-2028, il reste 750" }).waitFor();
  await page.locator(".autre-annee button").click();
  await page.locator(".autre-annee", { hasText: "Pour 2026-2027" }).waitFor();
  await page.locator("#montant").fill("50000");
  await page.getByRole("button", { name: "Encaisser 50" }).click();
  await page.getByText("50 000 GNF").first().waitFor();
  // Payée : on n'annule plus, le moteur dit quoi faire.
  await menu.getByRole("button", { name: "Élèves", exact: true }).click();
  await menu.getByRole("button", { name: "Réinscriptions" }).click();
  await ligneReins(absentNote).locator(".moyennes-ligne").click();
  await ligneReins(absentNote).getByRole("button", { name: "Annuler…" }).click();
  await ligneReins(absentNote).getByRole("button", { name: "Annuler la réinscription" }).click();
  await page.getByRole("alert").filter({ hasText: "annuler d'abord le reçu" }).waitFor();
  await ligneReins(absentNote).getByRole("button", { name: "Garder" }).click();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  etape("réinscriptions : année suivante, un redoublement coché puis réinscrit, payé avant la rentrée, plus annulable");

  // 32 bis. « Résultats des examens nationaux » (D-106) : la liste officielle du CEE arrive en
  //     juillet (seule la date envoyée change). Cocher deux admis, recopier un relevé, dire qui
  //     n'est pas sur la liste, revenir sur chaque geste, imprimer la liste.
  const enJuillet = (r) => r.continue({ postData: JSON.stringify({ ...r.request().postDataJSON(), le: "2027-07-25" }) });
  await page.route("**/bureau/examens_nationaux**", enJuillet);
  await page.route("**/bureau/aujourdhui", enJuillet);
  await menu.getByRole("button", { name: "Aujourd'hui" }).click();
  await page.locator(".carte", { hasText: "3 élèves attendent un résultat d'examen national." }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("178-aujourdhui-examens");
  // « Réinscriptions » y mène aussi : seul l'examen manque.
  await menu.getByRole("button", { name: "Élèves", exact: true }).click();
  await menu.getByRole("button", { name: "Réinscriptions" }).click();
  await page.locator(".absent-savoir", { hasText: "attendent le résultat de l'examen" }).getByRole("button", { name: "Résultats d'examens" }).click();
  await page.getByRole("heading", { name: "Résultats des examens nationaux" }).waitFor();
  await page.locator(".carte-filtre", { hasText: "Sans résultat" }).locator(".carte-filtre-nombre", { hasText: "3" }).waitFor();
  const ligneNat = (nom) => page.locator(".reins-eleve", { hasText: nom });
  const fenetreNat = page.locator("dialog.fenetre");
  await page.locator(".carte-filtre", { hasText: "Sans résultat" }).click();
  await page.locator(".pied-liste", { hasText: "3 sur 4 élèves" }).waitFor();
  const [admisUn, admisDeux, pasSurLaListe] = await page.locator(".reins-eleve").evaluateAll((v) => v.map((x) => x.dataset.eleve));
  await page.locator(".carte-filtre", { hasText: "en classe d'examen" }).click();
  await ligneNat(admisUn).getByRole("checkbox").click();
  await ligneNat(admisDeux).getByRole("checkbox").click();
  await page.locator(".reins-barre", { hasText: "2 élèves cochés" }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("179-examens-nationaux");
  await page.getByRole("button", { name: "Admis au CEE…" }).click();
  await fenetreNat.getByRole("heading", { name: "2 élèves admis au CEE ?" }).waitFor();
  await fenetreNat.getByText("2 élèves passent en 7ème Année.").waitFor();
  assert.equal(await page.locator("#nationaux-date").getAttribute("max"), "2027-07-25", "pas de résultat à venir");
  await page.locator("#nationaux-date").fill("2027-07-20");
  await capture("180-examens-nationaux-admis");
  await fenetreNat.getByRole("button", { name: "Enregistrer 2 admis" }).click();
  await page.locator(".bandeau-fait", { hasText: "2 élèves admis au CEE." }).waitFor();
  assert.equal(await page.locator(".reins-barre").count(), 0, "plus rien de coché");
  // Le relevé : les épreuves sont prêtes, une note suffit.
  await ligneNat(admisUn).locator(".moyennes-ligne").click();
  await ligneNat(admisUn).getByRole("button", { name: "Compléter son relevé" }).click();
  await fenetreNat.getByLabel("Moyenne", { exact: true }).fill("27");
  await fenetreNat.getByLabel("Mention").fill("Bien");
  await fenetreNat.getByLabel("N° de candidat").fill("0412");
  await fenetreNat.getByLabel("Centre d'examen").fill("Kaloum 2");
  await fenetreNat.getByRole("button", { name: "Ajouter les notes par épreuve" }).click();
  await fenetreNat.getByLabel(/^Note de /).first().fill("16");
  // Une moyenne au-dessus du barème : le moteur le dit, rien n'est perdu.
  await fenetreNat.getByRole("button", { name: "Enregistrer", exact: true }).click();
  await fenetreNat.getByRole("alert").waitFor();
  await fenetreNat.getByLabel("Moyenne", { exact: true }).fill("14,5");
  await fenetreNat.locator(".corps").evaluate((x) => x.parentElement.scrollTo(0, 0));
  await capture("181-examens-nationaux-releve");
  await fenetreNat.getByRole("button", { name: "Enregistrer", exact: true }).click();
  await page.locator(".bandeau-fait", { hasText: "relevé enregistré." }).waitFor();
  await ligneNat(admisUn).locator(".nationaux-resultat", { hasText: "14,50 sur 20 · Bien" }).waitFor();
  // Le dernier n'est pas sur la liste ; puis une erreur, et son retour.
  await ligneNat(pasSurLaListe).getByRole("checkbox").click();
  await page.getByRole("button", { name: "Non admis…" }).click();
  await fenetreNat.getByText("1 élève redouble en CM2.").waitFor();
  await capture("182-examens-nationaux-non-admis");
  await fenetreNat.getByRole("button", { name: "Enregistrer 1 élève" }).click();
  await page.locator(".bandeau-fait", { hasText: `${pasSurLaListe} redouble en CM2.` }).waitFor();
  await page.locator(".absent-savoir", { hasText: "La suite : réinscrire en 2027-2028." }).waitFor();
  await ligneNat(pasSurLaListe).locator(".moyennes-ligne").click();
  await ligneNat(pasSurLaListe).getByRole("button", { name: "Remettre en attente…" }).click();
  await fenetreNat.getByRole("button", { name: "Remettre en attente" }).click();
  await page.locator(".bandeau-fait", { hasText: "attend de nouveau son résultat." }).waitFor();
  await ligneNat(pasSurLaListe).getByRole("checkbox").click();
  await page.getByRole("button", { name: "Non admis…" }).click();
  await fenetreNat.getByRole("button", { name: "Enregistrer 1 élève" }).click();
  await page.locator(".bandeau-fait", { hasText: "redouble en CM2." }).waitFor();
  await ligneNat(admisDeux).locator(".moyennes-ligne").click();
  await ligneNat(admisDeux).getByRole("button", { name: "Retirer le résultat…" }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("183-examens-nationaux-finis");
  // Chercher par le numéro de candidat, puis la liste à afficher dans l'école.
  await page.getByLabel("Chercher un élève").fill("0412");
  await page.locator(".pied-liste", { hasText: "1 sur 4 élèves" }).waitFor();
  assert.equal(await ligneNat(admisUn).count(), 1);
  await page.evaluate(() => (window.print = () => (window.imprime = (window.imprime ?? 0) + 1)));
  await page.getByRole("button", { name: "Liste des admis" }).click();
  await page.waitForFunction(() => window.imprime > 0);
  await page.emulateMedia({ media: "print" });
  await page.locator(".papier", { hasText: "Élèves admis au CEE" }).waitFor();
  assert.equal(await page.locator(".papier-notes tbody tr").count(), 2);
  await capture("184-examens-nationaux-liste");
  await page.emulateMedia({ media: null });
  // La fiche de l'élève garde son résultat.
  await ligneNat(admisUn).locator(".moyennes-ligne").click();
  await ligneNat(admisUn).getByRole("button", { name: "Fiche" }).click();
  await page.locator(".parcours-examen", { hasText: "au CEE · Bien" }).waitFor();
  await capture("185-fiche-examen");
  await menu.getByRole("button", { name: "Aujourd'hui" }).click();
  await page.locator(".carte", { hasText: "à réinscrire" }).waitFor();
  assert.equal(await page.locator(".carte", { hasText: "résultat d'examen national" }).count(), 0, "la carte est tombée à zéro");
  await page.unroute("**/bureau/examens_nationaux**");
  await page.unroute("**/bureau/aujourdhui");
  etape("examens nationaux : deux admis cochés, un relevé recopié, un non admis (et son retour), la liste imprimée");

  // 33. « Classes et programme » (D-091) : les classes reprises, deux ouvertes, une retirée ; la
  // feuille d'un niveau.
  await menu.getByRole("button", { name: "Réglages", exact: true }).click();
  await menu.getByRole("button", { name: "Classes et programme" }).click();
  await page.getByRole("heading", { name: "Classes et programme" }).waitFor();
  await page.locator(".classes-ligne", { hasText: "CM2 A" }).waitFor();
  assert.equal(await page.locator(".jauge").count(), 0, "sans salle, aucune place inventée");
  await capture("100-classes");
  await page.getByLabel("Année", { exact: true }).selectOption({ label: "2027-2028" });
  await page.locator(".classes-reprendre").waitFor();
  await capture("101-classes-reprendre");
  await page.locator(".classes-reprendre button").click();
  await page.locator(".bandeau-fait", { hasText: "de 2026-2027." }).waitFor();
  await page.getByRole("button", { name: "Ouvrir des classes" }).click();
  await page.locator("#classe-niveau").selectOption({ label: "CM1" });
  await page.getByRole("button", { name: "2", exact: true }).click();
  await page.locator("#classe-nom-1").fill("CM1 Bleu");
  await capture("102-classes-ouvrir");
  await page.getByRole("button", { name: "Ouvrir ces 2 classes" }).click();
  await page.locator(".bandeau-fait", { hasText: "CM1 A et CM1 Bleu sont ouvertes." }).waitFor();
  await page.getByRole("button", { name: "Modifier CM1 A" }).click();
  await page.locator("#classe-nom").fill("CM1 Bleu");
  await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
  await page.getByRole("alert").waitFor();
  await page.locator("#classe-nom").fill("CM1 Vert");
  await page.locator("#classe-titulaire").selectOption({ index: 1 });
  await page.locator("form.annee-panneau").scrollIntoViewIfNeeded();
  await capture("103-classe-modifier");
  await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
  await page.locator(".bandeau-fait", { hasText: "CM1 Vert est enregistrée." }).waitFor();
  await page.locator(".classes-ligne", { hasText: "CM1 Vert" }).getByText("titulaire").waitFor();
  await page.getByRole("button", { name: "Retirer CM1 Bleu" }).click();
  await page.locator("form.annee-panneau .principal").click();
  await page.locator(".bandeau-fait", { hasText: "Classe retirée." }).waitFor();
  assert.equal(await page.locator(".classes-ligne", { hasText: "CM1 Bleu" }).count(), 0);
  // Le programme : partir d'un autre niveau, corriger, ne pas perdre sa saisie.
  await page.locator(".onglet", { hasText: "Programme" }).click();
  await page.locator(".prog-ligne").first().waitFor();
  const coefficient = page.locator(".prog-ligne input").first();
  await coefficient.fill("abc");
  await page.getByRole("button", { name: "Enregistrer le programme" }).click();
  await page.getByRole("alert").waitFor();
  await page.getByLabel("Coefficient de Mathématiques").fill("5");
  await coefficient.fill("");
  await page.getByLabel("Heures de Mathématiques").fill("6,5");
  await page.locator(".prog-niveau", { hasText: "CM2" }).click();
  await page.locator(".prog-garder").waitFor();
  await page.getByRole("button", { name: "Rester ici" }).click();
  await page.getByRole("button", { name: "Enregistrer le programme" }).click();
  await page.locator(".bandeau-fait", { hasText: "1 matière ajoutée." }).waitFor();
  await page.locator(".prog-niveau", { hasText: "CE2" }).click();
  await page.locator(".prog-modele select").selectOption({ label: "CM1" });
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("104-programme");
  await page.getByRole("button", { name: "Annuler les changements" }).click();
  await page.locator(".prog-barre").waitFor({ state: "detached" });
  await page.getByLabel("Année", { exact: true }).selectOption({ label: "2026-2027" });
  await page.locator(".prog-niveau.actif", { hasText: "CM2" }).waitFor();
  await page.locator(".info", { hasText: "ils gardent leurs coefficients" }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("105-programme-bulletins-faits");
  await page.locator(".onglet", { hasText: "Classes" }).click();
  // Une classe de plus : ses matières attendent un enseignant ; retirée, plus rien n'est réclamé.
  await page.locator(".classes-ligne", { hasText: "CM2 B" }).waitFor();
  assert.equal(await page.getByRole("button", { name: "Dire qui enseigne" }).count(), 0, "chaque matière a son enseignant");
  await page.getByRole("button", { name: "Ouvrir des classes" }).click();
  await page.locator("#classe-niveau").selectOption({ label: "CM2" });
  await page.getByRole("button", { name: "Ouvrir la classe" }).click();
  await page.getByRole("button", { name: "Dire qui enseigne" }).click();
  await page.getByRole("heading", { name: "Construire l'emploi du temps" }).waitFor();
  await page.getByText("matières sans enseignant").first().waitFor();
  await menu.getByRole("button", { name: "Réglages", exact: true }).click();
  await menu.getByRole("button", { name: "Classes et programme" }).click();
  await page.getByRole("button", { name: "Retirer CM2 C" }).click();
  await page.locator("form.annee-panneau .principal").click();
  await page.locator(".bandeau-fait", { hasText: "Classe retirée." }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  etape("classes : reprises, deux ouvertes, nom en double refusé, une retirée ; programme rempli sans perdre la saisie");

  // 34. « Jours sans cours » (D-092) : les fêtes proposées, un empêchement, un doublon refusé.
  await menu.getByRole("button", { name: "Réglages", exact: true }).click();
  await menu.getByRole("button", { name: "Jours sans cours" }).click();
  await page.getByRole("heading", { name: "Jours sans cours", exact: true }).waitFor();
  // Poste lent : tant que l'autre année se lit, on n'ouvre pas les dates de l'ancienne (E-167).
  await page.route("**/bureau/jours", async (r) => {
    await page.waitForTimeout(1500);
    await r.continue();
  });
  await page.getByLabel("Année", { exact: true }).selectOption({ label: "2027-2028" });
  await page.getByText("Aucun jour sans cours pour cette année.").waitFor();
  await page.getByRole("button", { name: "Les voir et les ajouter" }).click();
  await page.locator(".jours-proposes input").first().waitFor();
  await page.unroute("**/bureau/jours");
  await page.getByLabel("Premier jour de Tabaski").fill("2028-05-05");
  assert.equal(await page.getByLabel("Dernier jour de Tabaski").inputValue(), "2028-05-05", "la fin suit le début");
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("106-jours-proposes");
  await page.getByRole("button", { name: /Ajouter ces \d+ dates/ }).click();
  await page.locator(".bandeau-fait", { hasText: "déclarations ajoutées." }).waitFor();
  await page.locator(".jours-ligne", { hasText: "Tabaski" }).getByText("Le vendredi 5 mai 2028").waitFor();
  await page.getByRole("button", { name: "Déclarer un jour sans cours" }).click();
  await page.getByRole("button", { name: "Vacances", exact: true }).click();
  await page.locator("#jour-libelle").fill("Vacances de Noël");
  await page.locator("#jour-debut").fill("2027-12-18");
  await page.locator("#jour-fin").fill("2028-01-02");
  await page.locator("form.annee-panneau").scrollIntoViewIfNeeded();
  await capture("107-jour-declarer");
  await page.getByRole("button", { name: "Déclarer", exact: true }).click();
  await page.locator(".bandeau-fait", { hasText: "Vacances de Noël : c'est noté." }).waitFor();
  await page.getByRole("button", { name: "Écrire aux parents" }).waitFor();
  await capture("108-jours");
  await page.getByRole("button", { name: "Déclarer un jour sans cours" }).click();
  await page.locator("#jour-libelle").fill("tabaski");
  await page.locator("#jour-debut").fill("2028-05-05");
  await page.getByRole("button", { name: "Déclarer", exact: true }).click();
  await page.getByRole("alert").filter({ hasText: "est déjà déclaré à ces dates" }).waitFor();
  await page.getByRole("button", { name: "Annuler", exact: true }).click();
  await page.getByRole("button", { name: "Modifier Tabaski" }).click();
  await page.getByRole("button", { name: "Matin", exact: true }).click();
  await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
  await page.locator(".jours-ligne", { hasText: "Tabaski" }).getByText("le matin seulement").waitFor();
  await page.getByRole("button", { name: "Retirer Tabaski" }).click();
  await page.locator("form.annee-panneau .principal").click();
  await page.locator(".bandeau-fait", { hasText: "Déclaration retirée." }).waitFor();
  assert.equal(await page.locator(".jours-ligne", { hasText: "Tabaski" }).count(), 0);
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  etape("jours sans cours : fêtes proposées ajoutées, vacances déclarées, doublon refusé, un jour corrigé puis retiré");

  // 35. « L'école » (D-093) : le lieu, un cycle ajouté puis retiré, des salles, un nom corrigé.
  await menu.getByRole("button", { name: "Réglages", exact: true }).click();
  await menu.getByRole("button", { name: "L'école", exact: true }).click();
  await page.getByRole("heading", { name: "L'école", exact: true }).waitFor();
  await page.getByRole("button", { name: /Situer l'école|Changer le lieu/ }).click();
  await page.locator("#ecole-region").selectOption("Boké");
  await page.locator("#ecole-commune").selectOption("Boffa");
  assert.equal(await page.locator("#ecole-quartier").inputValue() !== "", true, "un seul quartier : choisi d'office");
  await page.locator("#ecole-region").selectOption("Conakry");
  await page.locator("#ecole-commune").selectOption("Ratoma");
  await page.locator("#ecole-quartier").selectOption({ label: "Hamdallaye" });
  await capture("109-ecole-situer");
  await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
  await page.getByText("Hamdallaye, Ratoma, Conakry").waitFor();
  await page.getByRole("button", { name: "Ajouter Préscolaire" }).click();
  await page.locator(".bandeau-fait", { hasText: "Préscolaire : l'école le propose." }).waitFor();
  await page.locator(".bandeau-fait").getByRole("button", { name: "Poser ses périodes" }).waitFor();
  await page.getByRole("button", { name: "Retirer Préscolaire" }).click();
  await page.locator("form.annee-panneau .principal").click();
  await page.locator(".bandeau-fait", { hasText: "Préscolaire : l'école ne le propose plus." }).waitFor();
  await page.getByRole("button", { name: "Retirer Primaire" }).click();
  await page.getByText("Il ne se retire pas maintenant.").waitFor();
  await page.getByRole("button", { name: "Fermer", exact: true }).click();
  await page.getByRole("button", { name: "Ajouter des salles" }).click();
  for (let i = 0; i < 3; i++) await page.getByRole("button", { name: "Une de plus" }).click();
  await page.locator("#salle-places").fill("50");
  const nomSalle = await page.getByLabel("Nom de la salle 1", { exact: true }).inputValue();
  await page.locator("form.annee-panneau").scrollIntoViewIfNeeded();
  await capture("110-ecole-salles");
  await page.getByRole("button", { name: "Ajouter ces 4 salles" }).click();
  await page.locator(".bandeau-fait", { hasText: "4 salles ajoutées." }).waitFor();
  await page.getByRole("button", { name: "Ajouter des salles" }).click();
  await page.getByLabel("Nom de la salle 1", { exact: true }).fill(nomSalle.toUpperCase());
  await page.getByRole("button", { name: "Ajouter", exact: true }).click();
  await page.getByRole("alert").filter({ hasText: "Une salle s'appelle déjà" }).waitFor();
  await page.getByRole("button", { name: "Laboratoire", exact: true }).click();
  await page.getByRole("button", { name: "Ajouter", exact: true }).click();
  await page.locator(".bandeau-fait", { hasText: "1 salle ajoutée." }).waitFor();
  await page.getByRole("button", { name: "Modifier Laboratoire" }).click();
  await page.locator("#salle-nom").fill("Labo de chimie");
  await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
  await page.locator(".bandeau-fait", { hasText: "Labo de chimie est enregistrée." }).waitFor();
  await page.getByRole("button", { name: `Retirer ${nomSalle}`, exact: true }).click();
  await page.locator("form.annee-panneau .principal").click();
  await page.locator(".bandeau-fait", { hasText: "Salle retirée." }).waitFor();
  const nomEcole = await page.locator(".ecole-nom").innerText();
  await page.getByRole("button", { name: "Corriger", exact: true }).click();
  await page.locator("#ecole-nom").fill(`${nomEcole} 2`);
  await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
  await page.locator(".nom-ecole", { hasText: `${nomEcole} 2` }).waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("111-ecole");
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  etape("l'école : située, cycle ajouté puis retiré, salles ajoutées, corrigées et retirées, nom corrigé");

  // La salle donnée à une classe : ses places se lisent sur une barre (D-104).
  await menu.getByRole("button", { name: "Classes et programme" }).click();
  await page.getByRole("button", { name: "Modifier CM2 A" }).click();
  const avecPlaces = page.locator("#classe-salle option", { hasText: "50 places" }).first();
  await page.locator("#classe-salle").selectOption(await avecPlaces.getAttribute("value"));
  await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
  const placesCM2 = page.locator(".classes-ligne", { hasText: "CM2 A" }).locator(".jauge", { hasText: "places libres sur 50" });
  await placesCM2.waitFor();
  assert.ok((await placesCM2.locator(".jauge-trait > span").boundingBox()).width > 1, "la barre se remplit");
  await capture("111-classes-places");

  // 36. « Personnel » (D-094) : ajouter, code remis et utilisé, rôles, départ et retour.
  await menu.getByRole("button", { name: "Réglages", exact: true }).click();
  await menu.getByRole("button", { name: "Personnel", exact: true }).click();
  await page.getByRole("heading", { name: "Personnel", exact: true }).waitFor();
  await page.locator(".personnel-ligne").first().waitFor();
  await capture("112-personnel");
  const personne = (nom) => page.locator(".personnel-ligne", { hasText: nom });
  await page.getByRole("button", { name: "Ajouter une personne" }).click();
  await page.locator("#personne-nom").fill("Sow");
  await page.locator("#personne-prenom").fill("Binta");
  await page.locator(".personnel-role", { hasText: "Secrétaire" }).click();
  assert.equal(await page.locator("#personne-matricule").count(), 0, "matricule : pour un enseignant seulement");
  await page.locator(".personnel-role", { hasText: "Enseignant" }).click();
  await page.locator("#personne-telephone").fill("622 00 08 01");
  await page.getByRole("button", { name: "Femme", exact: true }).click();
  assert.ok(await page.getByLabel("Se connecte à l'application").isChecked(), "une secrétaire a un compte");
  await page.locator("form.annee-panneau").scrollIntoViewIfNeeded();
  await capture("113-personnel-ajouter");
  await page.getByRole("button", { name: "Ajouter", exact: true }).click();
  await page.locator(".personnel-remise").waitFor();
  const codeRemis = await page.locator(".personnel-code").innerText();
  assert.match(codeRemis, /^\S{4} \S{4}$/, "un code lisible");
  await capture("114-personnel-code");
  await personne("SOW").getByText("Enseignante · Secrétaire").waitFor();
  // Le même nom : signalé, puis confirmé ; sans compte.
  await page.getByRole("button", { name: "Ajouter une personne" }).click();
  await page.locator("#personne-nom").fill("SOW");
  await page.locator("#personne-prenom").fill("binta");
  await page.locator(".personnel-role", { hasText: "Enseignant" }).click();
  await page.getByRole("button", { name: "Ajouter", exact: true }).click();
  await page.getByRole("alert").filter({ hasText: "est déjà dans la liste" }).waitFor();
  await page.locator("#personne-nom").fill("Keïta");
  await page.getByRole("button", { name: "Ajouter", exact: true }).click();
  await page.locator(".bandeau-fait", { hasText: "est dans la liste." }).waitFor();
  assert.equal(await page.locator(".personnel-remise").count(), 0, "le code n'est montré qu'une fois");
  // Chercher, changer les rôles, corriger, partir, revenir.
  await page.locator("#chercher-personne").fill("sow");
  await page.locator(".pied-liste", { hasText: "1 à 1 sur 1 personne" }).waitFor();
  await personne("SOW").locator(".personnel-tete").click();
  await page.getByRole("button", { name: "Changer ses rôles" }).click();
  await page.locator(".personnel-role", { hasText: "Secrétaire" }).click();
  await page.locator(".personnel-role", { hasText: "Surveillant" }).click();
  await capture("115-personnel-roles");
  await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
  await page.locator(".bandeau-fait", { hasText: "C'est changé" }).waitFor();
  await personne("SOW").getByText("Enseignante · Surveillant").waitFor();
  await page.getByRole("button", { name: "Effacer les filtres" }).click();
  await personne("KEÏTA").locator(".personnel-tete").click();
  await page.getByRole("button", { name: "Noter son départ" }).click();
  await capture("116-personnel-depart");
  await page.locator("form.annee-panneau .principal").click();
  await page.locator(".bandeau-fait", { hasText: "Son départ est noté." }).waitFor();
  await page.locator(".carte-filtre", { hasText: "Partis" }).click();
  await personne("KEÏTA").locator(".personnel-tete").click();
  await page.getByRole("button", { name: "Noter son retour" }).click();
  await page.locator("form.annee-panneau .principal").click();
  await page.locator(".bandeau-fait", { hasText: "De retour dans l'école" }).waitFor();
  await page.locator(".carte-filtre", { hasText: "Tous" }).click();
  await personne("KEÏTA").locator(".personnel-tete").click();
  await page.getByRole("button", { name: "Lui ouvrir un compte" }).click();
  await page.locator("#personne-identifiant").fill("622 00 08 01");
  await page.getByRole("button", { name: "Ouvrir son compte" }).click();
  await page.getByRole("alert").filter({ hasText: "ouvre déjà le compte" }).waitFor();
  await page.getByRole("button", { name: "Oui, la même personne" }).waitFor();
  await page.getByRole("button", { name: "Annuler", exact: true }).click();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  // La personne entre avec son code et choisit son mot de passe.
  await deconnecter();
  await page.getByRole("button", { name: "J'ai un code : première connexion" }).click();
  await page.getByLabel("Identifiant").fill("622 00 08 01");
  await page.getByLabel("Code remis par l'école").fill("AAAA AAAA");
  await page.getByLabel("Nouveau mot de passe").fill("harmattan26");
  await page.getByLabel("Le même, encore une fois").fill("harmattan26");
  await page.getByRole("button", { name: "Entrer" }).click();
  await page.getByRole("alert").filter({ hasText: "Code d'activation incorrect." }).waitFor();
  await page.getByLabel("Code remis par l'école").fill(codeRemis.toLowerCase());
  await capture("117-premiere-connexion");
  await page.getByRole("button", { name: "Entrer" }).click();
  await page.getByRole("heading", { name: /^Bonjour / }).waitFor();
  await deconnecter();
  await page.getByLabel("Identifiant").fill(identifiant);
  await page.getByLabel("Mot de passe").fill(motDePasse);
  await page.getByRole("button", { name: "Entrer" }).click();
  await page.getByRole("heading", { name: /^Bonjour / }).waitFor();
  etape("personnel : ajouts, homonyme signalé, code remis et utilisé, rôles changés, départ et retour");

  // 37. « Droits particuliers » (D-095) : un rôle réglé puis rendu à l'habitude, une fonction créée.
  await menu.getByRole("button", { name: "Réglages", exact: true }).click();
  await menu.getByRole("button", { name: "Droits particuliers" }).click();
  await page.getByRole("heading", { name: "Droits particuliers" }).waitFor();
  const carteRole = (nom) => page.locator(".droits-carte").filter({ has: page.getByText(nom, { exact: true }) });
  const sujet = (nom) => page.locator(".droits-groupe summary", { hasText: nom }).click();
  const droit = (nom) => page.locator(".droits-droit", { hasText: nom });
  await carteRole("Directeur").click();
  await page.getByText("Le directeur peut tout faire").waitFor();
  await sujet("Argent");
  assert.ok(await droit("Annuler un paiement").isDisabled(), "le directeur ne se règle pas");
  await page.getByRole("button", { name: "Tous les rôles" }).click();
  await carteRole("Secrétaire").click();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("124-droits-role-plie");
  await sujet("Notes");
  await sujet("Argent");
  await droit("Clôturer une période").click();
  await droit("Encaisser et remettre un reçu").click();
  assert.ok(await droit("Encaisser et remettre un reçu").isVisible(), "cocher ne referme pas le sujet");
  await droit("Encaisser et remettre un reçu").scrollIntoViewIfNeeded();
  await page.waitForTimeout(250);
  await capture("119-droits-role");
  await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
  await page.locator(".bandeau-fait", { hasText: "1 droit ajouté, 1 droit retiré." }).waitFor();
  await carteRole("Secrétaire").getByText("2 changements").waitFor();
  await page.getByRole("button", { name: "Créer une fonction" }).click();
  await page.locator("#fonction-nom").fill("Secrétaire");
  await page.getByRole("button", { name: "Créer", exact: true }).click();
  await page.getByRole("alert").filter({ hasText: "Ce nom est déjà" }).waitFor();
  await page.locator("#fonction-nom").fill("Économe");
  await page.getByRole("button", { name: "Comptable", exact: true }).click();
  await page.locator("form.annee-panneau").scrollIntoViewIfNeeded();
  await capture("120-droits-creer");
  await page.getByRole("button", { name: "Créer", exact: true }).click();
  await page.locator(".bandeau-fait", { hasText: "La fonction est créée." }).waitFor();
  await sujet("Argent");
  await droit("Accorder une réduction").click();
  await capture("121-droits-fonction");
  await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
  await carteRole("Économe").waitFor();
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("118-droits");
  await page.getByRole("heading", { name: "Derniers changements" }).scrollIntoViewIfNeeded();
  await capture("122-droits-histoire");
  await carteRole("Parent").click();
  await droit("Voir les notes").waitFor();
  assert.equal(await droit("Annuler un paiement").count(), 0, "un parent : le portail seulement");
  await capture("123-droits-parent");
  await page.getByRole("button", { name: "Tous les rôles" }).click();
  await carteRole("Secrétaire").click();
  await page.getByRole("button", { name: "Revenir au réglage habituel" }).click();
  await page.locator("form.annee-panneau .principal").click();
  await carteRole("Secrétaire").getByText("Réglage habituel").waitFor();
  await carteRole("Économe").click();
  await page.getByRole("button", { name: "Renommer" }).click();
  await page.locator("#fonction-nom").fill("Intendant");
  await page.locator("form.annee-panneau .principal").click();
  await page.getByRole("heading", { name: "Intendant" }).waitFor();
  await page.getByRole("button", { name: "Retirer la fonction" }).click();
  await page.locator("form.annee-panneau .principal").click();
  await page.locator(".bandeau-fait", { hasText: "La fonction est retirée." }).waitFor();
  assert.equal(await carteRole("Intendant").count(), 0);
  assert.doesNotMatch(await page.locator("body").innerText(), /[a-z]+\.[a-z]+_|[0-9a-f]{8}-[0-9a-f]{4}-/, "ni code ni identifiant visible");
  etape("droits particuliers : rôle réglé et rendu à l'habitude, fonction créée, renommée, retirée");

  // 38. « Synchronisation » (D-096) : pas relié, clé refusée, relié, rien à envoyer ; puis le cloud s'arrête.
  await menu.getByRole("button", { name: "Synchronisation" }).click();
  await page.getByRole("heading", { name: "Pas encore relié au cloud" }).waitFor();
  await capture("125-synchro-pas-relie");
  await page.getByRole("button", { name: "Relier au cloud…" }).click();
  await page.locator("#synchro-adresse").fill(process.env.PIGMENT_CLOUD);
  await page.locator("#synchro-cle").fill("a".repeat(64));
  await page.getByRole("button", { name: "Relier", exact: true }).click();
  await page.getByText("Le cloud ne connaît pas cette clé.").waitFor();
  await page.locator("form.annee-panneau").scrollIntoViewIfNeeded();
  await capture("126-synchro-cle-refusee");
  await page.locator("#synchro-cle").fill(process.env.PIGMENT_CLOUD_CLE);
  await page.getByRole("button", { name: "Relier", exact: true }).click();
  await page.locator(".bandeau-fait", { hasText: "L'école est reliée au cloud." }).waitFor({ timeout: 30000 });
  await page.getByRole("heading", { name: "Tout est à jour" }).waitFor({ timeout: 30000 });
  await page.evaluate(() => window.scrollTo(0, 0));
  await capture("127-synchro-a-jour");
  assert.ok(!(await page.locator("body").innerText()).includes(process.env.PIGMENT_CLOUD_CLE), "la clé ne se revoit pas");
  process.kill(Number(process.env.PIGMENT_CLOUD_PID));
  await page.waitForTimeout(500);
  await page.getByRole("button", { name: "Synchroniser maintenant" }).click();
  await page.getByRole("heading", { name: "Le cloud n'est pas joignable" }).waitFor();
  await capture("128-synchro-sans-internet");
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  etape("synchronisation : clé refusée, école reliée, tout envoyé, coupure dite calmement");

  // 38 bis. « Préparer l'année » (D-107) : la carte du jour l'ouvre ; « Continuer » mène au bon
  //     endroit, chaque étape à sa rubrique, et l'on revient toujours à la liste.
  const assistant = async () => {
    await page.getByRole("heading", { name: "Préparer l'année" }).waitFor();
    await page.locator(".rentree-chapitre").first().waitFor();
  };
  const etapeRentree = (code) => page.locator(`[data-etape="${code}"]`);
  const revenir = async () => {
    await page.locator(".rentree-retour").click();
    await assistant();
  };
  await menu.getByRole("button", { name: "Aujourd'hui" }).click();
  await page.locator('.carte[data-carte="rentree"]', { hasText: /étapes? faites? sur \d+\. Ensuite : / }).click();
  await assistant();
  await page.locator(".bandeau", { hasText: "2026-2027" }).waitFor();
  assert.equal(await page.locator(".rentree-chapitre").count(), 7);
  assert.equal(await page.locator(".rentree-etat.suivante").count(), 1, "une seule étape montrée ensuite");
  assert.equal(await page.locator(".rentree-etape.retenue .lucide-chevron-right").count(), 0);
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  await capture("186-rentree");
  const ensuite = await page.locator(".rentree-suite strong").innerText();
  await page.getByRole("button", { name: "Continuer" }).click();
  await page.locator(".rentree-retour").waitFor();
  assert.notEqual(await page.locator("main h1").first().innerText(), "Préparer l'année");
  // Démarrer arrive sur sa fenêtre : la fermer avant de revenir.
  const fermeture = page.locator(".fenetre-fermer");
  if (/^(Ouvrir|Démarrer|Clôturer) /.test(ensuite)) await fermeture.waitFor();
  await capture("187-rentree-continuer");
  if (await fermeture.count()) await fermeture.click();
  await revenir();
  await etapeRentree("programme").getByRole("button").click();
  await page.locator(".onglet.actif", { hasText: "Programme" }).waitFor();
  await revenir();
  await etapeRentree("jours").getByRole("button").click();
  await page.getByRole("heading", { name: "Jours sans cours" }).waitFor();
  await revenir();
  // Le menu, lui, n'emporte pas le retour.
  await menu.getByRole("button", { name: "Réglages", exact: true }).click();
  await page.locator(".rentree-retour").waitFor({ state: "detached" });
  etape(`préparer l'année : ensuite « ${ensuite} », chaque étape à sa rubrique, retour`);

  // 38 ter. « Importer une liste » (D-108) : un vrai classeur (un titre, trois feuilles, des
  //     trous), corrigé sur place, inscrit d'un geste ; la feuille suivante ; puis tout s'annule.
  const lignes = page.locator('ul[aria-label="Élèves du fichier"] > li');
  const ligneDuFichier = (n) => page.locator(`[data-ligne="${n}"]`);
  const carteImport = (nom) => page.locator(".carte-filtre", { hasText: nom });
  await menu.getByRole("button", { name: "Élèves", exact: true }).click();
  await menu.getByRole("button", { name: "Importer une liste" }).click();
  await page.getByRole("heading", { name: "Importer une liste · 2026-2027" }).waitFor();
  await page.getByText("Date de naissance", { exact: true }).waitFor();
  await capture("190-importer");
  await page.locator('input[type="file"]').setInputFiles({ name: "vide.csv", mimeType: "text/csv", buffer: Buffer.from("Article;Prix\nCraie;500\n") });
  await page.locator(".refus").waitFor();
  await capture("191-importer-pas-une-liste");
  await page.locator('input[type="file"]').setInputFiles(new URL("nouveaux-eleves.xlsx", import.meta.url).pathname);
  await page.getByRole("heading", { name: "nouveaux-eleves.xlsx", exact: true }).waitFor();
  await page.locator(".bandeau", { hasText: "12 élèves lus pour 2026-2027" }).waitFor();
  assert.equal(await page.locator(".refus").count(), 0, "le refus d'avant s'efface");
  await page.waitForTimeout(150);
  await capture("192-importer-controle");
  await page.locator(".imp-classe", { hasText: "CM2 C" }).locator("select").selectOption({ label: "CM2 B" });
  await page.locator(".imp-classe", { hasText: "CM2 C" }).waitFor({ state: "detached" });
  // Le sexe manque souvent : un appui, sans ouvrir la ligne.
  await ligneDuFichier(7).getByRole("radio", { name: "Fille" }).click();
  await ligneDuFichier(7).locator(".pastille.bon").waitFor();
  await carteImport("À corriger").click();
  await ligneDuFichier(15).getByRole("radio", { name: "Fille" }).click();
  await carteImport("À corriger").waitFor({ state: "detached" });
  await ligneDuFichier(10).locator(".moyennes-ligne").click();
  await page.locator("#case-telephone").fill("622 12 13 14");
  await capture("193-importer-corriger");
  await page.getByRole("button", { name: "Corriger", exact: true }).click();
  await ligneDuFichier(10).locator(".pastille.bon").waitFor();
  await ligneDuFichier(16).locator(".moyennes-ligne").click();
  await page.getByRole("button", { name: "Laisser de côté" }).click();
  await ligneDuFichier(16).getByText("Laissé de côté").waitFor();
  await page.locator(".reins-barre", { hasText: "9 élèves à inscrire sur 12" }).waitFor();
  //     Fermer prévient ; aller voir un autre écran (créer une classe) ne perd rien.
  await page.getByRole("button", { name: "Fermer", exact: true }).click();
  await page.getByRole("heading", { name: "Fermer cette liste ?" }).waitFor();
  await capture("194-importer-fermer");
  await page.getByRole("button", { name: "Continuer la liste" }).click();
  await menu.getByRole("button", { name: "Liste des élèves" }).click();
  await page.locator(".reins-barre", { hasText: "à inscrire" }).waitFor({ state: "detached" });
  await menu.getByRole("button", { name: "Importer une liste" }).click();
  await page.locator(".reins-barre", { hasText: "9 élèves à inscrire sur 12" }).waitFor();
  await carteImport("De côté").click();
  await ligneDuFichier(14).getByText("En double").waitFor();
  await ligneDuFichier(8).getByText("Déjà inscrit").waitFor();
  await capture("194-importer-de-cote");
  await page.getByRole("button", { name: "Inscrire…" }).click();
  await page.getByRole("heading", { name: "Inscrire 9 élèves en 2026-2027 ?" }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  await capture("195-importer-confirmer");
  await page.getByRole("button", { name: "Inscrire 9 élèves" }).click();
  await page.getByRole("heading", { name: "9 élèves inscrits en 2026-2027." }).waitFor();
  await capture("196-importer-fait");
  await page.getByRole("button", { name: "Feuille suivante : CM2 B" }).click();
  await page.locator(".bandeau", { hasText: /(^|\D)2 élèves lus pour 2026-2027/ }).waitFor();
  assert.equal(await lignes.count(), 2, "les réponses de l'autre feuille n'y viennent pas");
  await page.getByRole("button", { name: "Inscrire…" }).click();
  await page.getByRole("button", { name: "Inscrire 2 élèves" }).click();
  await page.getByRole("heading", { name: "2 élèves inscrits en 2026-2027." }).waitFor();
  //     Tout est inscrit : au retour, plus de liste en cours.
  await menu.getByRole("button", { name: "Liste des élèves" }).click();
  await page.getByRole("heading", { name: "2 élèves inscrits en 2026-2027." }).waitFor({ state: "detached" });
  await menu.getByRole("button", { name: "Importer une liste" }).click();
  await page.getByRole("heading", { name: "Importer une liste · 2026-2027" }).waitFor();
  //     Le même fichier relu : chacun est déjà inscrit, personne ne l'est deux fois.
  await page.locator('input[type="file"]').setInputFiles(new URL("nouveaux-eleves.xlsx", import.meta.url).pathname);
  await carteImport("De côté").waitFor();
  await page.locator(".reins-barre", { hasText: "1 élève à inscrire sur 12" }).waitFor(); // celui qu'on avait laissé
  await page.getByRole("button", { name: "Fermer", exact: true }).click();
  const listes = page.locator(".imp-listes li");
  await listes.nth(1).waitFor();
  await page.locator(".imp-listes").scrollIntoViewIfNeeded();
  await capture("197-importer-listes");
  for (const [n, feuille] of [[2, "CM2 B"], [9, "CM2"]]) {
    await page.getByRole("button", { name: `Annuler nouveaux-eleves.xlsx · feuille ${feuille}`, exact: true }).click();
    await page.getByRole("heading", { name: `Annuler nouveaux-eleves.xlsx · feuille ${feuille} ?` }).waitFor();
    if (n === 9) await capture("198-importer-annuler");
    await page.getByRole("button", { name: `Retirer ${n} élèves` }).click();
    await page.locator(".bandeau-fait", { hasText: `${n} élèves retirés.` }).waitFor();
  }
  assert.equal(await listes.filter({ hasText: "Annulée" }).count(), 2);
  await capture("199-importer-annulee");
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  etape("importer une liste : lue, corrigée sur place, 9 puis 2 élèves inscrits, relue sans doubler, annulée");

  // 38 quater. « Départs et exeats » (D-109) : depuis la fiche, un exeat fait, imprimé, son dossier
  //     enregistré, puis annulé ; une élève qui ne vient plus, notée partie, puis de retour.
  const departs = page.waitForRequest("**/bureau/departs");
  await menu.getByRole("button", { name: "Élèves", exact: true }).click();
  await menu.getByRole("button", { name: "Départs et exeats" }).click();
  const jetonDeparts = (await departs).headers().authorization;
  await page.locator(".bandeau", { hasText: "Aucun départ en 2026-2027." }).waitFor();
  await capture("200-departs");
  const moteurDit = async (chemin, corps) => {
    const r = await page.request.post(url + chemin, { headers: { authorization: jetonDeparts, "x-heure-appareil": new Date().toISOString() }, data: corps });
    assert.ok(r.ok(), await r.text());
    return r.json();
  };
  //     Depuis sa fiche : « Noter son départ », dans une autre école.
  await menu.getByRole("button", { name: "Liste des élèves" }).click();
  await page.locator('.ligne-eleve[data-eleve^="DIALLO"]').first().click();
  await page.getByRole("button", { name: "Noter son départ" }).click();
  const autreEcole = page.getByRole("radio", { name: /part dans une autre école/ });
  await autreEcole.waitFor();
  assert.equal(await page.locator(".fenetre .principal").isDisabled(), true, "rien n'est choisi d'avance");
  await capture("201-depart-noter");
  await autreEcole.click();
  await page.locator("#depart-ecole").fill("École primaire de Kankan");
  await page.locator("#depart-motif").fill("Mutation du père");
  await capture("202-depart-exeat");
  await page.getByRole("button", { name: "Faire l'exeat" }).click();
  await page.getByRole("button", { name: "Imprimer l'exeat" }).waitFor();
  await page.locator(".depart-dossier", { hasText: "Jamais ses tuteurs" }).waitFor();
  await capture("203-depart-fiche");
  const code = await page.locator(".depart-lignes dt", { hasText: "Code" }).locator("+ dd").innerText();
  const recu = page.waitForEvent("download");
  await page.getByRole("button", { name: "Enregistrer le dossier" }).click();
  const fichier = await recu;
  assert.match(fichier.suggestedFilename(), /^Dossier DIALLO .* 2026-2027\.json$/);
  await page.locator(".depart-fait", { hasText: "Dossier enregistré" }).waitFor();
  const dossier = JSON.parse(await readFile(await fichier.path(), "utf8"));
  assert.equal(dossier.code, code);
  await page.evaluate(() => (window.print = () => {}));
  await page.getByRole("button", { name: "Imprimer l'exeat" }).click();
  await page.locator(".papier-exeat", { hasText: code }).waitFor({ state: "attached" });
  await page.emulateMedia({ media: "print" });
  await capture("204-exeat-imprime");
  await page.emulateMedia({ media: null });
  await faitVisible("Dossier enregistré");
  await capture("205-departs-liste");
  //     La recherche mène à son départ ; annuler demande pourquoi.
  await page.getByRole("button", { name: "Noter un départ" }).click();
  await page.locator("#eleve-depart").fill("diallo");
  const trouvee = page.locator(".ecrire-trouves button", { hasText: "partie le" });
  await trouvee.waitFor();
  const [champDepart, ligneDepart] = [await page.locator("#eleve-depart").boundingBox(), await trouvee.boundingBox()];
  assert.ok(ligneDepart.y - champDepart.y - champDepart.height < 60, "les élèves trouvés sont sous la recherche");
  await capture("210-depart-chercher");
  await trouvee.click();
  await page.getByRole("button", { name: "Annuler l'exeat" }).click();
  assert.equal(await page.locator(".fenetre .principal").isDisabled(), true, "un motif");
  await page.locator("#depart-annulation").fill("La famille reste");
  await capture("206-exeat-annuler");
  await page.getByRole("button", { name: "Annuler l'exeat" }).click();
  await page.locator(".bandeau-fait", { hasText: "est annulé." }).waitFor();
  await page.locator(".carte-filtre", { hasText: "Exeats" }).click();
  await page.locator(".depart-ligne", { hasText: "Exeat annulé" }).waitFor();
  //     Une élève absente à tous les appels depuis des jours (l'école décide après 2 jours).
  const delaiAbandon = async (jours) => {
    const { choisie: a } = await moteurDit("/bureau/annees", {});
    const { date_debut, date_fin, jours_de_repos } = a.regles;
    await moteurDit("/bureau/annees/dates", { annee: a.annee, version: a.version, parametres: { date_debut, date_fin, jours_de_repos, delai_abandon_jours: jours } });
  };
  await delaiAbandon(2);
  const deCM2A = (await moteurDit("/bureau/departs/chercher", { texte: "camara" }))[0];
  const classeCM2A = (await moteurDit("/bureau/classes_a_appeler", { le: "2026-11-03" })).lignes.find((l) => l.classe_nom === "CM2 A").classe;
  const absenteAussi = (jour, demi_journee, autres) =>
    moteurDit("/bureau/assiduite/faire_l_appel", {
      rattrapage: jour,
      demande: { classe: classeCM2A, demi_journee, manquants: [...autres, { inscription: deCM2A.inscription, type: "absence" }] },
    });
  for (const jour of ["2026-11-03", "2026-11-04", "2026-11-05"]) await absenteAussi(jour, "matin", []);
  //     D'autres étapes ont fait des appels récents où elle était là : absente à ceux-là aussi.
  const genres = { absent: "absence", retard: "retard", depart: "depart_anticipe" };
  for (let k = 0; k < 45; k++) {
    const jour = new Date(Date.now() - k * 86_400_000).toISOString().slice(0, 10);
    if (jour <= "2026-11-05") break;
    for (const demi_journee of ["matin", "apres_midi"]) {
      const f = await moteurDit("/bureau/feuille_d_appel", { classe: classeCM2A, date: jour, demi_journee });
      const elle = f.lignes.find((l) => l.inscription === deCM2A.inscription);
      if (!f.moments.find((m) => m.demi_journee === demi_journee)?.fait || !elle || elle.etat === "absent") continue;
      const autres = f.lignes
        .filter((l) => l.etat in genres && l.inscription !== deCM2A.inscription)
        .map(({ inscription, etat, minutes_retard, heure_depart }) => ({ inscription, type: genres[etat], minutes_retard, heure_depart }));
      await absenteAussi(jour, demi_journee, autres);
    }
  }
  await menu.getByRole("button", { name: "Aujourd'hui" }).click();
  await page.locator('.carte[data-carte="partis_sans_exeat"]').click();
  await page.locator(".carte-filtre.actif", { hasText: "À décider" }).waitFor();
  await capture("207-departs-a-decider");
  await page.locator(".depart-ligne", { hasText: "CAMARA" }).click();
  await page.locator(".depart-signal", { hasText: "d'absence de suite" }).waitFor();
  await page.getByRole("radio", { name: /arrête l'école/ }).click();
  await page.locator("#depart-motif").fill("Partie au village, d'après la voisine");
  await capture("208-depart-arret");
  await page.getByRole("button", { name: "Noter le départ" }).click();
  await page.locator(".bandeau-fait", { hasText: "est noté." }).waitFor();
  await page.locator(".carte-filtre", { hasText: "Ont arrêté" }).click();
  await page.locator(".depart-ligne", { hasText: "CAMARA" }).click();
  await page.getByRole("button", { name: "Faire son exeat" }).waitFor();
  await capture("209-arret-fiche");
  await page.getByRole("button", { name: "Annuler ce départ" }).click();
  await page.locator(".fenetre", { hasText: "retrouve son inscription" }).waitFor();
  await page.getByRole("button", { name: "Annuler ce départ" }).click();
  await page.locator(".bandeau-fait", { hasText: "est de nouveau inscrite." }).waitFor();
  await page.locator(".vide-liste", { hasText: "Aucun élève n'a arrêté l'école en 2026-2027." }).waitFor();
  await delaiAbandon(30);
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  etape("départs : exeat fait, imprimé, dossier enregistré, annulé ; un arrêt décidé, puis de retour");

  // 38 quinquies. « Recevoir un élève transféré » (D-110) : le dossier d'une élève d'une autre
  //     école, par un fichier ; un dossier qui rejoint une élève déjà inscrite ; revenir en arrière.
  //     Le dossier est celui de DIALLO, enregistré plus haut, rendu à une autre école et à un
  //     autre enfant.
  const autreDossier = (eleve, reste = {}) => ({
    ...dossier,
    code: `TR-${crypto.randomUUID().slice(0, 8).toUpperCase()}-2026-0007`,
    transfert: crypto.randomUUID(),
    ecole_origine: crypto.randomUUID(),
    ecole_origine_nom: "École primaire de Kankan",
    motif: "Mutation du père",
    ...reste,
    eleve: { ...dossier.eleve, id: crypto.randomUUID(), ...eleve },
  });
  const donner = (contenu, nom = "Dossier SYLLA Fatoumata 2026-2027.json") =>
    page.locator('.fenetre input[type="file"]').setInputFiles({
      name: nom,
      mimeType: "application/json",
      buffer: Buffer.from(typeof contenu === "string" ? contenu : JSON.stringify(contenu)),
    });
  const recevoir = () => page.getByRole("button", { name: "Recevoir un élève", exact: true }).click();
  await menu.getByRole("button", { name: "Recevoir un élève transféré" }).click();
  await page.locator(".bandeau", { hasText: "Aucun élève venu d'une autre école en 2026-2027" }).waitFor();
  await capture("211-arrivees");
  await recevoir();
  await page.getByRole("radio", { name: /Le fichier du dossier/ }).waitFor();
  await capture("212-arrivee-choix");
  //     Renoncer à choisir un fichier ne ferme pas la fenêtre.
  await page.locator('.fenetre input[type="file"]').evaluate((c) => c.dispatchEvent(new Event("cancel", { bubbles: true })));
  await page.getByRole("radio", { name: /Un papier, ou rien encore/ }).click();
  await page.locator(".depart-dossier", { hasText: "il rejoint l'élève déjà inscrit" }).waitFor();
  await capture("213-arrivee-papier");
  await donner("Nom;Prénom\nBah;Aïssatou", "liste.csv");
  await page.locator(".fenetre .refus", { hasText: "Ce fichier n'est pas le dossier d'un élève" }).waitFor();
  const parLeCode = page.getByRole("radio", { name: /Le code de l'exeat/ });
  if (await parLeCode.isEnabled()) {
    await parLeCode.click();
    await page.locator("#arrivee-code").fill("TR-00000000-2026-0001");
    await page.locator("#arrivee-nom").fill("Sylla");
    await page.getByRole("button", { name: "Chercher le dossier" }).click();
    await page.locator(".fenetre .refus").waitFor();
    await capture("214-arrivee-code");
  }
  const sylla = autreDossier({ nom: "Sylla", prenom: "Fatoumata", date_naissance: "2015-06-18", lieu_naissance: "Kankan" });
  await donner(sylla);
  await page.locator(".ecrire-eleve", { hasText: "SYLLA Fatoumata" }).waitFor();
  assert.equal(await page.locator(".semblables").count(), 0);
  await capture("215-arrivee-apercu");
  await page.locator("#contact-telephone").fill("620112233");
  await page.locator("#contact-nom").fill("Sylla");
  await page.locator("#contact-prenom").fill("Kadiatou");
  await page.locator("#contact-telephone").scrollIntoViewIfNeeded();
  await capture("216-arrivee-contact");
  await page.getByRole("button", { name: "Inscrire l'élève" }).click();
  await page.locator(".depart-fait", { hasText: "SYLLA Fatoumata est inscrite" }).waitFor();
  await page.locator(".arrivee-reste", { hasText: "Pas encore de classe." }).waitFor();
  await capture("217-arrivee-fiche");
  await page.locator(".fenetre-fermer").click();
  await page.locator(".depart-ligne", { hasText: "SYLLA" }).locator(".pastille", { hasText: "Classe à donner" }).waitFor();
  await capture("218-arrivees-liste");
  //     Le même fichier une seconde fois : son dossier, déjà là.
  await recevoir();
  await donner(sylla);
  await page.locator(".depart-signal", { hasText: "Ce dossier est déjà reçu" }).waitFor();
  await page.getByRole("button", { name: "Voir son dossier" }).click();
  //     Reçue par erreur : elle n'est plus inscrite ici.
  await page.getByRole("button", { name: "Retirer le dossier" }).click();
  await page.locator(".annulation", { hasText: "n'est plus inscrite ici cette année" }).waitFor();
  await page.getByRole("button", { name: "Retirer le dossier" }).click();
  await page.locator(".bandeau-fait", { hasText: "est retiré, et son inscription avec." }).waitFor();
  await page.locator(".vide-liste", { hasText: "Aucun élève venu d'une autre école" }).waitFor();
  //     DIALLO est déjà inscrite ici, sous une autre fiche : c'est la même élève.
  await recevoir();
  await donner(autreDossier({}));
  await page.locator(".semblables", { hasText: "DIALLO" }).waitFor();
  await capture("219-arrivee-semblable");
  await page.getByRole("button", { name: "C'est cet élève" }).first().click();
  await page.locator(".reinscription", { hasText: "Le dossier rejoint son inscription" }).waitFor();
  assert.equal(await page.locator("#arrivee-niveau").count(), 0, "sa place ne change pas");
  await capture("220-arrivee-rejoint");
  await page.getByRole("button", { name: "Ajouter le dossier" }).click();
  await page.locator(".depart-fait", { hasText: "a rejoint son inscription." }).waitFor();
  await capture("221-arrivee-rejointe");
  await page.getByRole("button", { name: "Retirer le dossier" }).click();
  await capture("222-arrivee-retirer");
  await page.getByRole("button", { name: "Retirer le dossier" }).click();
  await page.locator(".bandeau-fait", { hasText: "elle reste inscrite." }).waitFor();
  //     Le cloud a comparé le dossier à celui de l'ancienne école (ici, contrôle simulé).
  await recevoir();
  await donner(autreDossier({ nom: "Keita", prenom: "Sékou", sexe: "M", date_naissance: "2015-01-09" }));
  await page.locator(".ecrire-eleve", { hasText: "KEITA Sékou" }).waitFor();
  await page.getByRole("button", { name: "Inscrire l'élève" }).click();
  await page.locator(".arrivee-reste", { hasText: "Ensuite, sa classe." }).waitFor();
  await page.locator(".fenetre-fermer").click();
  arranger("un_controle_simule");
  await menu.getByRole("button", { name: "Aujourd'hui" }).click();
  await page.locator('.carte[data-carte="dossiers_a_verifier"]').click();
  await page.locator(".depart-ligne", { hasText: "KEITA" }).locator(".pastille", { hasText: "À vérifier" }).waitFor();
  await page.locator(".depart-ligne", { hasText: "KEITA" }).click();
  await page.locator(".arrivee-controle", { hasText: "19 dans ce dossier, 9 à l'ancienne école" }).waitFor();
  await capture("223-arrivee-controle");
  await page.getByRole("button", { name: "C'est vu" }).click();
  await page.getByRole("button", { name: "À revoir" }).waitFor();
  //     Sans contact : il se donne sur la fiche.
  await page.getByRole("button", { name: "Ajouter un contact" }).click();
  await page.locator("#contact-lien").selectOption("pere");
  await page.locator("#contact-nom").fill("Keita");
  await page.locator("#contact-prenom").fill("Ibrahima");
  await capture("224-arrivee-ajouter-contact");
  await page.getByRole("button", { name: "Ajouter ce contact" }).click();
  await page.locator(".depart-fait", { hasText: "Contact ajouté pour KEITA Sékou : KEITA Ibrahima, père." }).waitFor();
  await page.locator(".arrivee-reste", { hasText: "Pas encore de classe." }).waitFor();
  //     Sa fiche : un second contact, depuis la fiche de l'élève.
  await page.getByRole("button", { name: "Voir l'élève" }).click();
  await page.getByRole("button", { name: "Ajouter un contact" }).click();
  //     Un téléphone sans nom n'est pas perdu : le moteur dit ce qui manque.
  await page.locator("#contact-telephone").fill("628 44 55 66");
  await page.getByRole("button", { name: "Ajouter ce contact" }).click();
  await page.locator(".fenetre [role=alert]", { hasText: "nom" }).waitFor();
  await page.locator("#contact-nom").fill("Keita");
  await page.locator("#contact-prenom").fill("Mariam");
  await capture("225-fiche-contact");
  await page.getByRole("button", { name: "Ajouter ce contact" }).click();
  await page.locator(".tuteur", { hasText: "KEITA Mariam" }).waitFor();
  await capture("226-fiche-contacts");
  await menu.getByRole("button", { name: "Recevoir un élève transféré" }).click();
  await page.locator(".depart-ligne", { hasText: "KEITA" }).click();
  await page.getByRole("button", { name: "Retirer le dossier" }).click();
  await page.getByRole("button", { name: "Retirer le dossier" }).click();
  await page.locator(".bandeau-fait", { hasText: "est retiré, et son inscription avec." }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  etape("arrivées : un dossier reçu, un autre qui rejoint l'élève déjà là, un contact ajouté, et retour en arrière");

  // 38 sexies. « Fiches en double » (D-112) : la carte du jour, les deux fiches côte à côte, ce qui
  //     va se passer ; réunir, dire que ce sont deux enfants, comparer deux fiches qu'on choisit.
  //     Les six fiches sont arrangées pour l'essai.
  arranger("des_fiches_en_double");
  await menu.getByRole("button", { name: "Élèves", exact: true }).click();
  await menu.getByRole("button", { name: "Aujourd'hui" }).click();
  await page.locator('.carte[data-carte="fiches_en_double"]').click();
  const double = (nom) => page.locator(".depart-ligne", { hasText: nom });
  await double("TOURÉ Fatoumata").locator(".pastille", { hasText: "Presque sûr" }).waitFor();
  await double("SOUMAH Ibrahima").locator(".pastille", { hasText: "Possible" }).waitFor();
  assert.equal(await double("Oumou").count(), 0, "« Ba » et « Bah » ne se proposent pas");
  await capture("227-doublons");
  await double("TOURÉ Fatoumata").click();
  await page.locator(".doublon-table").waitFor();
  const [garde, perdu] = await page.locator(".doublon-table thead strong").allInnerTexts();
  await page.locator(".doublon-suite .perdu", { hasText: "disparaît" }).waitFor();
  await capture("228-doublon-comparer");
  await page.locator(".doublon-suite li").last().scrollIntoViewIfNeeded();
  await capture("229-doublon-suite");
  await page.getByRole("button", { name: "C'est le même enfant" }).click();
  await page.locator(".annulation", { hasText: "l'école ne peut plus les séparer elle-même" }).waitFor();
  await capture("230-doublon-confirmer");
  await page.getByRole("button", { name: "Revenir aux fiches" }).click();
  await page.locator(".doublon-table").waitFor();
  await page.getByRole("button", { name: "C'est le même enfant" }).click();
  await page.getByRole("button", { name: "Réunir les deux fiches" }).click();
  await page.locator(".bandeau-fait", { hasText: `TOURÉ Fatoumata n'a plus qu'une fiche, au matricule ${garde}.` }).waitFor();
  assert.equal(await double("TOURÉ Fatoumata").count(), 0);
  await capture("231-doublon-reuni");
  //     Payé sur les deux fiches : la raison avant de cliquer, et rien à réunir.
  await double("SOUMAH Ibrahima").click();
  await page.locator(".depart-signal", { hasText: "est payé sur les deux fiches" }).waitFor();
  assert.equal(await page.getByRole("button", { name: "C'est le même enfant" }).count(), 0);
  await page.locator(".depart-signal").scrollIntoViewIfNeeded();
  await capture("232-doublon-paye-deux-fois");
  await page.getByRole("button", { name: "Ce sont deux enfants" }).click();
  await page.locator(".bandeau-fait", { hasText: "deux enfants différents" }).waitFor();
  await page.locator(".carte-filtre", { hasText: "Deux enfants" }).click();
  await double("SOUMAH Ibrahima").locator(".absent-quand", { hasText: "Dit aujourd'hui" }).waitFor();
  await capture("233-doublons-differents");
  await double("SOUMAH Ibrahima").click();
  await page.locator(".depart-signal", { hasText: "que ce sont deux enfants différents" }).waitFor();
  await page.keyboard.press("Escape");
  //     « Ba » ou « Bah » : la personne choisit les deux fiches, puis le bon nom.
  await page.getByRole("button", { name: "Comparer deux fiches" }).click();
  await page.locator("#doublon-recherche").fill("oumou");
  await page.locator(".ecrire-trouves button").first().waitFor();
  await capture("234-doublon-choisir");
  await page.locator(".ecrire-trouves button", { hasText: "BA Oumou" }).click();
  await page.locator(".ecrire-eleve", { hasText: "BA Oumou" }).waitFor();
  await page.locator("#doublon-recherche").fill("oumou");
  await page.locator(".ecrire-trouves button", { hasText: "BAH Oumou" }).waitFor();
  assert.equal(await page.locator(".ecrire-trouves button").count(), 1, "la première n'est plus proposée");
  await page.locator(".ecrire-trouves button").click();
  await page.getByRole("radio", { name: "Bah", exact: true }).check();
  await capture("235-doublon-choix");
  await page.getByRole("button", { name: "C'est le même enfant" }).click();
  await page.getByRole("button", { name: "Réunir les deux fiches" }).click();
  await page.locator(".bandeau-fait", { hasText: "BAH Oumou n'a plus qu'une fiche" }).waitFor();
  //     Une carte déjà imprimée porte l'ancien matricule : il mène à la fiche qui reste.
  await page.locator(".carte-filtre", { hasText: "Réunies" }).click();
  await double("BAH Oumou").waitFor();
  await capture("236-doublons-reunies");
  await page.getByLabel("Chercher", { exact: true }).fill(perdu);
  await page.locator(".pied-liste", { hasText: "1 paire" }).waitFor();
  await double("TOURÉ Fatoumata").click();
  await page.locator("main", { hasText: garde }).getByText("TOURÉ").first().waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  //     Ces quatre élèves restent : une décision chacun, sans quoi l'année ne se clôture pas (39).
  arranger("les_decisions_qui_manquent");
  etape("fiches en double : deux fiches réunies, deux enfants dits différents, deux fiches choisies à la main");

  // 38 septies. « Comptes des parents » (D-113) : depuis la fiche d'un élève et la carte du jour ;
  //     un code refusé recommencé, le compte d'un parent qui travaille à l'école, un compte ouvert,
  //     son code imprimé puis remplacé, un enfant montré, un compte détaché. Quatre familles
  //     arrangées ; le cloud répond sur la même base.
  arranger("des_comptes_de_familles");
  await page.getByRole("button", { name: "Comptes de ses parents" }).click();
  await page.getByRole("heading", { name: "Comptes des parents" }).waitFor();
  const famille = (nom) => page.locator(".depart-ligne", { hasText: nom });
  const laFiche = page.locator("dialog");
  const jaiVu = laFiche.getByLabel("J'ai vu la personne et vérifié qui elle est");
  await famille("TOURÉ Mamadou").waitFor();
  assert.equal(await page.locator(".depart-ligne").count(), 2, "les deux parents de cet élève seulement");
  await famille("TOURÉ Aminata").locator(".pastille", { hasText: "Compte relié" }).waitFor();
  await page.getByRole("button", { name: "Effacer les filtres" }).click();
  await famille("SOUMAH Fodé").first().waitFor();
  await capture("237-comptes");
  await menu.getByRole("button", { name: "Aujourd'hui" }).click();
  await page.locator('.carte[data-carte="comptes_parents"]', { hasText: "1 code refusé" }).click();
  //     Le cloud a refusé un code : le motif, et de quoi recommencer.
  await page.locator(".carte-filtre", { hasText: "À recommencer" }).click();
  await page.locator(".pied-liste", { hasText: "1 parent" }).waitFor();
  await famille("Alpha").click();
  await laFiche.getByText("Code de liaison inconnu, déjà utilisé ou expiré.").waitFor();
  await capture("238-compte-refuse");
  await laFiche.getByRole("radio", { name: /Le parent a déjà un compte/ }).click();
  assert.ok(await laFiche.getByRole("button", { name: "Relier ce compte" }).isDisabled(), "rien sans avoir vu la personne");
  await laFiche.getByLabel("Le code de son téléphone").fill("12");
  await jaiVu.check();
  await laFiche.getByRole("button", { name: "Relier ce compte" }).click();
  await laFiche.getByRole("alert").waitFor();
  assert.ok(await jaiVu.isChecked(), "un refus garde ce qui est rempli");
  await laFiche.getByLabel("Le code de son téléphone").fill("wxyz 6789");
  await capture("239-compte-code");
  await laFiche.getByRole("button", { name: "Relier ce compte" }).click();
  await laFiche.locator(".pastille", { hasText: "En attente" }).waitFor();
  await laFiche.getByRole("button", { name: "Annuler la demande" }).waitFor();
  await capture("240-compte-attend");
  await page.keyboard.press("Escape");
  await page.getByText("Aucun code refusé.").waitFor();
  await page.locator(".carte-filtre", { hasText: "Parents" }).click();
  //     Il travaille à l'école : son compte est proposé en premier, et son code ne se remet pas ici.
  await famille("TOURÉ Mamadou").click();
  await laFiche.getByRole("radio", { name: /Son compte de l'école/ }).click();
  await jaiVu.check();
  await capture("241-compte-personnel");
  await laFiche.getByRole("button", { name: "Relier ce compte" }).click();
  await laFiche.getByRole("status").getByText("TOURÉ Mamadou utilise son compte de l'école.").waitFor();
  assert.equal(await laFiche.getByRole("button", { name: "Remettre un nouveau code" }).count(), 0);
  //     Le compte est là, mais il ne montre rien : l'écran le dit, un geste suffit.
  await laFiche.getByText("Son compte ne lui montre encore aucun enfant.").waitFor();
  await capture("242-compte-aucun-enfant");
  await laFiche.getByRole("switch").first().click();
  await laFiche.getByRole("status").getByText("TOURÉ Mamadou peut suivre TOURÉ Fatoumata en ligne.").waitFor();
  assert.equal(await laFiche.getByText("aucun enfant").count(), 0);
  await laFiche.getByRole("button", { name: "Fermer" }).last().click();
  //     Elle a créé le sien : l'école n'y remet pas de code.
  await famille("TOURÉ Aminata").click();
  await laFiche.getByText("La personne l'a créé elle-même").waitFor();
  assert.equal(await laFiche.getByRole("button", { name: "Remettre un nouveau code" }).count(), 0);
  await capture("243-compte-verifie");
  await page.keyboard.press("Escape");
  //     Un compte ouvert par l'école : le code une seule fois, sur le papier à remettre.
  await page.getByLabel("Chercher un compte").fill("622 41 00 21");
  await page.locator(".pied-liste", { hasText: /(^|\s)[12] parents?(\s|$)/ }).waitFor();
  await famille("SOUMAH Fodé").first().click();
  await laFiche.getByRole("radio", { name: /Lui ouvrir un compte/ }).click();
  await jaiVu.check();
  await laFiche.getByRole("switch").first().waitFor();
  await laFiche.getByRole("button", { name: "Ouvrir le compte" }).click();
  await laFiche.locator(".personnel-code").waitFor();
  const [connexion, premierCode] = await laFiche.locator(".compte-remise dd").allInnerTexts();
  assert.match(connexion, /-622410021(-2)?$/);
  await capture("244-compte-code-remis");
  await page.evaluate(() => (window.print = () => {}));
  await laFiche.getByRole("button", { name: "Imprimer" }).click();
  await page.locator(".papier-compte", { hasText: premierCode }).waitFor({ state: "attached" });
  await page.emulateMedia({ media: "print" });
  assert.equal(await laFiche.isVisible(), false, "seule la feuille s'imprime");
  await capture("245-compte-imprime");
  await page.emulateMedia({ media: null });
  await laFiche.getByRole("button", { name: "C'est noté" }).click();
  await laFiche.locator(".pastille", { hasText: "Compte relié" }).waitFor();
  assert.equal(await laFiche.getByText(premierCode).count(), 0, "le code ne se remontre pas");
  await laFiche.getByRole("switch").first().click();
  await laFiche.getByRole("status").getByText("SOUMAH Fodé ne peut plus suivre SOUMAH Ibrahima").waitFor();
  await laFiche.getByRole("switch").first().click();
  await laFiche.getByRole("status").getByText("SOUMAH Fodé peut suivre SOUMAH Ibrahima").waitFor();
  await laFiche.getByRole("button", { name: "Remettre un nouveau code" }).click();
  await laFiche.getByText("L'ancien mot de passe et l'ancien code ne marcheront plus.").waitFor();
  assert.ok(await laFiche.getByRole("button", { name: "Faire un nouveau code" }).isDisabled());
  await jaiVu.check();
  await capture("246-compte-nouveau-code");
  await laFiche.getByRole("button", { name: "Faire un nouveau code" }).click();
  await laFiche.locator(".personnel-code").waitFor();
  const [meme, secondCode] = await laFiche.locator(".compte-remise dd").allInnerTexts();
  assert.equal(meme, connexion);
  assert.notEqual(secondCode, premierCode);
  await page.keyboard.press("Escape");
  await famille("SOUMAH Fodé").first().click();
  await laFiche.getByRole("button", { name: "Détacher ce compte" }).click();
  await laFiche.getByText("Son compte reste à la personne.").waitFor();
  await capture("247-compte-detacher");
  await laFiche.getByRole("button", { name: "Non, garder" }).click();
  await laFiche.getByRole("button", { name: "Détacher ce compte" }).click();
  await laFiche.getByRole("button", { name: "Détacher ce compte" }).click();
  await laFiche.getByRole("status").getByText("n'a plus de compte dans l'école.").waitFor();
  await laFiche.locator(".pastille", { hasText: "Sans compte" }).waitFor();
  await page.keyboard.press("Escape");
  //     Un élève peut avoir le sien.
  await page.getByRole("button", { name: "Effacer les filtres" }).click();
  await page.getByRole("list", { name: "Parents ou élèves" }).getByRole("button", { name: /Élèves/ }).click();
  await page.locator(".pied-liste", { hasText: "élèves" }).waitFor();
  await capture("248-comptes-eleves");
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  etape("comptes des parents : refusé puis recommencé, compte de l'école, ouvert, imprimé, nouveau code, détaché");

  // 39. « Années scolaires » (D-090) : les règles, la clôture de l'année, puis la suivante démarre.
  await menu.getByRole("button", { name: "Réglages", exact: true }).click();
  await menu.getByRole("button", { name: "Années scolaires" }).click();
  await page.getByRole("heading", { name: "Années scolaires" }).waitFor();
  await page.locator(".annee-tete", { hasText: "2026-2027" }).waitFor();
  await page.getByRole("button", { name: "Modifier l'appel et les absences" }).click();
  await page.locator("#regle-justification").fill("5");
  await page.locator("form.annee-panneau").scrollIntoViewIfNeeded();
  await capture("97-annee-appel");
  await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
  await page.locator(".bandeau-fait", { hasText: "Appel et absences enregistrés." }).waitFor();
  await page.getByText("Une absence se justifie dans les 5 jours.").waitFor();
  await page.getByRole("button", { name: "Modifier les dates et les jours" }).click();
  await page.getByRole("button", { name: "samedi" }).click();
  await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
  await page.getByText("Pas de cours les samedi et dimanche.").waitFor();
  await page.getByRole("button", { name: "Démarrer 2026-2027…" }).click();
  await page.locator("form.annee-panneau .principal").click();
  await page.locator(".bandeau-fait", { hasText: "2026-2027 est l'année en cours." }).waitFor();
  await page.getByRole("button", { name: "Clôturer 2026-2027…" }).click();
  await page.locator("form.annee-panneau").waitFor();
  await capture("98-annee-cloturer");
  await page.locator(".fenetre-fermer").click();
  //     En juillet, « Préparer l'année » (D-107) montre la suivante ; elle mène à la clôture.
  const finDeJuillet = (r) => r.continue({ postData: JSON.stringify({ ...r.request().postDataJSON(), le: "2027-07-25" }) });
  await page.route("**/bureau/rentree", finDeJuillet);
  await menu.getByRole("button", { name: "Aujourd'hui" }).click();
  await menu.getByRole("button", { name: "Préparer l'année" }).click();
  await assistant();
  await page.locator(".bandeau", { hasText: "2027-2028 · rentrée le 01/10/2027, dans 68 jours" }).waitFor();
  await etapeRentree("repartition").getByText("Après la clôture de 2026-2027.").waitFor();
  assert.equal(await etapeRentree("demarrer").getByRole("button").count(), 0, "retenue : elle ne s'ouvre pas");
  await capture("188-rentree-suivante");
  await page.locator(".rentree-chapitre").last().scrollIntoViewIfNeeded();
  await capture("188-rentree-suivante-bas");
  await page.getByRole("button", { name: "2026-2027", exact: true }).click();
  await page.locator(".bandeau", { hasText: "2026-2027 · en cours depuis le " }).waitFor();
  await page.getByRole("button", { name: "2027-2028", exact: true }).click();
  await page.locator(".bandeau", { hasText: "2027-2028 · rentrée" }).waitFor();
  await etapeRentree("cloture").getByRole("button", { name: /Clôturer 2026-2027/ }).click();
  await page.locator("form.annee-panneau", { hasText: "Clôturer 2026-2027" }).waitFor();
  await page.locator("form.annee-panneau .principal").click();
  await page.locator(".bandeau-fait", { hasText: "2026-2027 est clôturée. 2027-2028 peut maintenant démarrer." }).waitFor();
  await revenir();
  assert.equal(await etapeRentree("cloture").count(), 0, "clôturée : l'étape s'en va");
  await etapeRentree("demarrer").getByRole("button", { name: /Démarrer 2027-2028/ }).click();
  await page.locator("form.annee-panneau .principal").click();
  await page.locator(".bandeau-fait", { hasText: "2027-2028 est l'année en cours." }).waitFor();
  await capture("99-annee-demarree");
  await revenir();
  await page.locator(".bandeau", { hasText: "2027-2028 · démarrée, rentrée le 01/10/2027" }).waitFor();
  await capture("189-rentree-demarree");
  await page.unroute("**/bureau/rentree", finDeJuillet);
  assert.doesNotMatch(await page.locator("body").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/, "pas d'identifiant visible");
  etape("années : règles réglées, 2026-2027 clôturée, 2027-2028 démarrée");

  // 40. Se déconnecter ramène à la connexion.
  await deconnecter();
  await page.getByRole("heading", { name: "Connexion" }).waitFor();
  etape("déconnexion");

  assert.deepEqual(erreurs, [], "aucune erreur dans la page");
  assert.deepEqual(debordements, [], "aucun écran ne déborde à droite");
  assert.deepEqual([...illisibles], [], "tout se lit, en clair et en sombre");
  console.log("PARCOURS DU BUREAU RÉUSSI");
} catch (e) {
  await capture("echec").catch(() => undefined);
  console.error(e);
  if (erreurs.length) console.error("Erreurs dans la page :", erreurs);
  process.exitCode = 1;
} finally {
  await navigateur.close();
}
