// L'application telle qu'un enseignant la reçoit (D-120), sur un téléphone Android simulé : prise
// avec Chrome sur la page du serveur d'école, installée avec les questions d'Android, reliée, puis
// mise à jour depuis l'école alors qu'un appel n'est pas encore parti. On touche et on écrit par
// Android, comme un doigt. Lancé par scripts/essai-application.sh (PIGMENT_APK) ; le parcours
// complet de l'application est dans parcours.dart.
//
//   PIGMENT_ICI       le serveur d'école vu d'ici        http://127.0.0.1:18095
//   PIGMENT_SERVEUR   le même, vu du téléphone           10.0.2.2:18095
//   PIGMENT_CLE       clé du poste de la direction
//   PIGMENT_APK       les deux versions, la plus ancienne d'abord (…-<numéro>.apk)
//   PIGMENT_DONNE     le dossier que le serveur donne aux téléphones
//   PIGMENT_CAPTURES  dossier des photos de l'écran

import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import assert from "node:assert/strict";

const { PIGMENT_ICI: ici, PIGMENT_SERVEUR: la, PIGMENT_CLE: cle, PIGMENT_DONNE: donne, PIGMENT_CAPTURES: captures } = process.env;
const versions = process.env.PIGMENT_APK.split(" ").map((fichier) => ({ fichier, numero: Number(fichier.match(/-(\d+)\.apk$/)[1]) }));
assert.ok(versions.length === 2 && versions[0].numero < versions[1].numero, "deux versions, la plus ancienne d'abord");
mkdirSync(captures, { recursive: true });
const APPLI = "gn.pigment.telephone.essai";
const pause = (ms) => new Promise((r) => setTimeout(r, ms));
const adb = (...a) => execFileSync("adb", a, { encoding: "utf8", timeout: 120_000, maxBuffer: 1 << 26, stdio: ["ignore", "pipe", "pipe"] }).trim();
const sh = (commande) => adb("shell", commande);
const essayer = (commande) => {
  try {
    return sh(commande);
  } catch {
    return "";
  }
};
/** Par câble : l'outil `adb` se fige parfois (E-313). Lui seul a une seconde chance ; un refus d'Android arrête l'essai. */
const poserParCable = (fichier) => {
  const poser = () => execFileSync("adb", ["install", "-r", "--no-streaming", fichier], { encoding: "utf8", timeout: 60_000, killSignal: "SIGKILL", stdio: ["ignore", "pipe", "pipe"] });
  try {
    poser();
  } catch (e) {
    if (e.code !== "ETIMEDOUT") throw e;
    console.log("    adb figé pendant l'installation : une seconde fois");
    poser();
  }
};
const android = Number(sh("getprop ro.build.version.sdk"));

