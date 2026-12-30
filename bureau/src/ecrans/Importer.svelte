<script lang="ts">
  // « Importer une liste » (B48, D-108) : le fichier tel que l'école l'a. Le moteur le lit, dit
  // ce qu'il a compris et ce qui manque ; on corrige ici, sans toucher au fichier, puis on
  // inscrit tout le monde d'un geste. Rien n'est écrit avant.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { ApercuAnnulationImport, EcranControle, EcranImport, GroupeImport, ImportFait, LigneImport, ListeEnCours, ReponseMeme, ReponsesFeuille } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Fenetre from "../composants/Fenetre.svelte";
  import FileSpreadsheet from "@lucide/svelte/icons/file-spreadsheet";
  import FileUp from "@lucide/svelte/icons/file-up";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import ClipboardCopy from "@lucide/svelte/icons/clipboard-copy";
  import History from "@lucide/svelte/icons/history";
  import School from "@lucide/svelte/icons/school";
  import Columns3 from "@lucide/svelte/icons/columns-3";
  import Users from "@lucide/svelte/icons/users";
  import Phone from "@lucide/svelte/icons/phone";
  import PencilLine from "@lucide/svelte/icons/pencil-line";
  import Eye from "@lucide/svelte/icons/eye";
  import Archive from "@lucide/svelte/icons/archive";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Info from "@lucide/svelte/icons/info";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import Search from "@lucide/svelte/icons/search";
  import SearchX from "@lucide/svelte/icons/search-x";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import UserPlus from "@lucide/svelte/icons/user-plus";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import Check from "@lucide/svelte/icons/check";
  import X from "@lucide/svelte/icons/x";

  let {
    lire,
    ouvrir,
    visibles,
    sessionFinie,
    enCours,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    ouvrir: (code: string) => void;
    visibles: string[];
    sessionFinie: () => void;
    enCours: ListeEnCours;
  } = $props();

  // Avant le fichier
  let v = $state<EcranImport | null>(null);
  let copie = $state(false);
  let annulation = $state<(ApercuAnnulationImport & { import: string }) | null>(null);
  // Le fichier
  let choix = $state<HTMLInputElement>();
  let nom = "";
  let contenu: number[] = [];
  let c = $state<EcranControle | null>(null);
  let feuille: string | null = null;
  let groupe: GroupeImport = "tous";
  let texte = $state("");
  let page = 1;
  // Ce que la personne a répondu, feuille par feuille ; `travail` : il y a de quoi perdre.
  let reponses = new Map<string, ReponsesFeuille>();
  let travail = false;
  let fermeture = $state(false);
  let ouverte = $state<number | null>(null);
  let saisie = $state<Record<string, string>>({});
  let sexes = $state<Record<number, string>>({});
  let repondues = $state<number[]>([]);
  let comprises = $state(false);
  let colonnes = $state(false);
  // Le geste
  let confirme = $state(false);
  let arrivee = $state("");
  let fait = $state<ImportFait | null>(null);
  let refus = $state("");
  let envoi = $state(false);
  let charge = $state(false);
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;

  const aChoisir = $derived(c?.reperes.filter((r) => r.place === null || r.ton !== "bon" || r.note) ?? []);
  const entendues = $derived(c?.reperes.filter((r) => !aChoisir.includes(r)) ?? []);

  onMount(() => {
    reprendreLaListe();
    return () => clearTimeout(minuterie);
  });
  const accueil = async (toutes = false) => (v = (await lire<EcranImport>("/bureau/importer_eleves", { toutes })) ?? v);

  // On revient d'un autre écran : la liste est là où on l'a laissée.
  async function reprendreLaListe() {
    if (enCours.fichier) {
      ({ nom, contenu, feuille, reponses, travail } = enCours.fichier);
      if (!(await controler())) enCours.fichier = null;
    }
    await accueil();
  }
  const garder = () => (enCours.fichier = { nom, contenu, feuille, reponses, travail });

  function ici(): ReponsesFeuille {
    const cle = feuille ?? "";
    let r = reponses.get(cle);
    if (!r) {
      r = { places: new Map(), corrections: new Map(), laissees: new Set(), memes: new Map() };
      // Une classe écrite de la même façon l'est dans tout le fichier ; une feuille sans classe
      // a la sienne.
      for (const autre of reponses.values()) for (const [t, p] of autre.places) if (t) r.places.set(t, p);
      reponses.set(cle, r);
    }
    return r;
  }
  const demande = () => {
    const r = ici();
    return {
      nom_fichier: nom,
      contenu,
      feuille,
      precisions: [...r.places].map(([repere, place]) => ({ repere, place })),
      corrections: [...r.corrections.values()],
      laissees: [...r.laissees],
      memes: [...r.memes].map(([ligne, eleve]): ReponseMeme => ({ ligne, eleve })),
    };
  };
  async function essayer<T>(chemin: string, corps: object): Promise<T | null> {
    try {
      return await moteur.appeler<T>(chemin, corps);
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
      return null;
    }
  }
  // Relit le fichier avec les réponses. La dernière lecture seule compte.
  async function controler(): Promise<boolean> {
    clearTimeout(minuterie);
    const n = ++lecture;
    charge = true;
    refus = "";
    const e = await essayer<EcranControle>("/bureau/importer_eleves/controler", {
      demande: demande(),
      vue: { groupe, texte: texte.trim() || null, page },
    });
    if (n !== lecture) return false;
    charge = false;
    if (!e) {
      // Refusé : on reste sur la feuille montrée.
      if (c) feuille = c.feuille;
      return false;
    }
    if (feuille === null && e.feuille !== null && reponses.has("")) {
      reponses.set(e.feuille, reponses.get("")!);
      reponses.delete("");
    }
    c = e;
    feuille = e.feuille;
    garder();
    page = e.page;
    groupe = e.cartes.find((x) => x.actif)?.groupe ?? "tous";
    sexes = {};
    repondues = [...ici().memes.keys()];
    const l = e.lignes.find((x) => x.ligne === ouverte);
    if (l?.cases.some((x) => x.faux) || l?.question) remplir(l);
    else ouverte = null;
    return true;
  }

  async function choisir(e: Event & { currentTarget: HTMLInputElement }) {
    const champ = e.currentTarget;
    const f = champ.files?.[0];
    if (!f || !v) return;
    refus = "";
    if (f.size > v.taille_max) {
      refus = v.trop_gros;
      champ.value = "";
      return;
    }
    envoi = true;
    const avant = { nom, contenu, feuille, reponses, travail };
    try {
      contenu = Array.from(new Uint8Array(await f.arrayBuffer()));
      nom = f.name;
      feuille = null;
      reponses = new Map();
      travail = false;
      vider();
      fait = null;
      const lu = await controler();
      if (!lu && c) ({ nom, contenu, feuille, reponses, travail } = avant);
      if (lu) window.scrollTo({ top: 0 });
    } catch {
      refus = "Ce fichier ne s'ouvre pas : le fermer dans Excel, puis le choisir à nouveau.";
    } finally {
      envoi = false;
      // Le même fichier, corrigé, se choisit à nouveau.
      champ.value = "";
    }
  }
  function vider() {
    groupe = "tous";
    texte = "";
    page = 1;
    ouverte = null;
    comprises = false;
    colonnes = false;
  }
  async function changerFeuille(f: string) {
    feuille = f;
    vider();
    if (!(await controler())) return;
    fait = null;
    window.scrollTo({ top: 0 });
  }
  function fermer() {
    if (travail) fermeture = true;
    else quitter();
  }
  function quitter() {
    enCours.fichier = null;
    fermeture = false;
    travail = false;
    lecture++;
    charge = false;
    c = null;
    fait = null;
    refus = "";
    contenu = [];
    reponses = new Map();
    vider();
    accueil();
  }

  // --- La liste
  function filtrer(g: GroupeImport) {
    groupe = g;
    page = 1;
    ouverte = null;
    controler();
  }
  function chercher() {
    clearTimeout(minuterie);
    ouverte = null;
    page = 1;
    minuterie = setTimeout(controler, 300);
  }
  function effacer() {
    texte = "";
    filtrer("tous");
  }
  function aller(p: number) {
    page = p;
    ouverte = null;
    controler();
  }
  function remplir(l: LigneImport) {
    saisie = Object.fromEntries(l.cases.map((x) => [x.champ, x.valeur]));
  }
  async function toucher(l: LigneImport) {
    refus = "";
    ouverte = ouverte === l.ligne ? null : l.ligne;
    remplir(l);
    await tick();
    document.querySelector(".imp-panneau")?.scrollIntoView({ block: "nearest" });
  }
  function placer(repere: string, place: string) {
    travail = true;
    ici().places.set(repere, place);
    controler();
  }
  function dire(l: LigneImport, champ: string, valeur: string) {
    travail = true;
    ici().corrections.set(`${l.ligne} ${champ}`, { ligne: l.ligne, champ, valeur });
  }
  function direSexe(l: LigneImport, valeur: string) {
    sexes[l.ligne] = valeur;
    dire(l, "sexe", valeur);
    controler();
  }
  const changees = (l: LigneImport) => l.cases.filter((x) => (saisie[x.champ] ?? "").trim() !== x.valeur);
  function corriger(e: SubmitEvent, l: LigneImport) {
    e.preventDefault();
    for (const x of changees(l)) dire(l, x.champ, (saisie[x.champ] ?? "").trim());
    controler();
  }
  function laisser(l: LigneImport) {
    travail = true;
    const { laissees } = ici();
    if (!laissees.delete(l.ligne)) laissees.add(l.ligne);
    ouverte = null;
    controler();
  }
  function repondre(reponses: ReponseMeme[]) {
    travail = true;
    for (const r of reponses) ici().memes.set(r.ligne, r.eleve);
    ouverte = null;
    controler();
  }
  function reprendre(l: LigneImport) {
    ici().memes.delete(l.ligne);
    controler();
  }

  // --- Inscrire
  function preparer() {
    if (!c?.confirmation) return;
    refus = "";
    arrivee = c.confirmation.arrivee?.date ?? "";
    confirme = true;
  }
  async function inscrire() {
    clearTimeout(minuterie);
    lecture++;
    charge = false;
    envoi = true;
    refus = "";
    const r = await essayer<ImportFait>("/bureau/importer_eleves/enregistrer", { demande: demande(), arrivee: arrivee || null });
    envoi = false;
    if (!r) return;
    confirme = false;
    fait = r;
    // Il reste des lignes à corriger, ou une feuille : c'est là qu'on reviendra.
    if (r.reste) garder();
    else {
      travail = false;
      enCours.fichier = r.feuille_suivante ? { nom, contenu, feuille: r.feuille_suivante, reponses, travail } : null;
    }
    window.scrollTo({ top: 0 });
  }
  async function revenir() {
    vider();
    if (!(await controler())) return;
    fait = null;
    window.scrollTo({ top: 0 });
  }

  // --- Avant le fichier
  async function copier() {
    try {
      await navigator.clipboard.writeText(v!.titres);
      copie = true;
      setTimeout(() => (copie = false), 2500);
    } catch {
      refus = "La copie n'a pas marché : recopier les titres à la main.";
    }
  }
  async function preparerAnnulation(liste: string) {
    refus = "";
    const a = await essayer<ApercuAnnulationImport>("/bureau/importer_eleves/apercu_annulation", { import: liste });
    if (a) annulation = { ...a, import: liste };
  }
  async function annuler() {
    envoi = true;
    refus = "";
    const e = await essayer<EcranImport>("/bureau/importer_eleves/annuler", { import: annulation!.import, toutes: v!.toutes === null });
    envoi = false;
    if (!e) return;
    annulation = null;
    v = e;
    window.scrollTo({ top: 0 });
  }
