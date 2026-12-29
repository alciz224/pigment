<script lang="ts">
  // « Résultats des examens nationaux » (B46, D-106). La liste officielle à la main, l'école
  // coche les admis ; le relevé se recopie ensuite, si on le veut. Le moteur dit ce que chaque
  // geste fait, avant et après.
  import { onMount, tick } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { ApercuNationaux, EcranNationaux, FicheReleve, GesteNational, GroupeNationaux, LigneNational, ListeAdmis } from "../lib/types";
  import Champ from "../composants/Champ.svelte";
  import ChoixClasse from "../composants/ChoixClasse.svelte";
  import Fait from "../composants/Fait.svelte";
  import Fenetre from "../composants/Fenetre.svelte";
  import Onglets from "../composants/Onglets.svelte";
  import Refus from "../composants/Refus.svelte";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import Award from "@lucide/svelte/icons/award";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import CalendarRange from "@lucide/svelte/icons/calendar-range";
  import Check from "@lucide/svelte/icons/check";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import GraduationCap from "@lucide/svelte/icons/graduation-cap";
  import Hash from "@lucide/svelte/icons/hash";
  import Hourglass from "@lucide/svelte/icons/hourglass";
  import IdCard from "@lucide/svelte/icons/id-card";
  import Info from "@lucide/svelte/icons/info";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import MapPin from "@lucide/svelte/icons/map-pin";
  import NotebookPen from "@lucide/svelte/icons/notebook-pen";
  import Plus from "@lucide/svelte/icons/plus";
  import Printer from "@lucide/svelte/icons/printer";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import ScrollText from "@lucide/svelte/icons/scroll-text";
  import Search from "@lucide/svelte/icons/search";
  import SearchX from "@lucide/svelte/icons/search-x";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import Users from "@lucide/svelte/icons/users";
  import X from "@lucide/svelte/icons/x";

  let {
    lire,
    ouvrir,
    visibles,
    sessionFinie,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    ouvrir: (code: string, inscription?: string, choisi?: string) => void;
    visibles: string[];
    sessionFinie: () => void;
  } = $props();

  let v = $state<EcranNationaux | null>(null);
  let annee = $state("");
  let examen = $state("");
  let classe = $state("");
  let groupe = $state<GroupeNationaux>("tous");
  let texte = $state("");
  let page = $state(1);
  let charge = $state(false);
  let envoi = $state(false);
  let refus = $state("");
  let ouverte = $state("");
  // Les cochés restent cochés d'une recherche à l'autre : on suit la liste officielle.
  const coches = new SvelteSet<string>();
  let apercu = $state<(ApercuNationaux & { admis: boolean }) | null>(null);
  let defait = $state<{ ligne: LigneNational; geste: GesteNational } | null>(null);
  let fiche = $state<(FicheReleve & { ligne: LigneNational }) | null>(null);
  let notes = $state(false);
  let date = $state("");
  let serie = $state("");
  let aImprimer = $state<ListeAdmis | null>(null);
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;

  // Une ligne à cocher ne s'ouvre pas : son retour se trouve dans son relevé.
  const retour = $derived(fiche?.ligne.cochable ? (fiche.ligne.retirer ?? fiche.ligne.remettre) : null);
  const restants = $derived(v?.lignes.filter((l) => l.cochable && !coches.has(l.inscription)) ?? []);

  onMount(() => {
    relire();
    return () => clearTimeout(minuterie);
  });

  const vue = () => ({ annee: annee || null, examen: examen || null, classe: classe || null, groupe, texte: texte.trim() || null, page });
  const geste = (admis: boolean) => ({ annee, examen, choix: [...coches], admis });

  async function relire() {
    clearTimeout(minuterie);
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranNationaux>("/bureau/examens_nationaux", { vue: vue() });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function poser(e: EcranNationaux) {
    v = e;
    annee = e.annee ?? "";
    examen = e.examen ?? "";
    classe = e.classe ?? "";
    page = e.page;
    groupe = e.cartes.find((c) => c.actif)?.groupe ?? "tous";
  }
  function fermer() {
    ouverte = "";
    apercu = null;
    defait = null;
    fiche = null;
    refus = "";
  }
  function changer() {
    page = 1;
    fermer();
    relire();
  }
  function changerAnnee(a: string) {
    annee = a;
    changerExamen("");
  }
  function changerExamen(x: string) {
    examen = x;
    coches.clear();
    effacer();
  }
  function filtrer(g: GroupeNationaux) {
    groupe = g;
    changer();
  }
  function chercher() {
    clearTimeout(minuterie);
    fermer();
    page = 1;
    minuterie = setTimeout(relire, 250);
  }
  function effacer() {
    groupe = "tous";
    texte = "";
    classe = "";
    changer();
  }
  function aller(p: number) {
    page = p;
    fermer();
    relire();
  }
  function toucher(l: LigneNational) {
    const deja = ouverte === l.inscription;
    fermer();
    if (!l.cochable) ouverte = deja ? "" : l.inscription;
    else if (!coches.delete(l.inscription)) coches.add(l.inscription);
  }
  function toutCocher() {
    fermer();
    for (const l of restants) coches.add(l.inscription);
  }

  async function essayer<T>(chemin: string, corps: object): Promise<T | null> {
    // La réponse d'une lecture encore en route serait plus vieille que l'action.
    clearTimeout(minuterie);
    lecture++;
    charge = false;
    envoi = true;
    refus = "";
    try {
      return await moteur.appeler<T>(chemin, corps);
    } catch (err) {
      if (finie(err)) sessionFinie();
      else {
        refus = phrase(err);
        relire();
      }
      return null;
    } finally {
      envoi = false;
    }
  }
  function fini(e: EcranNationaux | null) {
    if (!e) return;
    fermer();
    poser(e);
    window.scrollTo({ top: 0 });
  }

  async function preparer(admis: boolean) {
    fermer();
    const a = await essayer<ApercuNationaux>("/bureau/examens_nationaux/apercu", { geste: geste(admis) });
    if (!a) return;
    apercu = { ...a, admis };
    date = a.date.proposee;
    serie = "";
  }
  async function confirmer() {
    const e = await essayer<EcranNationaux>("/bureau/examens_nationaux/confirmer", { vue: vue(), geste: geste(apercu!.admis), date, serie: serie || null });
    if (e) coches.clear();
    fini(e);
  }
  function demander(ligne: LigneNational, geste: GesteNational) {
    fiche = null;
    refus = "";
    defait = { ligne, geste };
  }
  async function defaire() {
    fini(await essayer<EcranNationaux>("/bureau/examens_nationaux/defaire", { vue: vue(), inscription: defait!.ligne.inscription }));
  }

  // --- Le relevé d'un élève ---
  async function releve(ligne: LigneNational) {
    refus = "";
    const f = await essayer<FicheReleve>("/bureau/examens_nationaux/releve", { inscription: ligne.inscription });
    if (!f) return;
    fiche = { ...f, ligne };
    notes = f.notes.some((n) => n.note);
    date = f.date?.proposee ?? "";
    serie = "";
  }
  function ajouterEpreuve() {
    const d = fiche!.notes.at(-1);
    fiche!.notes.push({ epreuve: "", matiere: null, note: "", note_sur: d?.note_sur ?? fiche!.moyenne_sur, coefficient: "" });
  }
  async function enregistrer() {
    const f = fiche!;
    const e = await essayer<EcranNationaux>("/bureau/examens_nationaux/enregistrer", {
      vue: vue(),
      envoi: {
        inscription: f.inscription,
        releve: f.releve,
        version: f.version,
        date: date || null,
        serie: serie || null,
        contenu: {
          moyenne: f.moyenne || null,
          moyenne_sur: f.moyenne_sur || null,
          mention: f.mention || null,
          numero_candidat: f.numero_candidat || null,
          centre: f.centre || null,
          reference_releve: f.reference_releve || null,
          notes: f.notes.map((n) => ({ epreuve: n.epreuve, matiere: n.matiere, note: n.note || null, note_sur: n.note_sur || null, coefficient: n.coefficient || null })),
        },
      },
    });
    if (e) coches.delete(f.inscription);
    fini(e);
  }

  async function imprimer() {
    fermer();
    const l = await essayer<ListeAdmis>("/bureau/examens_nationaux/liste", { annee, examen, classe: classe || null });
    if (!l) return;
    aImprimer = l;
    await tick();
    // Selon le poste, l'impression rend la main avant d'avoir lu la page : la liste reste.
    window.print();
  }
</script>

{#snippet champDate(min: string, max: string)}
  <div class="champ">
    <label class="etiquette" for="nationaux-date">Date des résultats</label>
    <span class="saisie"><CalendarDays size={18} /><input id="nationaux-date" type="date" bind:value={date} {min} {max} required /></span>
  </div>
{/snippet}

{#snippet champSerie(s: NonNullable<ApercuNationaux["serie"]>)}
  <div class="champ">
    <label class="etiquette" for="nationaux-serie">{s.etiquette}</label>
    <span class="saisie"><GraduationCap size={18} />
      <select id="nationaux-serie" bind:value={serie} required={s.obligatoire}>
        <option value="">{s.obligatoire ? "Choisir la série" : "Plus tard"}</option>
        {#each s.choix as c (c.code)}<option value={c.code}>{c.libelle}</option>{/each}
      </select>
    </span>
    <span class="aide-champ">{s.aide}</span>
  </div>
{/snippet}

{#snippet boutons(libelle: string, danger = false)}
  {#if refus}<Refus message={refus} />{/if}
  <div class="panneau-actions">
    <button type="button" class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Annuler</button>
    <button class={["principal", danger && "danger"]} disabled={envoi}><Check size={18} /> {envoi ? "…" : libelle}</button>
  </div>
{/snippet}

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><Award size={17} /><span>{v.resume || "La liste officielle, recopiée par l'école"}</span></p>
    </div>
    {#if v.annees.length > 1}
      <label class="choix-annee">
        <CalendarRange size={18} />
        <select value={annee} onchange={(e) => changerAnnee(e.currentTarget.value)} disabled={envoi} aria-label="Année">
          {#each v.annees as a (a.annee)}<option value={a.annee}>{a.libelle}</option>{/each}
        </select>
      </label>
    {/if}
  </header>

  {#each v.ailleurs as a (a.annee)}
    <p class="info absent-savoir"><Hourglass size={18} /><span>{a.phrase}</span><button class="secondaire" disabled={envoi} onclick={() => changerAnnee(a.annee)}>{a.bouton} <ArrowRight size={16} /></button></p>
  {/each}

  {#if v.bloque}
    <div class="vide"><Info size={34} /><p>{v.bloque}</p></div>
  {:else}
    {#if v.onglets.length}
      <Onglets onglets={v.onglets} icones={Object.fromEntries(v.onglets.map((o) => [o.onglet, GraduationCap]))} titre="Examens" disabled={envoi} aller={changerExamen} />
    {/if}
    {#if v.fait}<Fait texte={v.fait} de={v} />{/if}
    {#if v.a_regarder.length}
      <ul class="avertissements reins-refus">{#each v.a_regarder as r (r)}<li><TriangleAlert size={17} /> {r}</li>{/each}</ul>
    {/if}
    {#if refus && !apercu && !defait && !fiche}<Refus message={refus} />{/if}
    {#if v.suite && visibles.includes(v.suite.ecran)}
      <p class="info absent-savoir"><Info size={18} /><span>{v.suite.phrase}</span><button class="secondaire" onclick={() => ouvrir(v!.suite!.ecran)}>{v.suite.bouton} <ArrowRight size={16} /></button></p>
    {:else if !v.fait}
      <p class="info absent-savoir"><Info size={18} /><span>{v.nature}</span></p>
    {/if}

    <ul class="cartes-filtre cartes-suivi reins-cartes" aria-label="Filtres">
      {#each v.cartes as c (c.groupe)}
        <li>
          <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} disabled={envoi} onclick={() => filtrer(c.groupe)}>
            <span class="carte-filtre-tete">
              {#if c.groupe === "tous"}<Users size={17} />{:else if c.groupe === "sans_resultat"}<Hourglass size={17} />{:else if c.groupe === "a_completer"}<TriangleAlert size={17} />{:else if c.groupe === "admis"}<CircleCheck size={17} />{:else}<RotateCcw size={17} />{/if}
              {c.titre}
            </span>
            <span class="carte-filtre-nombre">{c.nombre}</span>
            <span class="carte-filtre-detail">{c.detail}</span>
          </button>
        </li>
      {/each}
    </ul>

    <section class={["feuille moyennes-eleves", charge && "charge"]}>
      <div class="outils">
        <label class="saisie outil-recherche">
          <Search size={18} />
          <input bind:value={texte} oninput={chercher} placeholder="Chercher un nom, un matricule, un n° de candidat" autocomplete="off" aria-label="Chercher un élève" />
        </label>
        {#if v.classes.length}
          <ChoixClasse id="classe-nationaux" classes={v.classes} bind:valeur={classe} change={changer} disabled={envoi} toutes={v.toutes} />
        {/if}
        {#if v.filtre}<button class="lien effacer" onclick={effacer}><FilterX size={16} /> Effacer</button>{/if}
        {#if v.peut_imprimer || restants.length > 1}
          <span class="nationaux-outils">
            {#if v.peut_imprimer}<button class="lien" disabled={envoi} onclick={imprimer}><Printer size={17} /> Liste des admis</button>{/if}
            {#if restants.length > 1}<button class="lien" disabled={envoi || charge} onclick={toutCocher}><ListChecks size={17} /> Tout cocher ({restants.length})</button>{/if}
          </span>
        {/if}
      </div>
      {#if v.vide}
        <div class="vide-liste">
          {#if texte.trim()}<SearchX size={34} />{:else}<CircleCheck size={34} />{/if}
          <p>{v.vide}</p>
          {#if v.filtre}<button class="secondaire" onclick={effacer}>Tous les élèves</button>{/if}
        </div>
      {:else}
        <ul aria-label="Élèves">
          {#each v.lignes as l (l.inscription)}
            {const coche = $derived(coches.has(l.inscription))}
            <li class="moyennes-eleve reins-eleve" data-eleve={l.nom_affiche}>
              <div class={["reins-ligne", coche && "cochee"]}>
                <button
                  class="moyennes-ligne"
                  role={l.cochable ? "checkbox" : undefined}
                  aria-checked={l.cochable ? coche : undefined}
                  aria-expanded={l.cochable ? undefined : ouverte === l.inscription}
                  disabled={envoi}
                  onclick={() => toucher(l)}
                >
                  <span class={["reins-case", !l.cochable && "sans"]}>{#if l.cochable}<Check size={16} strokeWidth={3} />{/if}</span>
                  <span class="moyennes-nom">
                    <strong>{l.nom_affiche}</strong>
                    <span class="doux">{l.detail}</span>
                    {#if l.signal}<span class="absent-cours a-regler"><TriangleAlert size={14} /> {l.signal}</span>{/if}
                  </span>
                  {#if l.resultat}<span class="nationaux-resultat">{l.resultat}</span>{/if}
                  <span class={["pastille", l.ton]}>{l.etat}</span>
                  {#if !l.cochable}<ChevronDown size={18} />{/if}
                </button>
                {#if l.cochable}
                  <button class="lien reins-fiche" disabled={envoi} aria-label={`${l.releve} : ${l.nom_affiche}`} title={l.releve} onclick={() => releve(l)}><ScrollText size={19} /></button>
                {/if}
              </div>
              {#if ouverte === l.inscription}
                <div class="panneau-suivi fin-panneau">
                  {#if l.renvoi}<p>{l.renvoi.phrase}</p>{/if}
                  <div class="panneau-actions">
                    {#if visibles.includes("eleves.trouver")}
                      <button class="lien fin-fiche" onclick={() => ouvrir("eleves.fiche", undefined, l.eleve)}><IdCard size={16} /> Fiche</button>
                    {/if}
                    {#if l.retirer}<button class="secondaire" disabled={envoi} onclick={() => demander(l, l.retirer!)}><Undo2 size={16} /> {l.retirer.bouton}…</button>{/if}
                    {#if l.remettre}<button class="secondaire" disabled={envoi} onclick={() => demander(l, l.remettre!)}><Undo2 size={16} /> {l.remettre.bouton}…</button>{/if}
                    <button class="secondaire" disabled={envoi} onclick={() => releve(l)}><ScrollText size={16} /> {l.releve}</button>
                    {#if l.renvoi && visibles.includes(l.renvoi.ecran)}
                      <button class="principal" onclick={() => ouvrir(l.renvoi!.ecran)}>{l.renvoi.bouton} <ArrowRight size={16} /></button>
                    {/if}
                  </div>
                </div>
              {/if}
            </li>
          {/each}
        </ul>
        <footer class="pied-liste">
          <span class="doux">{v.compte}</span>
          {#if v.pages > 1}
            <span class="pages">
              <button class="secondaire" disabled={v.page <= 1} onclick={() => aller(v!.page - 1)} aria-label="Page précédente"><ChevronLeft size={17} /></button>
              <span>Page {v.page} sur {v.pages}</span>
              <button class="secondaire" disabled={v.page >= v.pages} onclick={() => aller(v!.page + 1)} aria-label="Page suivante"><ChevronRight size={17} /></button>
            </span>
          {/if}
        </footer>
      {/if}
    </section>

    {#if coches.size}
      <div class="reins-barre">
        <strong>{coches.size} {coches.size > 1 ? "élèves cochés" : "élève coché"}</strong>
        <button class="lien" disabled={envoi} onclick={() => coches.clear()}>Tout décocher</button>
        {#if v.refuser}<button class="secondaire" disabled={envoi || charge} onclick={() => preparer(false)}>{v.refuser}</button>{/if}
        <button class="principal" disabled={envoi || charge} onclick={() => preparer(true)}><Award size={18} /> {v.admettre}</button>
      </div>
    {/if}
  {/if}
{/if}

{#if apercu}
  <Fenetre {fermer}>
    <form class="formulaire cloture-confirmer annee-panneau" onsubmit={(e) => { e.preventDefault(); confirmer(); }}>
      <header class="entete">
        <span class="pastille-icone">{#if apercu.admis}<Award size={24} />{:else}<RotateCcw size={24} />{/if}</span>
        <div><h1>{apercu.titre}</h1></div>
      </header>
      <div class="corps">
        <ul class="cloture-savoir">{#each apercu.a_savoir as s (s)}<li>{s}</li>{/each}</ul>
        {@render champDate(apercu.date.min, apercu.date.max)}
        {#if apercu.serie}{@render champSerie(apercu.serie)}{/if}
        {@render boutons(apercu.bouton)}
      </div>
    </form>
  </Fenetre>
{:else if defait}
  <Fenetre {fermer}>
    <form class="formulaire cloture-confirmer annee-panneau" onsubmit={(e) => { e.preventDefault(); defaire(); }}>
      <header class="entete">
        <span class="pastille-icone"><Undo2 size={24} /></span>
        <div><h1>{defait.geste.question}</h1></div>
      </header>
      <div class="corps">
        <p>{defait.geste.detail}</p>
        {@render boutons(defait.geste.bouton)}
      </div>
    </form>
  </Fenetre>
{:else if fiche}
  <Fenetre {fermer}>
    <form class="formulaire cloture-confirmer annee-panneau" onsubmit={(e) => { e.preventDefault(); enregistrer(); }}>
      <header class="entete">
        <span class="pastille-icone"><ScrollText size={24} /></span>
        <div><h1>{fiche.titre}</h1><p>{fiche.sous_titre}</p></div>
      </header>
      <div class="corps">
        {#if fiche.effet}<p class="info absent-savoir"><Info size={18} /><span>{fiche.effet} La moyenne, la mention et les notes sont facultatives.</span></p>{/if}
        <div class="annee-champs">
          {#if fiche.date}{@render champDate(fiche.date.min, fiche.date.max)}{/if}
          {#if fiche.serie}{@render champSerie(fiche.serie)}{/if}
          <div class="champ">
            <label class="etiquette" for="nationaux-moyenne">Moyenne</label>
            <span class="nationaux-note">
              <span class="saisie"><Award size={18} /><input id="nationaux-moyenne" bind:value={fiche.moyenne} inputmode="decimal" autocomplete="off" /></span>
              <span>sur</span>
              <span class="saisie"><input class="nu" bind:value={fiche.moyenne_sur} inputmode="decimal" autocomplete="off" aria-label="Moyenne sur" /></span>
            </span>
          </div>
          <Champ etiquette="Mention" icone={CircleCheck} bind:value={fiche.mention} list="nationaux-mentions" autocomplete="off" />
          <Champ etiquette="N° de candidat" icone={Hash} bind:value={fiche.numero_candidat} autocomplete="off" />
          <Champ etiquette="Centre d'examen" icone={MapPin} bind:value={fiche.centre} list="nationaux-centres" autocomplete="off" />
        </div>
        <datalist id="nationaux-mentions">{#each fiche.mentions as m (m)}<option value={m}></option>{/each}</datalist>
        <datalist id="nationaux-centres">{#each fiche.centres as c (c)}<option value={c}></option>{/each}</datalist>
        {#if notes}
          <fieldset class="nationaux-notes">
            <legend>Notes par épreuve</legend>
            <div class="nationaux-epreuve tete" aria-hidden="true"><span>Épreuve</span><span>Note</span><span>Sur</span><span>Coef.</span></div>
            {#each fiche.notes as n, i (i)}
              <div class="nationaux-epreuve">
                <input bind:value={n.epreuve} oninput={() => { if (!n.epreuve.trim()) n.matiere = null; }} aria-label={`Épreuve ${i + 1}`} autocomplete="off" />
                <input bind:value={n.note} inputmode="decimal" aria-label={`Note de ${n.epreuve || `l'épreuve ${i + 1}`}`} autocomplete="off" />
                <input bind:value={n.note_sur} inputmode="decimal" aria-label={`${n.epreuve || `Épreuve ${i + 1}`} : note sur`} autocomplete="off" />
                <input bind:value={n.coefficient} inputmode="decimal" aria-label={`Coefficient de ${n.epreuve || `l'épreuve ${i + 1}`}`} autocomplete="off" />
                <button type="button" class="lien" aria-label={`Enlever ${n.epreuve || `l'épreuve ${i + 1}`}`} onclick={() => fiche!.notes.splice(i, 1)}><X size={17} /></button>
              </div>
            {/each}
            <div class="nationaux-ajouter">
              <button type="button" class="lien" onclick={ajouterEpreuve}><Plus size={16} /> Ajouter une épreuve</button>
              <span class="doux">Une ligne sans note n'est pas gardée.</span>
            </div>
          </fieldset>
        {:else}
          <button type="button" class="lien nationaux-plus" onclick={() => (notes = true)}><NotebookPen size={17} /> Ajouter les notes par épreuve</button>
        {/if}
        {#if retour}
          <button type="button" class="lien nationaux-plus danger" disabled={envoi} onclick={() => demander(fiche!.ligne, retour)}><Undo2 size={16} /> {retour.bouton}…</button>
        {/if}
        {@render boutons("Enregistrer")}
      </div>
    </form>
  </Fenetre>
{/if}

{#if aImprimer}
  <div class="impression" aria-hidden="true">
    <article class="papier examens-liste">
      <header class="papier-tete">
        <div><strong class="papier-ecole">{aImprimer.ecole}</strong><span>{aImprimer.annee}</span></div>
        <h2>{aImprimer.titre}</h2>
      </header>
      <p class="papier-date">{aImprimer.sous_titre}</p>
      <table class="papier-notes">
        <thead><tr><th>N°</th><th>Élève</th><th>Classe</th>{#if aImprimer.mentions}<th>Mention</th>{/if}</tr></thead>
        <tbody>
          {#each aImprimer.lignes as l, i (l.inscription)}
            <tr><td>{i + 1}</td><td><strong>{l.nom_affiche}</strong></td><td>{l.classe}</td>{#if aImprimer.mentions}<td>{l.mention ?? ""}</td>{/if}</tr>
          {/each}
        </tbody>
      </table>
      <p class="papier-date">{aImprimer.bilan}</p>
    </article>
  </div>
{/if}
