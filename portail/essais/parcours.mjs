// Essai de bout en bout du portail web (D-114, D-115, D-116), dans un vrai navigateur à la taille d'un
// téléphone, contre un vrai cloud relié à une petite école. Lancé par scripts/essai-portail.sh.
//
//   PIGMENT_URL        adresse du cloud, qui sert aussi le portail
//   PIGMENT_CLOUD      le même cloud, sans passer par son relais HTTPS
//   PIGMENT_PAPIER     « nom de connexion » et « code » remis par l'école
//   PIGMENT_JOURNAL    journal du cloud : les codes des SMS simulés s'y lisent
//   PIGMENT_BASE_CLOUD base du cloud, pour avancer l'heure d'une session
//   PIGMENT_CLOUD_PID  le cloud, pour le mettre en pause (réseau coupé)
//   PIGMENT_CAPTURES   dossier des captures (facultatif)
//   PIGMENT_MOTEUR     chromium (Android, par défaut) ou webkit (iPhone)

import { createRequire } from "node:module";
import { mkdirSync, readFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import assert from "node:assert/strict";
import { boitesTropPleines, textesIllisibles } from "../../bureau/essais/lisible.mjs";

const moteurs = createRequire(import.meta.url)("playwright");
const moteur = process.env.PIGMENT_MOTEUR || "chromium";
const iphone = moteur === "webkit";
const url = process.env.PIGMENT_URL;
const [nomPapier, codePapier] = process.env.PIGMENT_PAPIER.split(" ");
const captures = process.env.PIGMENT_CAPTURES;
if (captures) for (const d of ["", "/sombre", "/large"]) mkdirSync(captures + d, { recursive: true });

const navigateur = await moteurs[moteur].launch({ args: iphone ? [] : ["--lang=fr-FR"], env: { ...process.env, LC_ALL: "C.UTF-8", LANGUAGE: "fr" } });
// Un petit téléphone Android : 360 pixels de large, le doigt. Le certificat du relais d'essai est fait maison.
const TELEPHONE = { viewport: { width: 360, height: 740 }, isMobile: true, hasTouch: true, ignoreHTTPSErrors: true, ...(iphone && { userAgent: moteurs.devices["iPhone SE"].userAgent }) };
const contexte = (plus = {}) =>
  navigateur.newContext({ ...TELEPHONE, deviceScaleFactor: captures ? 2 : 1, locale: "fr-FR", colorScheme: "light", reducedMotion: "reduce", ...plus });
const problemes = [];
// Pour une photo, Playwright ajoute son propre style à la page ; WebKit le refuse, et le dit : ce refus-là n'est pas au portail.
let enPhoto = false;
const photo = async (p, chemin) => {
  enPhoto = true;
  await p.screenshot({ path: `${captures}${chemin}.png`, fullPage: true });
  enPhoto = false;
};
const ouvrirPage = async (c) => {
  const p = await c.newPage();
  p.on("pageerror", (e) => problemes.push(`erreur : ${e.message}`));
  // Un refus de la politique de sécurité se lit dans la console.
  p.on("console", (m) => /Content.Security|Refused/i.test(m.text()) && !(enPhoto && iphone && /stylesheet/.test(m.text())) && problemes.push(`console : ${m.text()}`));
  // Rien ne vient d'ailleurs, et rien ne part ailleurs.
  p.on("request", (r) => r.url().startsWith(url) || r.url().startsWith("data:") || problemes.push(`demande au dehors : ${r.url()}`));
  return p;
};
/** La demande arrive au cloud, sans passer par le navigateur : à l'essai de dire ce que devient la réponse. */
const faireSuivre = (r) => {
  const d = r.request();
  const { host: _, ...headers } = d.headers();
  return fetch(process.env.PIGMENT_CLOUD + new URL(d.url()).pathname, { method: d.method(), headers, body: d.postData() ?? undefined });
};
const sql = (texte) => execFileSync("psql", [process.env.PIGMENT_BASE_CLOUD, "-qtAX", "-v", "ON_ERROR_STOP=1", "-c", texte], { encoding: "utf8" }).trim();
/** Ce que fait l'école pendant ce temps (crates/synchro/tests/famille_d_essai.rs). */
const aLEcole = (geste, plus = {}) => {
  try {
    execFileSync("cargo", ["test", "-q", "-p", "synchro", "--test", "famille_d_essai", "--", "--ignored", geste], { cwd: "..", stdio: "pipe", env: { ...process.env, ...plus } });
  } catch (e) {
    assert.fail(`${geste} : ${e.stdout}${e.stderr}`);
  }
};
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
    await page.evaluate(() => scrollTo(0, 0)); // La barre du haut, à sa place sur l'image.
    if (dossier !== null && captures) await photo(page, `${dossier}/${nom}`);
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
    if (sombre && captures) await photo(page, `/sombre/${nom}`);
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

  // 3 bis. Le détail (D-115) : un fait ouvre sa page ; « Tout son dossier » les ouvre toutes.
  const ecrit = async (p) => (await p.locator("main").innerText()).replaceAll("\u00a0", " ").replaceAll("\u202f", " ");
  const lireBien = async (p, nom, titreAttendu, ...textes) => {
    await titre(p, titreAttendu);
    await p.locator("main[aria-busy=false]").waitFor();
    const t = await ecrit(p);
    for (const x of textes) assert.ok(t.includes(x), `${nom} : « ${x} » dans ${t}`);
    await capture(p, nom);
    return t;
  };
  await carte("Aïssatou BAH").getByRole("button", { name: /Mathématiques : 14,5/ }).click();
  const notes = await lireBien(page, "15-notes", "Notes", "Aïssatou BAH", "1er trimestre", "Dictée", "4\nsur 10", "Absente", "Absence justifiée", "14,5\nsur 20");
  assert.doesNotMatch(notes, /CAMARA|DIALLO|moyenne générale/i, "ni les autres élèves, ni une moyenne calculée ici");
  await page.goBack();
  await titre(page, "Bonjour Mariama");
  await carte("Aïssatou BAH").getByRole("button", { name: "Tout son dossier" }).click();
  await lireBien(page, "16-dossier", "Aïssatou BAH", "Emploi du temps, aujourd'hui", "Bulletins", "Absences et retards", "Frais de l'école", "Examens", "Ses autres années", "CM1 B · 2025-2026", "Reste à payer : 75 000 GNF");
  const ouvrirRubrique = async (p, nom) => {
    await p.locator("ul.faits").first().getByRole("button", { name: nom }).click();
  };
  const revenirAuDossier = async (p) => {
    await p.getByRole("button", { name: "Retour" }).click();
    await titre(p, "Aïssatou BAH");
  };
  await ouvrirRubrique(page, /^Bulletins/);
  await lireBien(page, "17-bulletins", "Bulletins", "1er trimestre", "sur 20");
  await page.getByRole("button", { name: /1er trimestre/ }).click();
  const bulletin = await lireBien(page, "18-un-bulletin", /^Bulletin · 1er trimestre/, "Rang", "Moyenne de la classe", "Très bon raisonnement.", "Un trimestre sérieux.", "Vie à l'école", "Copie pour information");
  assert.doesNotMatch(bulletin, /Sylla|CAMARA/, "ni l'enseignant, ni un autre élève");
  // Le bouton retour du téléphone : la liste, puis le dossier, chacun à sa place.
  await page.goBack();
  await titre(page, "Bulletins");
  await revenirAuDossier(page);
  await ouvrirRubrique(page, /^Absences/);
  await lireBien(page, "19-absences", "Absences et retards", "À expliquer", "Lundi 14/12/2026", "Retard de 10 minutes", "Justifiée", "toucher sa ligne");
  await revenirAuDossier(page);
  await ouvrirRubrique(page, /^Frais/);
  await lireBien(page, "20-frais", "Frais de l'école", "En retard\n150 000 GNF", "À payer", "Reste des années passées\nCM1 B · 2025-2026", "75 000 GNF", "Scolarité · Octobre", "Reçu ", "Espèces");
  await revenirAuDossier(page);
  await ouvrirRubrique(page, /^Examens/);
  await lireBien(page, "21-examens", "Examens", "Examen blanc de décembre", "ex æquo", "sur 4");
  await revenirAuDossier(page);
  // La semaine : une autre s'ouvre d'un doigt ; « Retour » ne repasse pas par chacune.
  await ouvrirRubrique(page, /^Emploi du temps/);
  await lireBien(page, "22-emploi-du-temps", "Emploi du temps", "Aujourd'hui, ", "08:00", "Mathématiques", "Sylla");
  await page.getByRole("button", { name: "Semaine prochaine" }).click();
  await page.locator("main[aria-busy=false]").waitFor();
  assert.equal(await page.getByRole("button", { name: "Semaine prochaine" }).getAttribute("aria-pressed"), "true");
  assert.ok(!(await ecrit(page)).includes("Aujourd'hui, "));
  await revenirAuDossier(page);
  // On retrouve sa place dans une page longue, et l'historique du téléphone ne dit rien.
  await page.evaluate(() => scrollTo(0, document.body.scrollHeight));
  const place = await page.evaluate(() => scrollY);
  assert.ok(place > 100, "le dossier est plus long que l'écran");
  await page.getByRole("button", { name: /CM1/ }).click();
  await lireBien(page, "23-annee-d-avant", "Aïssatou BAH", "2025-2026", "Aucune note", "Aucun bulletin", "75 000 GNF");
  assert.deepEqual(Object.keys(await page.evaluate(() => history.state)), ["n"]);
  await page.goBack();
  await titre(page, "Aïssatou BAH");
  await page.getByText("Ses autres années").waitFor();
  await attendre(async () => Math.abs((await page.evaluate(() => scrollY)) - place) < 5, "le dossier se rouvre là où l'on était");
  await page.goBack();
  await titre(page, "Bonjour Mariama");
  await carte("Ibrahima BAH").getByRole("button", { name: "Tout son dossier" }).click();
  await titre(page, "Ibrahima BAH");
  await ouvrirRubrique(page, /^Discipline/);
  await lireBien(page, "24-discipline", "Discipline", "Avertissement écrit", "Bavardages répétés en classe", "Décidée le vendredi 04/12/2026");
  await page.goBack();
  await page.goBack();
  await titre(page, "Bonjour Mariama");
  // Réseau coupé : ce qui est déjà lu reste lisible, et on le dit ; le reste attend le réseau.
  await page.route("**/portail/inscriptions/**", (r) => r.abort());
  await carte("Aïssatou BAH").getByRole("button", { name: "Tout son dossier" }).click();
  await page.getByText("Pas de connexion Internet").waitFor();
  assert.ok((await ecrit(page)).includes("Ses autres années"));
  await ouvrirRubrique(page, /^Notes/);
  await page.getByText("Pas de connexion Internet").waitFor();
  assert.ok((await ecrit(page)).includes("Dictée"));
  await capture(page, "25-deja-lu-sans-reseau");
  await page.unroute("**/portail/inscriptions/**");
  await page.getByRole("button", { name: "Réessayer" }).click();
  await page.getByText("Pas de connexion Internet").waitFor({ state: "detached" });
  // L'école referme les notes : la page le dit, et ce qu'on en avait lu s'efface.
  await page.route("**/portail/inscriptions/*/page/note", (r) => r.fulfill({ status: 422, json: { code: "RUBRIQUE_FERMEE", message: "L'école ne montre pas cette rubrique sur le portail. Voir le secrétariat." } }));
  await page.getByRole("button", { name: "Actualiser" }).click();
  await page.getByText("L'école ne montre pas cette rubrique").waitFor();
  assert.ok(!(await ecrit(page)).includes("Dictée"));
  await page.unroute("**/portail/inscriptions/*/page/note");
  await page.goBack();
  await page.goBack();
  await titre(page, "Bonjour Mariama");
  etape("le détail d'un élève : huit pages, le bouton retour, le réseau coupé");

  // 3 ter. Les messages de l'école et les demandes (D-116).
  const courrier = async (...textes) => {
    await titre(page, "Bonjour Mariama");
    await page.locator("main[aria-busy=false]").waitFor();
    const t = (await page.locator("ul.faits").first().innerText()).replaceAll("\u00a0", " ");
    for (const x of textes) assert.ok(t.includes(x), `${x} : ${t}`);
  };
  const toucher = (nom) => page.getByRole("button", { name: nom }).click();
  await courrier("2 nouveaux messages", "Écrire à l'école");
  await toucher(/Messages de l'école/);
  const boite = await lireBien(page, "26-messages", "Messages de l'école", "À lire", "Réunion des parents", "Cahier de français", "Aïssatou BAH · ");
  assert.doesNotMatch(boite, /Sortie annulée|Déjà lus/, "un message retiré quitte la boîte");
  await toucher(/Réunion des parents/);
  await lireBien(page, "27-un-message", "Réunion des parents", "samedi 9 janvier à 9 heures", "On ne répond pas à ce message", "Écrire à l'école");
  await attendre(() => sql("SELECT count(*) FROM lecture_message") === "1", "ouvert, il est lu");
  await page.goBack();
  await lireBien(page, "28-messages-lus", "Messages de l'école", "À lire", "Déjà lus");
  await page.goBack();
  await courrier("1 nouveau message");

  //    Expliquer une absence : l'enfant, ce qu'on veut dire, le formulaire.
  await toucher(/Écrire à l'école/);
  await lireBien(page, "29-quel-enfant", "Écrire à l'école", "À propos de quel enfant ?", "Aïssatou BAH", "Ibrahima BAH");
  await toucher(/Aïssatou BAH/);
  await lireBien(page, "30-que-dire", "Écrire à l'école", "De quoi s'agit-il ?", "Un message", "1 journée à expliquer", "L'école a le 622 00 02 11");
  await toucher(/Expliquer une absence/);
  await lireBien(page, "31-expliquer", "Expliquer une absence", "Absence du lundi 14/12/2026", "Celle-ci arrive plus tard", "Maladie", "Autre");
  const envoyer = page.getByRole("button", { name: "Envoyer" });
  assert.ok(await envoyer.isDisabled(), "ni raison ni mots : rien à envoyer");
  await toucher("Maladie");
  await toucher("Voyage");
  await toucher("Voyage");
  assert.ok(await envoyer.isDisabled(), "une raison touchée deux fois s'enlève");
  await toucher("Maladie");
  await page.getByLabel("Quelques mots").fill("Elle avait de la fièvre depuis dimanche.\nElle va mieux.");
  // Revenir en arrière par erreur ne perd rien.
  await page.goBack();
  await page.getByText("De quoi s'agit-il ?").waitFor();
  await toucher(/Expliquer une absence/);
  assert.match(await page.getByLabel("Quelques mots").inputValue(), /Elle va mieux/);
  assert.equal(await page.getByRole("button", { name: "Maladie" }).getAttribute("aria-pressed"), "true");
  // Le réseau coupe juste après l'arrivée : on renvoie, et l'école ne la reçoit qu'une fois.
  const envoyerSansReponse = async () => {
    await page.route("**/portail/demandes", async (r) => {
      assert.equal((await faireSuivre(r)).status, 200);
      await r.abort();
    });
    await envoyer.click();
    await page.getByText("Ce que vous avez écrit reste ici.").waitFor();
    await page.unroute("**/portail/demandes");
  };
  await envoyerSansReponse();
  await capture(page, "32-envoi-sans-reseau");
  assert.equal(sql("SELECT count(*) FROM demande_portail"), "1");
  await envoyer.click();
  await lireBien(page, "33-envoyee", "Absence expliquée", "C'est envoyé. L'école recevra votre demande quand elle se connectera à Internet", "Raison : Maladie", "Elle va mieux.", "Retirer cette demande");
  assert.equal(sql("SELECT count(*) FROM demande_portail"), "1", "un envoi répété n'est écrit qu'une fois");
  // « Retour » ramène d'où l'on venait, pas dans le formulaire vidé ; « C'est envoyé » ne se redit pas.
  await toucher("Retour");
  await courrier("1 demande en attente");
  await carte("Aïssatou BAH").getByRole("button", { name: "Tout son dossier" }).click();
  await titre(page, "Aïssatou BAH");
  await ouvrirRubrique(page, /^Absences/);
  await titre(page, "Absences et retards");
  await page.getByRole("button", { name: /Lundi 14\/12\/2026/ }).click();
  await titre(page, "Absence expliquée");
  assert.ok(!(await ecrit(page)).includes("C'est envoyé."));
  await page.goBack();
  await page.goBack();
  await toucher(/^Écrire à l'école/);
  await page.getByText("De quoi s'agit-il ?").waitFor();
  assert.ok(!(await ecrit(page)).includes("Expliquer une absence"), "elle est expliquée");
  await page.goBack();
  await page.goBack();

  //    Un message à propos d'Ibrahima, depuis « Mes demandes ».
  await courrier("1 demande en attente");
  await toucher(/Mes demandes/);
  await titre(page, "Mes demandes");
  await toucher(/Écrire à l'école/);
  await toucher(/Ibrahima BAH/);
  await toucher(/^Un message/);
  await titre(page, "Écrire à l'école");
  await page.getByLabel("Votre message").fill("Ibrahima a manqué l'interrogation de sciences. Peut-il la repasser ?");
  await lireBien(page, "34-un-message", "Écrire à l'école", "Ibrahima BAH");
  //    Réécrit après une coupure : on dit que le premier texte est parti ; renvoyer en fait un autre,
  //    qu'on retire.
  await envoyerSansReponse();
  await page.getByLabel("Votre message").fill("Ibrahima peut-il repasser l'interrogation ?");
  await envoyer.click();
  await page.getByRole("alert").filter({ hasText: "était déjà partie, avec son premier texte" }).waitFor();
  assert.equal(sql("SELECT count(*) FROM demande_portail"), "2");
  await envoyer.click();
  await titre(page, "Message à l'école");
  assert.equal(sql("SELECT count(*) FROM demande_portail"), "3");
  await toucher("Retirer cette demande");
  await titre(page, /Retirer cette demande/);
  await toucher("Retirer");
  await page.getByText("C'est fait.").waitFor();
  await toucher("Retour");
  await titre(page, "Mes demandes");
  assert.ok(!(await ecrit(page)).includes("C'est "), "dit une seule fois");
  await lireBien(page, "35-mes-demandes", "Mes demandes", "En attente de l'école", "Message à l'école", "Absence expliquée", "Envoyée");

  //    Changer de numéro : celui que l'école a déjà ne part pas ; puis on se ravise.
  await toucher(/Écrire à l'école/);
  await toucher(/Ibrahima BAH/);
  await toucher(/Changer mon numéro/);
  await titre(page, "Changer mon numéro");
  const champ = page.getByLabel("Nouveau numéro");
  await champ.fill("622 00 02 11");
  await envoyer.click();
  await page.getByText("L'école a déjà ce numéro").waitFor();
  await capture(page, "36-changer-de-numero");
  await champ.fill("628 11 22 33");
  assert.equal(await page.getByRole("alert").count(), 0, "le refus s'efface quand on corrige");
  await envoyer.click();
  await titre(page, "Changement de numéro");
  await toucher("Retirer cette demande");
  await lireBien(page, "37-retirer", "Retirer cette demande ?", "Nouveau numéro : 628 11 22 33", "L'école n'y répondra pas");
  await toucher("Retirer");
  await lireBien(page, "38-retiree", "Changement de numéro", "C'est fait. Vous l'avez retirée");
  assert.equal(await page.getByRole("button", { name: "Retirer cette demande" }).count(), 0);
  await page.goBack();
  await titre(page, "Mes demandes");
  await page.goBack();
  await courrier("2 demandes en attente");

  //    Contester un avertissement, depuis la page Discipline.
  await carte("Ibrahima BAH").getByRole("button", { name: "Tout son dossier" }).click();
  await titre(page, "Ibrahima BAH");
  await ouvrirRubrique(page, /^Discipline/);
  await toucher(/Avertissement écrit/);
  await lireBien(page, "39-contester", "Contester une sanction", "Avertissement écrit du vendredi 04/12/2026", "une seule fois", "Pourquoi n'êtes-vous pas d'accord ?");
  const pourquoi = page.getByLabel("Pourquoi n'êtes-vous pas d'accord ?");
  await pourquoi.fill("Il répondait à une question.");
  await envoyerSansReponse();
  await pourquoi.fill("Il répondait à une question de son voisin.");
  await envoyer.click();
  // Partie déjà, elle ne se conteste plus : la page le dit, et pourquoi.
  await page.getByText("Cette sanction ne se conteste plus.").waitFor();
  await lireBien(page, "43-deja-partie", "Contester une sanction", "était déjà partie, avec son premier texte");
  await toucher("Retour");
  await titre(page, "Discipline");
  await page.getByText("Recours envoyé").waitFor();
  await page.goBack();
  await page.goBack();
  await titre(page, "Bonjour Mariama");

  //    L'école se connecte, répond, renvoie : la famille lit la réponse.
  aLEcole("l_ecole_repond");
  await toucher(/Mes demandes/);
  await toucher("Actualiser");
  await lireBien(page, "40-reponses", "Mes demandes", "Terminées", "Répondu", "Acceptée", "Retirée");
  await toucher(/Absence expliquée/);
  const reponse = await lireBien(page, "41-la-reponse", "Absence expliquée", "l'absence est justifiée", "Réponse de l'école", "Bon rétablissement à Aïssatou.");
  assert.doesNotMatch(reponse, /Retirer|Directeur/, "ni retrait, ni le nom de qui a répondu");
  await page.goBack();
  await page.goBack();
  await courrier("L'école a répondu");
  await capture(page, "42-accueil-reponse");
  assert.equal(await garde(page), '[[],[],""]', "ni message ni demande ne reste sur l'appareil");

  //    Un texte commencé, puis « Sortir » : la personne suivante ne le trouve pas.
  await toucher(/Mes demandes/);
  await toucher(/Écrire à l'école/);
  await toucher(/Ibrahima BAH/);
  await toucher(/^Un message/);
  await page.getByLabel("Votre message").fill("Ceci ne regarde que moi.");
  await toucher("Sortir");
  await titre(page, CONNEXION);
  await page.getByLabel("Téléphone, e-mail ou nom de connexion").fill(nomPapier);
  await page.getByLabel("Mot de passe", { exact: true }).fill("mangue-verte");
  await entrer.click();
  await toucher(/Mes demandes/);
  await toucher(/Écrire à l'école/);
  await toucher(/Ibrahima BAH/);
  await toucher(/^Un message/);
  await page.getByLabel("Votre message").waitFor();
  assert.equal(await page.getByLabel("Votre message").inputValue(), "");
  await page.goBack();
  await page.goBack();
  await page.goBack();
  await page.goBack();
  await titre(page, "Bonjour Mariama");
  etape("messages lus, absence expliquée, message, numéro retiré, sanction contestée, réponse de l'école");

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
  await page.mouse.click(340, 85); // À côté du titre : un geste qui n'ouvre rien.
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
  aLEcole("l_ecole_relie", { PIGMENT_CODE: code });
  await page.goBack();
  await carteDe(page, "Aïssatou DIALLO");
  etape("un compte créé soi-même, son code montré, l'école le relie : l'enfant apparaît");
  await page.getByRole("button", { name: "Sortir" }).click();
  await titre(page, CONNEXION);

  //    Le même poste, une autre mère : pas un mot des enfants de la première, même un instant, même
  //    si une réponse demandée avant sa sortie arrive après.
  let relacher;
  const retenue = new Promise((r) => (relacher = r));
  await connecter(page, nomPapier, "mangue-verte");
  await carteDe(page, "Aïssatou BAH");
  await page.route("**/portail/accueil", async (r) => {
    const json = await (await faireSuivre(r)).json();
    await retenue;
    await r.fulfill({ json }).catch(() => undefined);
  });
  await page.getByRole("button", { name: /Relier un autre enfant/ }).click();
  await titre(page, "Mon code pour l'école");
  await page.goBack();
  await titre(page, "Bonjour Mariama");
  await page.getByRole("button", { name: "Sortir" }).click();
  await titre(page, CONNEXION);
  relacher();
  await page.waitForTimeout(300);
  await page.unroute("**/portail/accueil");
  let laisser;
  const attente = new Promise((r) => (laisser = r));
  await page.route("**/portail/accueil", async (r) => {
    await attente;
    await r.continue();
  });
  // La demande de l'accueil est partie, donc elle est entrée ; « Un instant… » seul ne le dirait pas :
  // le bouton de la connexion l'écrit aussi.
  const demandee = page.waitForRequest("**/portail/accueil");
  await connecter(page, "622 00 02 33", "riz-au-gras");
  await demandee;
  await page.getByRole("button", { name: "Sortir" }).waitFor();
  await page.waitForTimeout(200);
  assert.doesNotMatch(await page.locator("body").innerText(), /BAH|Mariama/, "rien de la personne d'avant");
  laisser();
  await titre(page, "Bonjour Kadiatou");
  await page.unroute("**/portail/accueil");
  await page.getByRole("button", { name: "Sortir" }).click();
  await titre(page, CONNEXION);
  etape("poste partagé : rien de la famille d'avant ne se montre");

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
  if (captures) await photo(page, "/echec").catch(() => undefined);
  console.error("Écran :", await page?.locator("body").innerText().catch(() => "?"));
  if (problemes.length) console.error("Problèmes :", problemes);
  throw e;
} finally {
  await navigateur.close();
}

async function carteDe(p, nom) {
  await p.getByRole("region", { name: nom }).waitFor();
}