// --- Ce que l'écran dit, comme l'entend une personne qui ne voit pas.
const entites = { "&amp;": "&", "&lt;": "<", "&gt;": ">", "&quot;": '"', "&apos;": "'" };
const taper = ({ x, y }) => sh(`input tap ${x} ${y}`);
const lireEcran = () => {
  const xml = essayer("rm -f /data/local/tmp/e.xml; uiautomator dump /data/local/tmp/e.xml >/dev/null 2>&1; cat /data/local/tmp/e.xml");
  return [...xml.matchAll(/<node [^>]*>/g)].map(([n]) => {
    const lire = (a) => (n.match(new RegExp(` ${a}="([^"]*)"`))?.[1] ?? "").replace(/&#(\d+);/g, (_, c) => String.fromCodePoint(c)).replace(/&\w+;/g, (e) => entites[e] ?? e);
    const [g, h, d, b] = lire("bounds").match(/\d+/g).map(Number);
    return { dit: [lire("text"), lire("content-desc"), lire("hint")].filter(Boolean).join(" "), champ: lire("class").endsWith("EditText"), x: (g + d) >> 1, y: (h + b) >> 1, plat: d <= g || b <= h };
  }).filter((n) => !n.plat);
};
/** Une panne du téléphone simulé (« Pixel Launcher isn't responding ») s'écarte d'abord, comme une
 *  personne le ferait ; une panne de notre application, elle, arrête l'essai. */
const ecran = () => {
  for (let i = 0; ; i++) {
    const e = lireEcran();
    const panne = e.find((n) => /(isn't responding|keeps stopping|has stopped)/.test(n.dit));
    if (!panne || i === 5) return e;
    assert.ok(!panne.dit.includes("Pigment"), panne.dit);
    console.log(`    (écarté : « ${panne.dit} »)`);
    const suite = e.find((n) => /^(Close app|OK)$/i.test(n.dit)) ?? e.find((n) => /^Wait$/i.test(n.dit)); // « Wait » la ramène sans fin
    if (suite) taper(suite);
    sh("sleep 1.5");
  }
};
const porte = (texte) => (n) => (texte instanceof RegExp ? texte.test(n.dit) : n.dit.includes(texte));
const voir = async (texte, secondes = 60) => {
  for (const fin = Date.now() + secondes * 1000; Date.now() < fin; await pause(600)) {
    const n = ecran().find(porte(texte));
    if (n) return n;
  }
  throw new Error(`« ${texte} » n'est jamais venu à l'écran`);
};
const toucher = async (texte) => {
  await voir(texte);
  await pause(500); // l'écran finit d'arriver
  taper(await voir(texte));
};
/** Répond aux questions du téléphone, une par une, jusqu'à ce que `but` soit là. */
const repondre = async (but, questions, { secondes = 150, bloque } = {}) => {
  let derniere = Date.now();
  for (const fin = Date.now() + secondes * 1000; Date.now() < fin; await pause(900)) {
    const e = ecran();
    const but_ = e.find(porte(but));
    if (but_) return but_;
    for (const q of questions) {
      const [texte, faire] = Array.isArray(q) ? q : [q, taper];
      const n = e.find(porte(texte));
      if (!n) continue;
      console.log(`    le téléphone : « ${n.dit} »`);
      await faire(n);
      derniere = Date.now();
      break;
    }
    if (bloque && Date.now() - derniere > 25_000) {
      bloque();
      derniere = Date.now();
    }
  }
  throw new Error(`« ${but} » n'est jamais venu à l'écran`);
};
const dire = () => ecran().map((n) => n.dit).filter(Boolean).join(" | ").replace(/\s+/g, " ");
const photo = (nom) => execFileSync("bash", ["-c", 'adb exec-out screencap -p > "$1"', "_", `${captures}/${nom}.png`]);
const clavier = () => /mInputShown=true/.test(sh("dumpsys input_method | grep mInputShown"));
/** Par leur rang : uiautomator ne donne pas l'étiquette d'un champ. */
const ecrire = async (rang, texte) => {
  let champ;
  for (let i = 0; i < 30 && !(champ = ecran().filter((n) => n.champ)[rang]); i++) await pause(700);
  assert.ok(champ, `pas de champ ${rang + 1}`);
  taper(champ);
  await pause(1500);
  sh(`input text '${texte}'`);
  await pause(500);
  if (clavier()) sh("input keyevent KEYCODE_BACK");
  await pause(1200);
};
const retour = () => sh("input keyevent KEYCODE_BACK");

// --- La direction, à son poste.
const demander = async (chemin, corps = {}, jeton) => {
  const r = await fetch(ici + chemin, { method: "POST", headers: { "Content-Type": "application/json", "X-Heure-Appareil": new Date().toISOString(), ...(jeton && { Authorization: `Bearer ${jeton}` }) }, body: JSON.stringify(corps) });
  assert.ok(r.ok, `${chemin} : ${r.status} ${await r.clone().text()}`);
  return r.json();
};
const { jeton } = await demander("/appareil/session", { cle, identifiant: "622000111", mot_de_passe: "rentree2026" });
const direction = (chemin, corps) => demander(chemin, corps, jeton);
const donner = (v) => copyFileSync(v.fichier, `${donne}/pigment-telephone-${v.numero}.apk`);
const versionLa = () => Number(sh(`dumpsys package ${APPLI} | grep -m1 versionCode=`).match(/versionCode=(\d+)/)[1]);
const joignable = (oui) => sh(`iptables -${oui ? "D" : "I"} OUTPUT -d ${la.split(":")[0]} -p tcp --dport ${la.split(":")[1]} -j REJECT`);

const etape = (texte) => console.log(`- ${texte}`);
const AUTORISER = [/^(Settings|SETTINGS)$/, async (n) => {
  taper(n);
  if (android < 26) {
    // Avant Android 8 : un seul réglage, pour tout le téléphone, au fond de la page « Sécurité ».
    await pause(2500);
    photo("android-sources-inconnues");
    sh("settings put secure install_non_market_apps 1");
    retour();
    return;
  }
  await toucher("Allow from this source");
  await pause(1500);
  photo("android-autoriser");
  if (ecran().some(porte("Allow from this source"))) retour();
  await pause(2500);
  console.log(`    autorisé ; l'écran d'après : ${dire().slice(0, 200)}`);
}];
const INSTALLER = /^(Install|INSTALL|Update|UPDATE|Next|NEXT)$/;

async function parcours() {
  essayer(`pm uninstall ${APPLI}`);
  sh("logcat -c; svc power stayon true; input keyevent KEYCODE_WAKEUP");
  // Les pannes des autres applications du téléphone simulé se règlent sans question : Android les
  // relance. Celles de Pigment se lisent à la fin, dans le journal.
  essayer("settings put global hide_error_dialogs 1");
  // Il finit de démarrer : trop chargé, son écran d'accueil se fige et Chrome s'arrête.
  const charge = () => Number(essayer("cat /proc/loadavg").split(" ")[0]) || 0;
  const avant = charge();
  for (const fin = Date.now() + 60_000; charge() > 3 && Date.now() < fin; await pause(3000));
  console.log(`    charge du téléphone simulé : ${avant}, puis ${charge()}`);
  console.log(`Android ${sh("getprop ro.build.version.release")}, versions ${versions.map((v) => v.numero).join(" puis ")}`);
  donner(versions[0]);
  const { remise } = await direction("/bureau/appareils/inscrire", { genre: "telephone", nom: "Téléphone de Fanta" });
  assert.equal(remise.etapes.length, 2, "l'écran de la direction dit d'installer, puis de relier");

  // --- Installer.
  const chrome = essayer("pm path com.android.chrome") && android >= 26;
  if (chrome) {
    // Ce que l'écran de la direction conseille quand la page ne s'ouvre pas : le Wi-Fi de l'école
    // n'a pas Internet, et Chrome, lui, passerait par les données mobiles.
    sh("svc data disable");
    sh("am set-debug-app --persistent com.android.chrome; echo 'chrome --disable-fre --no-first-run --no-default-browser-check' > /data/local/tmp/chrome-command-line; chmod 644 /data/local/tmp/chrome-command-line");
    await pause(3000);
    const ouvrir = () => sh(`am start -W -a android.intent.action.VIEW -d 'http://${la}/telephone#${remise.code.replaceAll(" ", "")}' com.android.chrome >/dev/null`);
    ouvrir();
    const bouton = await repondre(/^Télécharger \(/, ["No thanks", "Use without an account", "Accept & continue", "Got it", /^Reload$/], {
      // Chrome s'arrête parfois seul dans ce téléphone simulé (E-300) : on lit l'image de nouveau.
      bloque: () => {
        console.log(`    Chrome ne montre pas la page (${dire().slice(0, 120)}) : ${essayer("logcat -d | grep -E 'com.android.chrome' | grep -iE 'died|crash|Killing|Force finishing|FATAL|ANR' | grep -v sandboxed | tail -4 | cut -c1-220")}`);
        ouvrir();
      },
    });
    photo("page-de-l-ecole");
    taper(bouton);
    let parLesFichiers = false;
    await repondre(INSTALLER, [AUTORISER, "Download anyway", /^Keep$/, /^(Allow|Continue)$/, /^(Open|OPEN)$/, ...[["pigment.apk", (n) => parLesFichiers && taper(n)]]], {
      // Le message « Open » de Chrome ne reste que quelques secondes : par les téléchargements.
      bloque: () => {
        parLesFichiers = true;
        sh("am start -a android.intent.action.VIEW_DOWNLOADS >/dev/null");
      },
    });
    photo("android-installer");
    await repondre(/^(Open|OPEN)$/, [INSTALLER, "Install without scanning", "More details", "Install anyway"]);
    photo("android-installee");
    taper(await voir(/^(Open|OPEN)$/));
    sh("svc data enable");
    etape("installée depuis la page de l'école, avec Chrome et les questions d'Android");
  } else {
    poserParCable(versions[0].fichier);
    sh(`am start -W -n ${APPLI}/gn.pigment.telephone.MainActivity >/dev/null`);
    etape("installée par câble (ce téléphone simulé n'a pas de vrai navigateur)");
  }
  assert.equal(versionLa(), versions[0].numero);

  // --- Ouverte : l'appareil photo, puis relier avec le code, et entrer.
  await voir("Relier ce téléphone");
  photo("ouverte");
  sh(`pm grant ${APPLI} android.permission.CAMERA`);
  await toucher("Scanner l'image");
  await voir("au milieu de l");
  await pause(2500);
  photo("scanner");
  retour();
  await toucher("Taper le code");
  await ecrire(0, la);
  await ecrire(1, remise.code.replaceAll(" ", ""));
  await toucher(/^Relier$/);
  await voir("Entrer avec votre compte");
  await ecrire(0, "622000555");
  await ecrire(1, "rentree2026");
  await toucher(/^Entrer$/);
  await voir("CM2 A");
  assert.ok(!ecran().some(porte("Mettre à jour")), "à jour : rien n'est proposé");
  etape("reliée avec le code de la direction, les classes sont là");

  // --- L'école reçoit la suivante ; le téléphone la propose.
  donner(versions[1]);
  sh("input keyevent KEYCODE_HOME");
  await pause(1500);
  sh(`am start -n ${APPLI}/gn.pigment.telephone.MainActivity >/dev/null`);
  await voir("Une nouvelle version");
  photo("mise-a-jour-proposee");
  await toucher("Mettre à jour");
  // « Autoriser cette source » arrête l'application sur certains téléphones : on redemande.
  await repondre(INSTALLER, [AUTORISER, "Mettre à jour", "Recommencer"], { bloque: () => sh(`am start -n ${APPLI}/gn.pigment.telephone.MainActivity >/dev/null`) });
  photo("android-mettre-a-jour");
  taper(await voir(/^(Cancel|CANCEL)$/));
  // Android 14 laisse ouverte derrière la page où l'on vient d'autoriser : touche retour.
  await repondre("CM2 A", [[/Install unknown apps|Allow from this source/, async () => { retour(); await pause(2000); }]], {
    bloque: () => sh(`am start -n ${APPLI}/gn.pigment.telephone.MainActivity >/dev/null`),
  });
  etape("l'école donne la suivante : proposée, téléchargée, remise à plus tard");

  // --- Loin de l'école : un appel attend, et la mise à jour se fait quand même.
  joignable(false);
  await toucher("CM2 A");
  await toucher(/^Matin/);
  await toucher("Absent, BAH Aïssatou");
  await voir("1 absent");
  await toucher("Enregistrer l'appel");
  await voir("Un envoi attend le réseau");
  await repondre(INSTALLER, ["Mettre à jour", "Recommencer"]);
  await repondre(/^(Open|OPEN)$/, [INSTALLER, "Install without scanning", "More details", "Install anyway"]);
  taper(await voir(/^(Open|OPEN)$/));
  await voir("Un envoi attend le réseau");
  assert.ok(ecran().some(porte("CM2 A")), "les classes sont toujours là");
  assert.equal(versionLa(), versions[1].numero);
  photo("mise-a-jour-faite");
  etape("mise à jour loin de l'école : reliée, entrée, l'appel attend toujours");

  joignable(true);
  const { classe } = (await direction("/bureau/classes_a_appeler")).lignes.find((c) => c.classe_nom === "CM2 A");
  let signales = [];
  for (let i = 0; i < 70 && !signales.length; i++) {
    await pause(1000);
    const feuille = await direction("/bureau/feuille_d_appel", { classe, demi_journee: "matin", moment: null });
    signales = feuille.lignes.filter((e) => e.etat !== "present").map((e) => `${e.nom_affiche} ${e.etat}`);
  }
  assert.deepEqual(signales, ["BAH Aïssatou absent"]);
  await pause(1500);
  assert.ok(!ecran().some(porte(/Mettre à jour|Recommencer/)), "à jour : plus rien n'est proposé");
  photo("appel-parti");
  etape("de retour à l'école : l'appel est parti, la direction le voit");
  const pannes = essayer("logcat -d | grep -E 'FATAL EXCEPTION|Unhandled Exception' -A 12 | head -60") + essayer("logcat -d | grep 'ANR in gn.pigment'");
  assert.ok(!pannes.includes("pigment"), `une panne dans le journal :\n${pannes}`);
}

try {
  await parcours();
  console.log("APPLICATION INSTALLÉE ET MISE À JOUR DEPUIS L'ÉCOLE");
} catch (e) {
  console.log(`ÉCHEC : ${e.message}`);
  photo("echec");
  console.log(`  l'écran : ${dire().slice(0, 2500)}`);
  console.log(`  devant : ${essayer("dumpsys window | grep -E 'mCurrentFocus|mFocusedApp'")}`);
  console.log(essayer("logcat -d | grep -iE 'flutter|AndroidRuntime|FATAL|gn.pigment|PackageInstaller|ActivityManager: (Kill|Force)' | grep -vE ' [DI] AndroidRuntime' | cut -c1-240 | tail -50"));
  process.exitCode = 1;
} finally {
  // Le parcours qui suit tourne même après un échec : il pose son application, d'un numéro plus
  // petit, et trouve le réseau comme avant (E-307).
  essayer(`pm uninstall ${APPLI}`);
  essayer(`iptables -D OUTPUT -d ${la.split(":")[0]} -p tcp --dport ${la.split(":")[1]} -j REJECT; svc data enable`);
}
