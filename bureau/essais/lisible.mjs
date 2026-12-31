// Ce que les deux essais dans un navigateur mesurent sur chaque écran (bureau et portail web).
// Ces fonctions partent dans la page : elles n'utilisent rien d'extérieur.

// Chaque texte se lit, en clair comme en sombre (D-104) : contraste d'au moins 4,5, ou 3 pour un
// grand titre. Un bouton éteint et le logo ne comptent pas.
export const textesIllisibles = () => {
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

// Une carte ne coupe pas son contenu et ne le laisse pas sortir : une colonne cachée à droite
// ne se verrait pas autrement. Un texte fini par « … » est voulu.
export const boitesTropPleines = () => {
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
