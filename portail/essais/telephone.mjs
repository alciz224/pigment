// Le portail dans le vrai Chrome d'un vrai système Android (D-118) : un téléphone simulé par
// Google, le cloud mis en ligne par scripts/essai-cloud-reel.sh, son nom et son https. Ce que le
// navigateur d'un ordinateur ne montre pas : la version de Chrome du téléphone, la touche retour,
// l'écran couché, la grande écriture, le clavier, le mode avion, Chrome fermé puis rouvert.
// On touche et on écrit par Android (`input tap`, `input text`), comme un doigt, pas par le navigateur.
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

const adb = (...a) => execFileSync("adb", ["shell", ...a], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();
const [telephone] = await _android.devices();
assert.ok(telephone, "pas de téléphone");
telephone.setDefaultTimeout(60_000);
console.log(`Android ${adb("getprop ro.build.version.release")}, ${adb("dumpsys package com.android.chrome | grep -m1 versionName")}, ${adb("wm size")}, ${adb("wm density")}`);

const problemes = [];
const pause = (ms) => new Promise((r) => setTimeout(r, ms));
let navigateur, page;
/** Un réglage du téléphone (grande écriture, nuit) recommence Chrome : on le rouvre après. */
const ouvrirChrome = async () => {
  await navigateur?.close().catch(() => {});
  navigateur = await telephone.launchBrowser({ colorScheme: null }); // clair ou sombre : au téléphone de le dire
  navigateur.setDefaultTimeout(25_000);
  page = await navigateur.newPage();
  page.on("pageerror", (e) => problemes.push(`erreur : ${e.message}`));
  page.on("console", (m) => /Content.Security|Refused/i.test(m.text()) && problemes.push(`console : ${m.text()}`));
  page.on("request", (r) => r.url().startsWith(url) || r.url().startsWith("data:") || problemes.push(`demande au dehors : ${r.url()}`));
};
const titre = (texte) => page.getByRole("heading", { level: 1, name: texte }).waitFor();
const ecrit = async () => (await page.locator("main").innerText()).replaceAll("\u00a0", " ").replaceAll("\u202f", " ");
const photo = (fichier) => telephone.screenshot({ path: `${captures}/${fichier}.png` });

const ecranDuTelephone = () => adb("uiautomator dump /sdcard/ecran.xml >/dev/null; cat /sdcard/ecran.xml");
/** Une fenêtre du système devant Chrome (« … isn't responding », une permission) : on l'écarte,
 *  comme une personne. Un téléphone simulé en montre quand la machine est lente. */
const chromeDevant = async () => {
  for (let i = 0; i < 15; i++) {
    if (adb("dumpsys window | grep mCurrentFocus").includes("com.android.chrome")) return;
    const bouton = ecranDuTelephone().match(/text="(Wait|Don.t allow|No thanks|Not now|Got it)"[^>]*bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/);
    if (bouton) {
      const [, mot, g, h, d, b] = bouton;
      console.log(`  (une fenêtre du téléphone écartée : « ${mot} »)`);
      adb(`input tap ${(+g + +d) >> 1} ${(+h + +b) >> 1}`);
    }
    await pause(1500);
  }
};

/** Un doigt sur l'écran. Où la page commence sous la barre de Chrome : un premier toucher, retenu
 *  par la page, le dit. */
const toucher = async (quoi) => {
  await chromeDevant();
  await quoi.scrollIntoViewIfNeeded();
  await page.evaluate(() => {
    window.touche = null;
    addEventListener("touchstart", (e) => {
      e.preventDefault();
      e.stopImmediatePropagation();
      window.touche = { x: e.touches[0].clientX, y: e.touches[0].clientY, points: devicePixelRatio };
    }, { once: true, capture: true, passive: false });
  });
  const essai = { x: 400, y: 500 };
  adb(`input tap ${essai.x} ${essai.y}`);
  const t = await (await page.waitForFunction(() => window.touche)).jsonValue();
  const ou = await quoi.evaluate((e) => {
    const r = e.getBoundingClientRect();
    return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
  });
  adb(`input tap ${Math.round(essai.x + (ou.x - t.x) * t.points)} ${Math.round(essai.y + (ou.y - t.y) * t.points)}`);
};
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
const retour = () => adb("input keyevent KEYCODE_BACK");
const clavierOuvert = () => /mInputShown=true/.test(adb("dumpsys input_method"));
const attendre = async (quoi, vrai) => {
  for (let i = 0; i < 20; i++) {
    if (vrai()) return;
    await pause(500);
  }
  assert.fail(quoi);
};

/** Une étape. Une qui échoue n'empêche pas les suivantes : un essai dit tout ce qu'il a vu.
 *  `rouvre` : elle commence par rouvrir Chrome. Si le téléphone simulé l'arrête en route (E-300), on
 *  dit pourquoi et on recommence, une fois. */
let echecs = 0;
const etape = async (texte, faire, { rouvre = false } = {}) => {
  try {
    console.log(`- ${texte}${(await faire()) ?? ""}`);
    return true;
  } catch (e) {
    if (rouvre && /has been closed/.test(e.message)) {
      const pourquoi = adb("logcat -d -t 6000 | grep -E 'Killing .*chrome|Force stopping com.android.chrome|Fatal signal|lowmemorykiller|chrome.* has died' | tail -6 || true");
      console.log(`  (Chrome s'est arrêté seul, l'étape recommence : ${pourquoi || "le téléphone n'en dit rien"})`);
      return etape(texte, faire);
    }
    echecs += 1;
    console.log(`ÉCHEC - ${texte} : ${e.message}`);
    await photo(`echec-${echecs}`).catch(() => {});
    console.log(`  la page : ${await page?.locator("body").innerText().then((t) => t.replace(/\s+/g, " ").slice(0, 900), () => "?")}`);
    try {
      console.log(`  l'écran : ${[...ecranDuTelephone().matchAll(/(?:text|content-desc)="([^"]+)"/g)].map((m) => m[1]).join(" | ").slice(0, 900)}`);
    } catch {
      console.log("  l'écran : ?");
    }
    return false;
  }
};
/** Le dossier d'Aïssatou, d'où partent les étapes. */
const auDossier = async () => {
  await page.goto(url);
  await titre("Bonjour Mariama");
  await toucher(page.getByRole("region", { name: "Aïssatou BAH" }).getByRole("button", { name: "Tout son dossier" }));
  await titre("Aïssatou BAH");
  await page.getByText("Ses autres années").waitFor();
};
const rubrique = (r) => page.locator("ul.faits").first().getByRole("button", { name: r });

const entrer = async () => {
  await ouvrirChrome();
  const ouvert = await etape("le portail s'ouvre en https", async () => {
    await page.goto(url);
    await titre("Suivre la scolarité");
    assert.equal(await page.evaluate(() => isSecureContext), true);
    const ecran = await regarder("1-connexion");
    return ` : ${ecran.large} × ${ecran.haut}, ${await page.evaluate(() => navigator.userAgent.match(/Chrome\/[\d.]+/)[0])}`;
  });
  if (!ouvert) return false;
  const champ = page.getByLabel("Choisir un mot de passe");
  await etape("le clavier du téléphone s'ouvre, et le champ reste visible", async () => {
    // Le dessin du papier : l'appareil photo ouvre cette adresse, le nom est déjà écrit.
    await page.goto(`${url}/#nom=${nom}`);
    await page.reload();
    await titre("J'ai un code");
    assert.equal(await page.getByLabel("Nom de connexion").inputValue(), nom);
    await toucher(champ);
    await attendre("le clavier ne s'ouvre pas", clavierOuvert);
    // Chrome remonte la page quand le clavier est en place : on lui laisse six secondes.
    const debut = Date.now();
    let vu;
    do {
      await pause(300);
      vu = await champ.evaluate((e) => {
        const r = e.getBoundingClientRect();
        return { haut: r.top - visualViewport.offsetTop, bas: r.bottom - visualViewport.offsetTop, visible: visualViewport.height, plein: innerHeight };
      });
    } while (Date.now() - debut < 6000 && !(vu.visible < vu.plein && vu.haut >= 0 && vu.bas <= vu.visible));
    const delai = Date.now() - debut;
    await photo("2-clavier");
    assert.ok(vu.haut >= 0 && vu.bas <= vu.visible, `le clavier cache le champ : ${JSON.stringify(vu)}`);
    adb(`input text ${MOT_DE_PASSE}`);
    await page.waitForFunction((m) => document.activeElement.value === m, MOT_DE_PASSE);
    return ` (${Math.round(vu.visible)} sur ${vu.plein}, en ${delai} ms)`;
  });
  return etape("le papier de l'école ouvre le portail, « Rester connecté » coché", async () => {
    await page.getByLabel("Code", { exact: true }).fill(code);
    await champ.fill(MOT_DE_PASSE);
    if (clavierOuvert()) retour();
    await attendre("le clavier ne se ferme pas", () => !clavierOuvert());
    await pause(800);
    // Son propre téléphone : rester connecté.
    await toucher(page.getByText("Rester connecté"));
    await page.getByRole("checkbox", { name: "Rester connecté", checked: true }).waitFor();
    await toucher(page.getByRole("button", { name: "Entrer" }));
    await titre("Bonjour Mariama");
    await page.getByRole("region", { name: "Aïssatou BAH" }).waitFor();
    await regarder("3-accueil");
  });
};

if (await entrer()) {
  await etape("quatre rubriques au doigt, et la touche retour ramène au dossier", async () => {
    await auDossier();
    await regarder("4-dossier");
    for (const [r, entete, attendu, fichier] of [
      [/^Notes/, "Notes", "Dictée", "5-notes"],
      [/^Emploi du temps/, "Emploi du temps", "Mathématiques", "6-emploi-du-temps"],
      [/^Absences/, "Absences et retards", "Retard de 10 minutes", "7-absences"],
      [/^Frais/, "Frais de l'école", "75 000 GNF", "8-frais"],
    ]) {
      await toucher(rubrique(r));
      await titre(entete);
      await page.getByText(attendu).first().waitFor();
      await regarder(fichier);
      retour();
      await titre("Aïssatou BAH");
    }
  });
  await etape("le téléphone couché", async () => {
    await auDossier();
    adb("settings put system accelerometer_rotation 0");
    adb("settings put system user_rotation 1");
    await page.waitForFunction(() => innerWidth > innerHeight);
    const m = await regarder("9-couche");
    return ` : ${m.large} × ${m.haut}`;
  });
  adb("settings put system user_rotation 0");
  await pause(2000);
  await etape("la plus grande écriture du téléphone", async () => {
    adb("settings put system font_scale 1.3");
    await pause(3000);
    await ouvrirChrome();
    await auDossier();
    await regarder("10-grande-ecriture");
  });
  adb("settings put system font_scale 1.0");
  await pause(3000);
  await ouvrirChrome();
  const avion = (o) => adb(`cmd connectivity airplane-mode ${o ? "enable" : "disable"}`);
  await etape("mode avion : ce qui est déjà lu reste lisible, et le portail le dit", async () => {
    await auDossier();
    await toucher(rubrique(/^Notes/));
    await page.getByText("Dictée").first().waitFor();
    retour();
    await titre("Aïssatou BAH");
    avion(true);
    await page.waitForFunction(() => !navigator.onLine);
    await toucher(rubrique(/^Notes/));
    await titre("Notes");
    await page.getByText("Pas de connexion Internet").waitFor();
    assert.ok((await ecrit()).includes("Dictée"));
    await photo("11-mode-avion");
  });
  await etape("le réseau revient : « Réessayer » suffit", async () => {
    avion(false);
    await page.waitForFunction(() => navigator.onLine);
    await pause(3000);
    await toucher(page.getByRole("button", { name: "Réessayer" }));
    await page.getByText("Pas de connexion Internet").waitFor({ state: "detached" });
  });
  await etape("Chrome fermé puis rouvert : toujours connecté", async () => {
    adb("input keyevent KEYCODE_HOME");
    await pause(6000);
    await ouvrirChrome(); // l'outil arrête Chrome, puis le relance
    await page.goto(url);
    await titre("Bonjour Mariama");
    await regarder("12-rouvert");
  }, { rouvre: true });
  await etape("de nuit, le portail passe en sombre avec le téléphone", async () => {
    adb("cmd uimode night yes");
    await pause(3000);
    await ouvrirChrome();
    await page.goto(url);
    await titre("Bonjour Mariama");
    await regarder("13-sombre");
    assert.ok(await page.evaluate(() => matchMedia("(prefers-color-scheme: dark)").matches), "Chrome ne suit pas le téléphone");
    assert.ok(await page.evaluate(() => document.documentElement.classList.contains("sombre")), "le portail reste clair");
  }, { rouvre: true });
  adb("cmd uimode night no");
}
for (const p of problemes) console.log(`problème : ${p}`);
await navigateur?.close().catch(() => {});
await telephone.close();
if (echecs || problemes.length) {
  console.log(`${echecs} étape(s) en échec, ${problemes.length} problème(s)`);
  process.exit(1);
}
console.log("PORTAIL SUR ANDROID : TOUT EST BON");