</script>

{#if v}
  <input class="cache" type="file" accept={v.extensions} bind:this={choix} onchange={choisir} tabindex="-1" aria-label="Le fichier de la liste" />
{/if}

{#if fait}
  <header class="bandeau">
    <div>
      <h1>{fait.titre}</h1>
      <p><FileSpreadsheet size={17} /><span>{fait.liste}</span></p>
    </div>
  </header>
  <section class="feuille inscrit">
    <ul class="details-inscrit">
      {#each fait.details as d (d)}<li><CircleCheck size={18} /> {d}</li>{/each}
    </ul>
    {#if fait.refus.length || fait.reste}
      <ul class="avertissements">
        {#each fait.refus as r (r)}<li><TriangleAlert size={17} /> {r}</li>{/each}
        {#if fait.reste}<li><TriangleAlert size={17} /> <span class="imp-reste">{fait.reste}</span> <button class="lien" disabled={charge} onclick={revenir}>Revenir à la liste</button></li>{/if}
      </ul>
    {/if}
    {#if refus}<Refus message={refus} />{/if}
    <div class="actions-inscrit">
      {#each fait.suites.filter((s) => visibles.includes(s.ecran)) as s (s.ecran)}
        <button class="secondaire" onclick={() => ouvrir(s.ecran)}>{s.bouton} <ArrowRight size={16} /></button>
      {/each}
      <button class={fait.feuille_suivante ? "secondaire" : "principal"} onclick={quitter}><FileUp size={17} /> Importer une autre liste</button>
      {#if fait.feuille_suivante}
        <button class="principal" disabled={charge} onclick={() => changerFeuille(fait!.feuille_suivante!)}>Feuille suivante : {fait.feuille_suivante} <ArrowRight size={17} /></button>
      {/if}
    </div>
  </section>
{:else if c}
  <header class="bandeau">
    <div>
      <h1>{c.titre}</h1>
      <p><FileSpreadsheet size={17} /><span>{c.resume}</span></p>
    </div>
    <div class="bandeau-actions">
      {#if c.feuilles.length}
        <label class="choix-annee">
          <FileSpreadsheet size={18} />
          <select value={c.feuille} disabled={envoi} aria-label="Feuille du fichier" onchange={(e) => changerFeuille(e.currentTarget.value)}>
            {#each c.feuilles as f (f.nom)}<option value={f.nom} disabled={!f.utilisable}>{f.nom} : {f.detail}</option>{/each}
          </select>
        </label>
      {/if}
      <button class="secondaire" disabled={envoi} onclick={fermer}><X size={17} /> Fermer</button>
    </div>
  </header>

  {#if refus && !confirme}<Refus message={refus} />{/if}
  {#if c.remarques.length}
    <ul class="avertissements imp-remarques">{#each c.remarques as r (r)}<li><Info size={17} /> <span>{r}</span></li>{/each}</ul>
  {/if}

  {#snippet place(r: import("../lib/types").RepereImport)}
    <li class={["imp-classe", r.place === null && "attend"]}>
      <span class="imp-ecrit"><strong>{r.texte}</strong><span class="doux">{r.nombre}</span></span>
      <ArrowRight size={17} />
      <span class="imp-place">
        <select value={r.place ?? ""} disabled={envoi} aria-label={`Classe pour ${r.texte}`} onchange={(e) => placer(r.repere, e.currentTarget.value)}>
          <option value="" disabled>Choisir la classe…</option>
          {#each c!.places as p (p.titre)}
            <optgroup label={p.titre}>{#each p.choix as x (x.place)}<option value={x.place}>{x.libelle}</option>{/each}</optgroup>
          {/each}
        </select>
        {#if r.note}<span class={["imp-note", r.ton]}>{r.note}</span>{/if}
      </span>
    </li>
  {/snippet}
  <section class="feuille imp-fichier" aria-label="Ce que le fichier dit">
    {#if aChoisir.length}
      <h2><School size={18} /> Classes du fichier</h2>
      <ul>{#each aChoisir as r (r.repere)}{@render place(r)}{/each}</ul>
    {/if}
    <div class="imp-bascules">
      {#if entendues.length}
        <button class="imp-plus" aria-expanded={comprises} onclick={() => (comprises = !comprises)}>
          <School size={17} />
          <span>{entendues.length} {entendues.length > 1 ? "classes reconnues" : "classe reconnue"}<span class="doux">{entendues.slice(0, 6).map((r) => r.texte).join(", ")}{entendues.length > 6 ? "…" : ""}</span></span>
          <ChevronDown size={18} />
        </button>
      {/if}
      <button class="imp-plus" aria-expanded={colonnes} onclick={() => (colonnes = !colonnes)}>
        <Columns3 size={17} />
        <span>{c.colonnes.length} {c.colonnes.length > 1 ? "colonnes lues" : "colonne lue"}{#if c.ignorees}<span class="doux">ignorées : {c.ignorees}</span>{/if}</span>
        <ChevronDown size={18} />
      </button>
    </div>
    {#if comprises && entendues.length}<ul>{#each entendues as r (r.repere)}{@render place(r)}{/each}</ul>{/if}
    {#if colonnes}
      <ul class="imp-colonnes">
        {#each c.colonnes as x (x.fichier + x.sens)}<li><span>{x.fichier}</span><ArrowRight size={15} /><strong>{x.sens}</strong></li>{/each}
      </ul>
    {/if}
  </section>

  <ul class="cartes-filtre cartes-suivi reins-cartes" aria-label="Filtres">
    {#each c.cartes as x (x.groupe)}
      <li>
        <button class={["carte-filtre", x.ton, x.actif && "actif"]} aria-pressed={x.actif} disabled={envoi} onclick={() => filtrer(x.groupe)}>
          <span class="carte-filtre-tete">
            {#if x.groupe === "tous"}<Users size={17} />{:else if x.groupe === "a_corriger"}<PencilLine size={17} />{:else if x.groupe === "a_verifier"}<Eye size={17} />{:else if x.groupe === "prets"}<CircleCheck size={17} />{:else}<Archive size={17} />{/if}
            {x.titre}
          </span>
          <span class="carte-filtre-nombre">{x.nombre}</span>
          <span class="carte-filtre-detail">{x.detail}</span>
        </button>
      </li>
    {/each}
  </ul>

  {#if c.memes}
    <p class="info absent-savoir"><History size={18} /><span>{c.memes.phrase}</span><button class="secondaire" disabled={envoi} onclick={() => repondre(c!.memes!.reponses)}><Check size={16} /> {c.memes.bouton}</button></p>
  {/if}

  <section class={["feuille moyennes-eleves", charge && "charge"]} aria-busy={charge}>
    <div class="outils">
      <label class="saisie outil-recherche">
        <Search size={18} />
        <input bind:value={texte} oninput={chercher} placeholder="Chercher un nom" autocomplete="off" aria-label="Chercher un élève" />
      </label>
      {#if c.filtre}<button class="lien effacer" onclick={effacer}><FilterX size={16} /> Effacer</button>{/if}
    </div>
    {#if c.vide}
      <div class="vide-liste">
        <SearchX size={34} />
        <p>{c.vide}</p>
        {#if c.filtre}<button class="secondaire" onclick={effacer}>Tous les élèves</button>{/if}
      </div>
    {:else}
      <ul aria-label="Élèves du fichier">
        {#each c.lignes as l (l.ligne)}
          {const enBref = $derived(l.cases.find((x) => x.genre === "sexe" && x.faux))}
          <li class="moyennes-eleve" data-ligne={l.ligne}>
            <div class="reins-ligne imp-eleve">
              <button class="moyennes-ligne" aria-expanded={ouverte === l.ligne} disabled={envoi} onclick={() => toucher(l)}>
                <span class="imp-numero" title="Ligne du fichier">{l.ligne}</span>
                <span class="moyennes-nom">
                  <strong>{l.nom_affiche}</strong>
                  <span class="doux">{l.detail}</span>
                  {#if l.contact}<span class="doux imp-contact"><Phone size={14} /> {l.contact}</span>{/if}
                  {#each l.signaux as s (s)}<span class="absent-cours a-regler"><TriangleAlert size={14} /> {s}</span>{/each}
                </span>
                {#if !enBref}<span class={["pastille", l.ton]}>{l.etat}</span>{/if}
                <ChevronDown size={18} />
              </button>
              {#if enBref}
                <div class="bascule imp-sexe" role="radiogroup" aria-label={`Sexe de ${l.nom_affiche}`}>
                  <button role="radio" aria-checked={sexes[l.ligne] === "F"} class={[sexes[l.ligne] === "F" && "actif"]} disabled={envoi} onclick={() => direSexe(l, "F")}>Fille</button>
                  <button role="radio" aria-checked={sexes[l.ligne] === "M"} class={[sexes[l.ligne] === "M" && "actif"]} disabled={envoi} onclick={() => direSexe(l, "M")}>Garçon</button>
                </div>
              {/if}
            </div>
            {#if ouverte === l.ligne}
              <div class="panneau-suivi fin-panneau imp-panneau">
                {#if l.semblables.length}
                  <div class="semblables" role="region" aria-label="Déjà connus">
                    <p class="semblables-titre"><History size={16} /> {l.question ? "Est-ce le même élève ?" : "Déjà connu de l'école"}</p>
                    {#each l.semblables as s (s.eleve)}
                      <div class="semblable">
                        <span class="ev-texte"><span class="ev-titre">{s.nom_affiche}</span><span class="doux">{s.detail}</span></span>
                        {#if l.question}<button type="button" class="secondaire" disabled={envoi} onclick={() => repondre([{ ligne: l.ligne, eleve: s.eleve }])}><Check size={16} /> Oui, le même</button>{/if}
                      </div>
                    {/each}
                    <div class="panneau-actions">
                      <button type="button" class="secondaire" disabled={envoi} onclick={() => repondre([{ ligne: l.ligne, eleve: null }])}><UserPlus size={16} /> Non, un autre élève</button>
                    </div>
                  </div>
                {/if}
                {#if l.cases.length}
                  <form onsubmit={(e) => corriger(e, l)} aria-label={`Corriger ${l.nom_affiche}`}>
                    <div class="imp-cases">
                      {#each l.cases as x (x.champ)}
                        <div class={["champ", x.faux && "faux"]}>
                          <label class="etiquette" for={`case-${x.champ}`}>{x.libelle}</label>
                          {#if x.genre === "sexe"}
                            <select id={`case-${x.champ}`} bind:value={saisie[x.champ]}>
                              <option value="" disabled>Choisir…</option>
                              <option value="F">Fille</option>
                              <option value="M">Garçon</option>
                            </select>
                          {:else}
                            <input id={`case-${x.champ}`} type={x.genre === "date" ? "date" : "text"} autocomplete="off" bind:value={saisie[x.champ]} />
                          {/if}
                        </div>
                      {/each}
                    </div>
                    <div class="panneau-actions">
                      {#if repondues.includes(l.ligne)}<button type="button" class="lien fin-fiche" disabled={envoi} onclick={() => reprendre(l)}><Undo2 size={16} /> Revoir s'il est déjà connu</button>{/if}
                      {#if l.peut_laisser}<button type="button" class="secondaire" disabled={envoi} onclick={() => laisser(l)}><Archive size={16} /> Laisser de côté</button>{/if}
                      <button type="submit" class="principal" disabled={envoi || !changees(l).length}><Check size={17} /> Corriger</button>
                    </div>
                  </form>
                {:else}
                  <div class="panneau-actions">
                    {#if repondues.includes(l.ligne)}<button class="lien fin-fiche" disabled={envoi} onclick={() => reprendre(l)}><Undo2 size={16} /> Revoir s'il est déjà connu</button>{/if}
                    {#if l.laissee}<button class="secondaire" disabled={envoi} onclick={() => laisser(l)}><Undo2 size={16} /> Reprendre cet élève</button>{/if}
                    {#if !l.laissee && !l.semblables.length && !repondues.includes(l.ligne)}<span class="doux imp-rien">Rien à faire pour cette ligne.</span>{/if}
                  </div>
                {/if}
              </div>
            {/if}
          </li>
        {/each}
      </ul>
      <footer class="pied-liste">
        <span class="doux">{c.compte}</span>
        {#if c.pages > 1}
          <span class="pages">
            <button class="secondaire" disabled={c.page <= 1} onclick={() => aller(c!.page - 1)} aria-label="Page précédente"><ChevronLeft size={17} /></button>
            <span>Page {c.page} sur {c.pages}</span>
            <button class="secondaire" disabled={c.page >= c.pages} onclick={() => aller(c!.page + 1)} aria-label="Page suivante"><ChevronRight size={17} /></button>
          </span>
        {/if}
      </footer>
    {/if}
  </section>

  <div class="reins-barre">
    <strong>{c.bilan}</strong>
    <button class="principal" disabled={envoi || charge || !c.confirmation} onclick={preparer}><UserPlus size={18} /> Inscrire…</button>
  </div>

  {#if fermeture}
    <Fenetre fermer={() => (fermeture = false)}>
      <section class="formulaire" aria-label="Fermer la liste">
        <header class="entete">
          <span class="pastille-icone"><FileSpreadsheet size={24} /></span>
          <div><h1>Fermer cette liste ?</h1></div>
        </header>
        <div class="corps">
          <ul class="cloture-savoir">
            <li>Les corrections pas encore inscrites se perdent.</li>
            <li>Pour aller voir un autre écran, inutile de fermer : la liste reste telle quelle.</li>
          </ul>
          <div class="panneau-actions">
            <button class="secondaire" onclick={() => (fermeture = false)}><PencilLine size={16} /> Continuer la liste</button>
            <button class="principal danger" onclick={quitter}><X size={17} /> Fermer la liste</button>
          </div>
        </div>
      </section>
    </Fenetre>
  {/if}
  {#if confirme && c.confirmation}
    <Fenetre fermer={() => (confirme = envoi)}>
      <section class="formulaire" aria-label="Confirmer l'import">
        <header class="entete">
          <span class="pastille-icone"><UserPlus size={24} /></span>
          <div><h1>{c.confirmation.titre}</h1></div>
        </header>
        <div class="corps">
          <ul class="cloture-savoir">{#each c.confirmation.a_savoir as s (s)}<li>{s}</li>{/each}</ul>
          {#if c.confirmation.arrivee}
            <label class="champ">
              <span class="etiquette">Arrivés le</span>
              <span class="saisie"><input type="date" min={c.confirmation.arrivee.debut} max={c.confirmation.arrivee.fin} bind:value={arrivee} /></span>
              <span class="aide-champ">{c.confirmation.arrivee.aide}</span>
            </label>
          {/if}
          {#if refus}<Refus message={refus} />{/if}
          <div class="panneau-actions">
            <button class="secondaire" disabled={envoi} onclick={() => (confirme = false)}><X size={16} /> Pas maintenant</button>
            <button class="principal" disabled={envoi} onclick={inscrire}><Check size={18} /> {envoi ? "Inscription en cours…" : c.confirmation.bouton}</button>
          </div>
        </div>
      </section>
    </Fenetre>
  {/if}
{:else if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><FileSpreadsheet size={17} /><span>{v.resume}</span></p>
    </div>
  </header>
  {#if v.bloque}
    <div class="vide">
      <Info size={34} />
      <p>{v.bloque}</p>
      {#if v.ouvrir && visibles.includes(v.ouvrir.ecran)}
        <button class="secondaire" onclick={() => ouvrir(v!.ouvrir!.ecran)}>{v.ouvrir.bouton} <ArrowRight size={16} /></button>
      {/if}
    </div>
  {:else}
    {#if v.fait}<Fait texte={v.fait} de={v} />{/if}
    {#if v.a_savoir}
      <p class="info absent-savoir">
        <Info size={18} /><span>{v.a_savoir}</span>
        {#if visibles.includes("eleves.reinscrire")}<button class="secondaire" onclick={() => ouvrir("eleves.reinscrire")}>Réinscriptions <ArrowRight size={16} /></button>{/if}
      </p>
    {/if}
    <div class="inscription imp-accueil">
      <div class="colonne">
      <section class="formulaire">
        <header class="entete">
          <span class="pastille-icone"><FileUp size={24} /></span>
          <div>
            <h1>Le fichier de l'école</h1>
            <p>Tel qu'il est : on vérifie et on corrige ici, avant d'inscrire.</p>
          </div>
        </header>
        <div class="corps">
          {#if refus && !annulation}<Refus message={refus} />{/if}
          <button class="principal" disabled={envoi} onclick={() => choix?.click()}><FolderOpen size={18} /> {envoi ? "Lecture du fichier…" : "Choisir le fichier"}</button>
          <p class="doux imp-formats">{v.formats}</p>
        </div>
      </section>
    {#if v.listes.length}
      <section class="feuille imp-listes" aria-label="Listes importées">
        <h2><History size={18} /> Listes importées cette année</h2>
        <ul>
          {#each v.listes as l (l.import)}
            <li>
              <FileSpreadsheet size={20} />
              <span class="ev-texte"><span class="ev-titre">{l.titre}</span><span class="doux">{l.detail}</span></span>
              <span class={["pastille", l.ton]}>{l.etat}</span>
              {#if l.annulable}<button class="lien" onclick={() => preparerAnnulation(l.import)} aria-label={`Annuler ${l.titre}`}><Undo2 size={16} /> Annuler…</button>{/if}
            </li>
          {/each}
        </ul>
        {#if v.toutes}<button class="lien imp-toutes" onclick={() => accueil(true)}>{v.toutes}</button>{/if}
      </section>
    {/if}
      </div>
      <section class="formulaire">
        <header class="entete">
          <span class="pastille-icone"><Columns3 size={24} /></span>
          <div>
            <h1>Les titres des colonnes</h1>
            <p>Dans n'importe quel ordre ; en gras, l'essentiel.</p>
          </div>
        </header>
        <div class="corps">
          <ul class="imp-titres">
            {#each v.colonnes as x (x.titre)}<li class={[x.obligatoire && "essentiel"]}><span>{x.titre}</span><span class="doux">{x.exemple}</span></li>{/each}
          </ul>
          <button class="lien imp-copier" onclick={copier}>{#if copie}<Check size={16} /> Copiés : à coller dans une feuille vide{:else}<ClipboardCopy size={16} /> Copier les titres{/if}</button>
        </div>
      </section>
    </div>
  {/if}

  {#if annulation}
    <Fenetre fermer={() => (annulation = envoi ? annulation : null)}>
      <section class="formulaire" aria-label="Annuler une liste">
        <header class="entete">
          <span class="pastille-icone"><Undo2 size={24} /></span>
          <div><h1>{annulation.titre}</h1></div>
        </header>
        <div class="corps">
          <ul class="cloture-savoir">{#each annulation.a_savoir as s (s)}<li>{s}</li>{/each}</ul>
          {#if refus}<Refus message={refus} />{/if}
          <div class="panneau-actions">
            <button class="secondaire" disabled={envoi} onclick={() => (annulation = null)}><X size={16} /> Garder la liste</button>
            {#if annulation.bouton}<button class="principal danger" disabled={envoi} onclick={annuler}><Undo2 size={17} /> {envoi ? "…" : annulation.bouton}</button>{/if}
          </div>
        </div>
      </section>
    </Fenetre>
  {/if}
{/if}
